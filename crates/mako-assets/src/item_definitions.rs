//! Item definitions (`assets/<namespace>/items/<path>.json`) of resource packs: which models an
//! item shows, chosen by what its stack carries and by where it is drawn.
//!
//! The format is the one the Minecraft Wiki describes ("Items model definition"). Packs come from
//! servers, so a definition is read once, on the loading thread, and is limited in size and depth.

use std::collections::HashMap;
use std::fmt::Write;

use rayon::prelude::*;
use serde_json::Value;

use crate::{Image, ResourcePack, VersionJar};

/// A definition larger than this is left out. The largest list thousands of models each.
const MAX_BYTES: usize = 8 * 1024 * 1024;
const MAX_NODES: usize = 1 << 17;
const MAX_DEPTH: usize = 64;
/// The most models one stack shows at once, and the most colours one of them takes.
const MAX_PARTS: usize = 64;
const MAX_TINTS: usize = 16;

/// The start of a look name that lists models itself: `look:<id>#<colour>,<colour>+<id>`.
pub const MODEL_LOOK: &str = "look:";
/// The model shown where a definition, a branch or a model is missing.
pub const MISSING_MODEL: &str = "minecraft:builtin/missing";
const WHITE: u32 = 0xff_ffff;

/// The picture of a missing texture: two black and two magenta quarters.
pub fn missing_texture() -> Image {
    let texel = |at: u32| match (at % 16 < 8) == (at / 16 < 8) {
        true => [0, 0, 0, 255],
        false => [248, 0, 248, 255],
    };
    Image {
        width: 16,
        height: 16,
        rgba: (0..256).flat_map(texel).collect(),
    }
}

/// Whether the game puts a texture on the sheets that item models draw from.
pub fn is_model_texture(id: &str) -> bool {
    let path = id.split_once(':').map_or(id, |(_, path)| path);
    path.starts_with("item/") || path.starts_with("block/")
}

/// Where an item is drawn (`display_context`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Place {
    None,
    ThirdPersonLeft,
    ThirdPersonRight,
    FirstPersonLeft,
    FirstPersonRight,
    Head,
    Gui,
    Ground,
    Fixed,
    Shelf,
}

impl Place {
    fn name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::ThirdPersonLeft => "thirdperson_lefthand",
            Self::ThirdPersonRight => "thirdperson_righthand",
            Self::FirstPersonLeft => "firstperson_lefthand",
            Self::FirstPersonRight => "firstperson_righthand",
            Self::Head => "head",
            Self::Gui => "gui",
            Self::Ground => "ground",
            Self::Fixed => "fixed",
            Self::Shelf => "on_shelf",
        }
    }
}

/// What a definition can ask of a stack.
#[derive(Debug, Clone, Copy)]
pub struct Facts<'a> {
    pub place: Place,
    pub floats: &'a [f32],
    pub flags: &'a [bool],
    pub strings: &'a [String],
    pub colors: &'a [i32],
    /// The colour of the stack's dye and of its potion.
    pub dye: Option<u32>,
    pub potion: Option<u32>,
}

impl Facts<'_> {
    pub fn at(place: Place) -> Self {
        Self {
            place,
            floats: &[],
            flags: &[],
            strings: &[],
            colors: &[],
            dye: None,
            potion: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Tint {
    Constant(u32),
    Data { index: usize, default: u32 },
    Dye(u32),
    Potion(u32),
}

#[derive(Debug, Clone, PartialEq)]
enum Choice {
    Data(usize),
    Place,
}

#[derive(Debug, Clone, PartialEq)]
enum Node {
    Model {
        id: String,
        tints: Vec<Tint>,
    },
    All(Vec<Node>),
    Flag {
        /// The entry of `flags`, or `None` for a property this client does not know: it is false.
        index: Option<usize>,
        yes: Box<Node>,
        no: Box<Node>,
    },
    Select {
        /// `None` for a property this client does not know: the fallback applies.
        by: Option<Choice>,
        cases: HashMap<String, usize>,
        models: Vec<Node>,
        fallback: Box<Node>,
    },
    Range {
        index: Option<usize>,
        scale: f32,
        /// By threshold, the lowest first.
        entries: Vec<(f32, Node)>,
        fallback: Box<Node>,
    },
    Empty,
    Missing,
}

/// One item definition.
#[derive(Debug, Clone, PartialEq)]
pub struct ItemDefinition {
    root: Node,
}

impl ItemDefinition {
    /// `None` when the file is no definition, which shows the missing model.
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        if bytes.len() > MAX_BYTES {
            return None;
        }
        let json: Value = serde_json::from_slice(bytes).ok()?;
        let mut left = MAX_NODES;
        let root = node(json.get("model")?, 0, &mut left)?;
        Some(Self { root })
    }

    /// The models a stack shows, as a look name.
    pub fn look(&self, facts: &Facts) -> String {
        let mut out = String::from(MODEL_LOOK);
        let mut parts = 0;
        self.root.write(facts, &mut out, &mut parts);
        out
    }
}

fn plain(name: &str) -> &str {
    name.strip_prefix("minecraft:").unwrap_or(name)
}

/// `shop:item/sword` for a name with or without a namespace, if a file can have it.
pub fn full_id(name: &str) -> Option<String> {
    let (namespace, path) = name.split_once(':').unwrap_or(("minecraft", name));
    let fits = |part: &str, more: &[u8]| {
        !part.is_empty()
            && part.bytes().all(|b| {
                b.is_ascii_lowercase()
                    || b.is_ascii_digit()
                    || matches!(b, b'_' | b'-' | b'.')
                    || more.contains(&b)
            })
    };
    let safe = fits(namespace, b"")
        && namespace != ".."
        && namespace != "."
        && fits(path, b"/")
        && path.split('/').all(|part| !matches!(part, "" | "." | ".."));
    safe.then(|| format!("{namespace}:{path}"))
}

fn colour(value: &Value) -> Option<u32> {
    if let Some(number) = value.as_i64() {
        return Some(number as u32 & WHITE);
    }
    let [red, green, blue] = value.as_array()?.as_slice() else {
        return None;
    };
    [red, green, blue].into_iter().try_fold(0, |all, part| {
        let part = (part.as_f64()?.clamp(0.0, 1.0) * 255.0) as u32;
        Some(all << 8 | part)
    })
}

fn tint(value: &Value) -> Option<Tint> {
    let field = |name| value.get(name).and_then(colour);
    let default = || field("default").unwrap_or(WHITE);
    Some(match plain(value.get("type")?.as_str()?) {
        "constant" => Tint::Constant(field("value")?),
        "custom_model_data" => Tint::Data {
            index: index(value)?,
            default: default(),
        },
        "dye" => Tint::Dye(default()),
        "potion" => Tint::Potion(default()),
        _ => Tint::Constant(default()),
    })
}

fn index(value: &Value) -> Option<usize> {
    match value.get("index") {
        None => Some(0),
        Some(index) => usize::try_from(index.as_i64()?).ok(),
    }
}

fn node(value: &Value, depth: usize, left: &mut usize) -> Option<Node> {
    *left = left.checked_sub(1)?;
    if depth > MAX_DEPTH {
        return None;
    }
    let mut inner = |value: &Value| node(value, depth + 1, left);
    let property = value.get("property").and_then(Value::as_str).map(plain);
    let on_data = property == Some("custom_model_data");
    Some(match plain(value.get("type")?.as_str()?) {
        "model" => Node::Model {
            id: full_id(value.get("model")?.as_str()?)?,
            tints: match value.get("tints") {
                None => Vec::new(),
                Some(tints) => tints
                    .as_array()?
                    .iter()
                    .take(MAX_TINTS)
                    .map(tint)
                    .collect::<Option<_>>()?,
            },
        },
        "composite" => Node::All(
            value
                .get("models")?
                .as_array()?
                .iter()
                .map(inner)
                .collect::<Option<_>>()?,
        ),
        "condition" => {
            property?;
            Node::Flag {
                index: if on_data { Some(index(value)?) } else { None },
                yes: Box::new(inner(value.get("on_true")?)?),
                no: Box::new(inner(value.get("on_false")?)?),
            }
        }
        "select" => {
            let by = match property? {
                "custom_model_data" => Some(Choice::Data(index(value)?)),
                "display_context" => Some(Choice::Place),
                _ => None,
            };
            let mut cases = HashMap::new();
            let mut models = Vec::new();
            for case in value.get("cases")?.as_array()? {
                let when = case.get("when")?;
                let whens = when
                    .as_array()
                    .map_or(std::slice::from_ref(when), |all| all);
                for when in whens.iter().filter_map(Value::as_str) {
                    cases.entry(when.to_string()).or_insert(models.len());
                }
                models.push(inner(case.get("model")?)?);
            }
            Node::Select {
                by,
                cases,
                models,
                fallback: Box::new(value.get("fallback").map_or(Some(Node::Missing), inner)?),
            }
        }
        "range_dispatch" => {
            property?;
            let mut entries = Vec::new();
            for entry in value.get("entries")?.as_array()? {
                let threshold = entry.get("threshold")?.as_f64()? as f32;
                entries.push((threshold, inner(entry.get("model")?)?));
            }
            entries.sort_by(|a, b| a.0.total_cmp(&b.0));
            Node::Range {
                index: if on_data { Some(index(value)?) } else { None },
                scale: value.get("scale").map_or(Some(1.0), Value::as_f64)? as f32,
                entries,
                fallback: Box::new(value.get("fallback").map_or(Some(Node::Missing), inner)?),
            }
        }
        "special" => Node::Model {
            id: full_id(value.get("base")?.as_str()?)?,
            tints: Vec::new(),
        },
        "empty" | "bundle/selected_item" => Node::Empty,
        _ => return None,
    })
}

impl Node {
    fn write(&self, facts: &Facts, out: &mut String, parts: &mut usize) {
        match self {
            Self::Model { id, tints } => {
                if !next_part(out, parts) {
                    return;
                }
                out.push_str(id);
                for (at, tint) in tints.iter().enumerate() {
                    let colour = match *tint {
                        Tint::Constant(colour) => colour,
                        Tint::Data { index, default } => facts
                            .colors
                            .get(index)
                            .map_or(default, |colour| *colour as u32 & WHITE),
                        Tint::Dye(default) => facts.dye.unwrap_or(default),
                        Tint::Potion(default) => facts.potion.unwrap_or(default),
                    };
                    let mark = if at == 0 { '#' } else { ',' };
                    let _ = write!(out, "{mark}{colour:06x}");
                }
            }
            Self::Missing => {
                if next_part(out, parts) {
                    out.push_str(MISSING_MODEL);
                }
            }
            Self::Empty => {}
            Self::All(models) => {
                for model in models {
                    model.write(facts, out, parts);
                }
            }
            Self::Flag { index, yes, no } => {
                let set = index.is_some_and(|index| facts.flags.get(index) == Some(&true));
                if set { yes } else { no }.write(facts, out, parts);
            }
            Self::Select {
                by,
                cases,
                models,
                fallback,
            } => {
                let value = match by {
                    Some(Choice::Data(index)) => facts.strings.get(*index).map(String::as_str),
                    Some(Choice::Place) => Some(facts.place.name()),
                    None => None,
                };
                value
                    .and_then(|value| models.get(*cases.get(value)?))
                    .unwrap_or(fallback)
                    .write(facts, out, parts);
            }
            Self::Range {
                index,
                scale,
                entries,
                fallback,
            } => {
                let value = index
                    .and_then(|index| facts.floats.get(index).copied())
                    .unwrap_or(0.0)
                    * scale;
                let below = entries.partition_point(|(threshold, _)| *threshold <= value);
                match below.checked_sub(1).and_then(|at| entries.get(at)) {
                    Some((_, model)) => model.write(facts, out, parts),
                    None => fallback.write(facts, out, parts),
                }
            }
        }
    }
}

fn next_part(out: &mut String, parts: &mut usize) -> bool {
    if *parts == MAX_PARTS {
        return false;
    }
    if *parts > 0 {
        out.push('+');
    }
    *parts += 1;
    true
}

/// The models and colours a look name lists, or `None` for the name of an item.
pub fn look_parts(look: &str) -> Option<impl Iterator<Item = (&str, Vec<u32>)>> {
    let parts = look.strip_prefix(MODEL_LOOK)?;
    Some(
        parts
            .split('+')
            .filter(|part| !part.is_empty())
            .map(|part| {
                let (model, tints) = part.split_once('#').unwrap_or((part, ""));
                let tints = tints
                    .split(',')
                    .map_while(|tint| u32::from_str_radix(tint, 16).ok())
                    .collect();
                (model, tints)
            }),
    )
}

/// The item definitions of the resource packs, by name (`shop:sword`). Those of the game itself
/// are not in it.
#[derive(Debug, Clone, Default)]
pub struct ItemDefinitions {
    /// `None` for a file that is no definition.
    by_name: HashMap<String, Option<ItemDefinition>>,
}

impl ItemDefinitions {
    pub fn is_empty(&self) -> bool {
        self.by_name.is_empty()
    }

    /// The look of the definition `name`, or `None` when no pack has one.
    pub fn look(&self, name: &str, facts: &Facts) -> Option<String> {
        let definition = self.by_name.get(name)?;
        Some(definition.as_ref().map_or_else(
            || format!("{MODEL_LOOK}{MISSING_MODEL}"),
            |definition| definition.look(facts),
        ))
    }
}

/// `shop:sword` of `assets/shop/items/sword.json`.
fn definition_name(path: &str) -> Option<String> {
    let (namespace, rest) = path.strip_prefix("assets/")?.split_once('/')?;
    let name = rest.strip_prefix("items/")?.strip_suffix(".json")?;
    full_id(&format!("{namespace}:{name}"))
}

impl VersionJar {
    /// Reads the item definitions of the resource packs, not those of the game.
    pub fn pack_item_definitions(&mut self) -> ItemDefinitions {
        let mut files: Vec<(String, String)> = self
            .packs
            .iter()
            .flat_map(ResourcePack::names)
            .filter_map(|path| Some((definition_name(path)?, path.to_string())))
            .collect();
        files.sort_unstable();
        files.dedup();
        let by_name = files
            .into_par_iter()
            .with_min_len(crate::READS_PER_JOB)
            .map_init(
                || self.clone(),
                |jar, (name, path)| {
                    let definition = jar
                        .read(&path)
                        .ok()
                        .and_then(|bytes| ItemDefinition::parse(&bytes));
                    if definition.is_none() {
                        log::warn!("item definition {name} cannot be used");
                    }
                    (name, definition)
                },
            )
            .collect();
        ItemDefinitions { by_name }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn definition(model: &str) -> ItemDefinition {
        ItemDefinition::parse(format!(r#"{{"model":{model}}}"#).as_bytes()).unwrap()
    }

    fn model(name: &str) -> String {
        format!(r#"{{"type":"model","model":"shop:{name}"}}"#)
    }

    #[test]
    fn numbers_take_the_last_entry_they_reach() {
        let entry =
            |at: f32, name: &str| format!(r#"{{"threshold":{at},"model":{}}}"#, model(name));
        let definition = definition(&format!(
            r#"{{"type":"minecraft:range_dispatch","property":"minecraft:custom_model_data","entries":[{},{},{}],"fallback":{}}}"#,
            entry(3.0, "c"),
            entry(1.0, "a"),
            entry(2.0, "b"),
            model("none"),
        ));
        for (floats, name) in [
            (&[][..], "none"),
            (&[0.99], "none"),
            (&[1.0], "a"),
            (&[1.5], "a"),
            (&[2.0], "b"),
            (&[1e9], "c"),
            (&[-1.0], "none"),
            (&[f32::NAN], "none"),
        ] {
            let facts = Facts {
                floats,
                ..Facts::at(Place::Gui)
            };
            assert_eq!(
                definition.look(&facts),
                format!("look:shop:{name}"),
                "{floats:?}"
            );
        }
    }

    #[test]
    fn strings_flags_and_places_pick_a_branch() {
        let select = definition(&format!(
            r#"{{"type":"select","property":"custom_model_data","index":1,"cases":[{{"when":"a","model":{}}},{{"when":["b","c"],"model":{}}}]}}"#,
            model("a"),
            model("b"),
        ));
        let look = |strings: &[&str]| {
            let strings: Vec<String> = strings.iter().map(ToString::to_string).collect();
            select.look(&Facts {
                strings: &strings,
                ..Facts::at(Place::Gui)
            })
        };
        assert_eq!(look(&["x", "a"]), "look:shop:a");
        assert_eq!(look(&["x", "c"]), "look:shop:b");
        assert_eq!(look(&["a"]), format!("look:{MISSING_MODEL}"));
        let flag = definition(&format!(
            r#"{{"type":"condition","property":"custom_model_data","on_true":{},"on_false":{}}}"#,
            model("yes"),
            model("no"),
        ));
        for (flags, name) in [(&[][..], "no"), (&[false], "no"), (&[true], "yes")] {
            let facts = Facts {
                flags,
                ..Facts::at(Place::Gui)
            };
            assert_eq!(flag.look(&facts), format!("look:shop:{name}"));
        }
        let place = definition(&format!(
            r#"{{"type":"select","property":"display_context","cases":[{{"when":["gui","fixed"],"model":{}}}],"fallback":{}}}"#,
            model("flat"),
            model("hand"),
        ));
        assert_eq!(place.look(&Facts::at(Place::Gui)), "look:shop:flat");
        assert_eq!(place.look(&Facts::at(Place::Fixed)), "look:shop:flat");
        assert_eq!(place.look(&Facts::at(Place::Head)), "look:shop:hand");
    }

    #[test]
    fn a_look_lists_every_model_with_its_colours() {
        let definition = definition(
            r#"{"type":"composite","models":[
                {"type":"model","model":"item/ring","tints":[
                    {"type":"constant","value":[1.0,0.5,0.0]},
                    {"type":"custom_model_data","index":1,"default":255}]},
                {"type":"empty"},
                {"type":"model","model":"shop:gem","tints":[{"type":"dye","default":-1}]}]}"#,
        );
        let look = definition.look(&Facts {
            colors: &[7, 0x12_3456],
            dye: Some(0xab_cdef),
            ..Facts::at(Place::Gui)
        });
        assert_eq!(
            look,
            "look:minecraft:item/ring#ff7f00,123456+shop:gem#abcdef"
        );
        let parts: Vec<_> = look_parts(&look).unwrap().collect();
        assert_eq!(
            parts[0],
            ("minecraft:item/ring", vec![0xff_7f00, 0x12_3456])
        );
        assert_eq!(parts[1], ("shop:gem", vec![0xab_cdef]));
        assert!(look_parts("minecraft:apple").is_none());
        assert_eq!(look_parts("look:").unwrap().count(), 0);
    }

    #[test]
    fn hostile_definitions_are_refused_or_cut() {
        let deep = |levels: usize| {
            let mut json = model("end");
            for _ in 0..levels {
                json = format!(r#"{{"type":"composite","models":[{json}]}}"#);
            }
            ItemDefinition::parse(format!(r#"{{"model":{json}}}"#).as_bytes())
        };
        assert!(deep(20).is_some());
        assert!(deep(MAX_DEPTH + 1).is_none());
        assert!(deep(10_000).is_none());
        let many = vec![model("m"); MAX_NODES + 1].join(",");
        let wide = |models: &str| {
            ItemDefinition::parse(
                format!(r#"{{"model":{{"type":"composite","models":[{models}]}}}}"#).as_bytes(),
            )
        };
        assert!(wide(&many).is_none());
        let some = wide(&vec![model("m"); 1000].join(",")).unwrap();
        let look = some.look(&Facts::at(Place::Gui));
        assert_eq!(look_parts(&look).unwrap().count(), MAX_PARTS);
        for bad in [
            "",
            "{}",
            "[]",
            r#"{"model":{"type":"nothing"}}"#,
            r#"{"model":{"type":"model","model":"../../secret"}}"#,
            r#"{"model":{"type":"model","model":"shop:a/../b"}}"#,
            r#"{"model":{"type":"model","model":"shop:a+b"}}"#,
            r#"{"model":{"type":"select","property":"custom_model_data","index":-1,"cases":[]}}"#,
        ] {
            assert!(ItemDefinition::parse(bad.as_bytes()).is_none(), "{bad}");
        }
    }

    #[test]
    fn definitions_are_named_after_their_file() {
        let name = definition_name;
        assert_eq!(
            name("assets/shop/items/a/b.json").as_deref(),
            Some("shop:a/b")
        );
        assert_eq!(name("assets/shop/models/a.json"), None);
        assert_eq!(name("assets/shop/items/a.png"), None);
        assert_eq!(name("assets/shop/items/../a.json"), None);
    }
}
