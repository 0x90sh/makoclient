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

/// The start of a look name that lists models itself: `look:<id>#<colour>,<colour>+<id>`. A colour
/// of `-` hides what it tints, and `=<item>` is a model the game draws itself for one of its items.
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
    ["item/", "block/", "trims/items/"]
        .iter()
        .any(|folder| path.starts_with(folder))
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

/// What the one who holds a stack does with it.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct InUse {
    /// The whole ticks it has been in use, `None` while it is not.
    pub ticks: Option<f32>,
    /// How far a crossbow is drawn, 0 to 1.
    pub pull: f32,
    /// It is a fishing rod whose line is out.
    pub cast: bool,
}

/// What a definition can ask of a stack.
#[derive(Clone, Copy)]
pub struct Facts<'a> {
    pub place: Place,
    /// The server named the definition, so it applies whatever it asks.
    pub named: bool,
    pub floats: &'a [f32],
    pub flags: &'a [bool],
    pub strings: &'a [String],
    pub colors: &'a [i32],
    /// The colour of the stack's dye and of its potion.
    pub dye: Option<u32>,
    pub potion: Option<u32>,
    /// `none`, `arrow` or `rocket`: what a crossbow is loaded with.
    pub charge: &'a str,
    /// The damage of the stack and the most its item takes: 0 for an item without points.
    pub damage: [i32; 2],
    /// The items in the stack and the most that fit in one.
    pub count: [i32; 2],
    /// The material of an armour trim.
    pub trim: Option<&'a str>,
    /// The components the server gave the stack.
    pub components: &'a [&'a str],
    /// Whether the stack has a component from its item.
    pub by_default: &'a dyn Fn(&str) -> bool,
    pub in_use: InUse,
}

impl Facts<'_> {
    pub fn at(place: Place) -> Self {
        Self {
            place,
            named: false,
            floats: &[],
            flags: &[],
            strings: &[],
            colors: &[],
            dye: None,
            potion: None,
            charge: "none",
            damage: [0, 0],
            count: [1, 64],
            trim: None,
            components: &[],
            by_default: &|_| false,
            in_use: InUse::default(),
        }
    }

    fn has(&self, component: &str, ignore_default: bool) -> bool {
        self.components.contains(&component) || !ignore_default && (self.by_default)(component)
    }

    /// On its last point.
    fn broken(&self) -> bool {
        let [damage, most] = self.damage;
        most > 0 && damage >= most - 1
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Tint {
    Constant(u32),
    Data {
        index: usize,
        default: u32,
    },
    /// Without a dye it is this colour, or hidden: the real client takes the alpha of this one
    /// default as written, and most packs leave it out.
    Dye(Option<u32>),
    Potion(u32),
}

#[derive(Debug, Clone, PartialEq)]
enum Choice {
    Data(usize),
    Place,
    Charge,
    Trim,
}

#[derive(Debug, Clone, PartialEq)]
enum Question {
    Data(usize),
    Has {
        component: String,
        ignore_default: bool,
    },
    Broken,
    Damaged,
    Used,
    Cast,
}

impl Question {
    /// Whether the client answers it by the item's name where nothing chose the definition.
    fn is_by_name(&self) -> bool {
        matches!(self, Self::Used | Self::Cast)
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Measure {
    Data(usize),
    /// Of the most there can be, or as a number of its own.
    Damage {
        share: bool,
    },
    Count {
        share: bool,
    },
    UseTicks,
    Pull,
}

impl Measure {
    /// Whether the client answers it by the item's name where nothing chose the definition.
    fn is_by_name(&self) -> bool {
        matches!(self, Self::UseTicks | Self::Pull)
    }

    fn of(&self, facts: &Facts) -> f32 {
        let (share, [value, most]) = match *self {
            Self::Data(index) => return facts.floats.get(index).copied().unwrap_or(0.0),
            Self::Damage { share } => (share, facts.damage),
            Self::Count { share } => (share, facts.count),
            Self::UseTicks => return facts.in_use.ticks.unwrap_or(0.0),
            Self::Pull => return facts.in_use.pull,
        };
        let value = value.clamp(0, most.max(0)) as f32;
        match share {
            true if most > 0 => value / most as f32,
            true => 0.0,
            false => value,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Node {
    Model {
        id: String,
        tints: Vec<Tint>,
    },
    All(Vec<Node>),
    Flag {
        /// `None` for a property this client does not know.
        by: Option<Question>,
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
        /// `None` for a property this client does not know.
        by: Option<Measure>,
        scale: f32,
        /// By threshold, the lowest first.
        entries: Vec<(f32, Node)>,
        fallback: Box<Node>,
    },
    /// A special model, as the game's item that draws it.
    Item(String),
    Empty,
    Missing,
}

/// What a definition gives a stack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Look {
    /// A look name that lists models.
    Models(String),
    /// The look of this item of the game.
    Item(String),
    /// The definition asks for something this client answers by the item's name (a drawn bow, the
    /// needle of a compass).
    Unknown,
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

    pub fn look(&self, facts: &Facts) -> Look {
        let mut found = Found {
            text: String::from(MODEL_LOOK),
            parts: 0,
            item: None,
            unknown: false,
        };
        self.root.find(facts, facts.named, &mut found);
        match found {
            Found { unknown: true, .. } => Look::Unknown,
            Found {
                parts: 1,
                item: Some(item),
                ..
            } => Look::Item(item.to_string()),
            Found { text, .. } => Look::Models(text),
        }
    }
}

struct Found<'a> {
    text: String,
    parts: usize,
    /// The last item of the game among the parts.
    item: Option<&'a str>,
    unknown: bool,
}

impl Found<'_> {
    /// Starts the next model; false when there are enough.
    fn next(&mut self) -> bool {
        if self.parts == MAX_PARTS {
            return false;
        }
        if self.parts > 0 {
            self.text.push('+');
        }
        self.parts += 1;
        true
    }
}

/// The game's item that is drawn by a special model.
pub(crate) fn special_item(model: &Value) -> Option<String> {
    let field = |name: &str| Some(plain(model.get(name)?.as_str()?));
    let texture = || field("texture");
    let item = match plain(model.get("type")?.as_str()?) {
        kind @ ("player_head" | "shield" | "trident" | "conduit" | "decorated_pot") => kind.into(),
        "head" => match field("kind")? {
            kind @ ("skeleton" | "wither_skeleton") => format!("{kind}_skull"),
            kind => format!("{kind}_head"),
        },
        "banner" => format!("{}_banner", field("color")?),
        "bed" => format!("{}_bed", texture()?),
        "chest" => match texture()? {
            kind @ ("trapped" | "ender" | "copper") => format!("{kind}_chest"),
            _ => "chest".into(),
        },
        "shulker_box" => match texture()?.strip_prefix("shulker_") {
            Some(colour) => format!("{colour}_shulker_box"),
            None => "shulker_box".into(),
        },
        "standing_sign" => format!("{}_sign", field("wood_type")?),
        "hanging_sign" => format!("{}_hanging_sign", field("wood_type")?),
        "copper_golem_statue" => "copper_golem_statue".into(),
        _ => return None,
    };
    full_id(&item)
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
        "dye" => {
            let seen = |value: &Value| value.as_i64().is_none_or(|value| value as u32 >> 24 != 0);
            Tint::Dye(
                value
                    .get("default")
                    .filter(|value| seen(value))
                    .and_then(colour),
            )
        }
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
        "condition" => Node::Flag {
            by: match property? {
                "custom_model_data" => Some(Question::Data(index(value)?)),
                "broken" => Some(Question::Broken),
                "damaged" => Some(Question::Damaged),
                "using_item" => Some(Question::Used),
                "fishing_rod/cast" => Some(Question::Cast),
                "has_component" => Some(Question::Has {
                    component: full_id(value.get("component")?.as_str()?)?,
                    ignore_default: value.get("ignore_default") == Some(&Value::Bool(true)),
                }),
                _ => None,
            },
            yes: Box::new(inner(value.get("on_true")?)?),
            no: Box::new(inner(value.get("on_false")?)?),
        },
        "select" => {
            let by = match property? {
                "custom_model_data" => Some(Choice::Data(index(value)?)),
                "display_context" => Some(Choice::Place),
                "charge_type" => Some(Choice::Charge),
                "trim_material" => Some(Choice::Trim),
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
            let share = value.get("normalize") != Some(&Value::Bool(false));
            let by = match property? {
                "custom_model_data" => Some(Measure::Data(index(value)?)),
                "damage" => Some(Measure::Damage { share }),
                "count" => Some(Measure::Count { share }),
                "use_duration" if value.get("remaining") != Some(&Value::Bool(true)) => {
                    Some(Measure::UseTicks)
                }
                "crossbow/pull" => Some(Measure::Pull),
                _ => None,
            };
            let mut entries = Vec::new();
            for entry in value.get("entries")?.as_array()? {
                let threshold = entry.get("threshold")?.as_f64()? as f32;
                entries.push((threshold, inner(entry.get("model")?)?));
            }
            entries.sort_by(|a, b| a.0.total_cmp(&b.0));
            Node::Range {
                by,
                scale: value.get("scale").map_or(Some(1.0), Value::as_f64)? as f32,
                entries,
                fallback: Box::new(value.get("fallback").map_or(Some(Node::Missing), inner)?),
            }
        }
        "special" => Node::Item(special_item(value.get("model")?)?),
        "empty" | "bundle/selected_item" => Node::Empty,
        _ => return None,
    })
}

impl Node {
    /// `chosen` is set once the stack has picked a branch by its own data: from there on a question
    /// this client cannot answer is taken as not so, instead of leaving the whole definition.
    fn find<'a>(&'a self, facts: &Facts, chosen: bool, found: &mut Found<'a>) {
        match self {
            Self::Model { id, tints } => {
                if !found.next() {
                    return;
                }
                found.text.push_str(id);
                for (at, tint) in tints.iter().enumerate() {
                    let colour = match *tint {
                        Tint::Constant(colour) => Some(colour),
                        Tint::Data { index, default } => {
                            let own = facts.colors.get(index).map(|colour| *colour as u32 & WHITE);
                            Some(own.unwrap_or(default))
                        }
                        Tint::Dye(default) => facts.dye.or(default),
                        Tint::Potion(default) => Some(facts.potion.unwrap_or(default)),
                    };
                    found.text.push(if at == 0 { '#' } else { ',' });
                    match colour {
                        Some(colour) => {
                            let _ = write!(found.text, "{colour:06x}");
                        }
                        None => found.text.push('-'),
                    }
                }
            }
            Self::Item(name) => {
                if found.next() {
                    found.text.push('=');
                    found.text.push_str(name);
                    found.item = Some(name);
                }
            }
            Self::Missing => {
                if found.next() {
                    found.text.push_str(MISSING_MODEL);
                }
            }
            Self::Empty => {}
            Self::All(models) => {
                for model in models {
                    model.find(facts, chosen, found);
                }
            }
            Self::Flag { by, yes, no } => {
                let by = by.as_ref().filter(|by| chosen || !by.is_by_name());
                let answer = by.map(|by| match by {
                    Question::Data(index) => facts.flags.get(*index) == Some(&true),
                    Question::Broken => facts.broken(),
                    Question::Damaged => facts.damage[1] > 0 && facts.damage[0] > 0,
                    Question::Used => facts.in_use.ticks.is_some(),
                    Question::Cast => facts.in_use.cast,
                    Question::Has {
                        component,
                        ignore_default,
                    } => facts.has(component, *ignore_default),
                });
                let by_data = matches!(by, Some(Question::Data(_)));
                match answer {
                    Some(true) => yes.find(facts, chosen || by_data, found),
                    None if !chosen => found.unknown = true,
                    _ => no.find(facts, chosen, found),
                }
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
                    Some(Choice::Charge) => Some(facts.charge),
                    Some(Choice::Trim) => facts.trim,
                    None if !chosen => {
                        found.unknown = true;
                        return;
                    }
                    None => None,
                };
                let case = value.and_then(|value| models.get(*cases.get(value)?));
                let by_data = matches!(by, Some(Choice::Data(_))) && case.is_some();
                case.unwrap_or(fallback)
                    .find(facts, chosen || by_data, found);
            }
            Self::Range {
                by,
                scale,
                entries,
                fallback,
            } => {
                let by = by.as_ref().filter(|by| chosen || !by.is_by_name());
                if by.is_none() && !chosen {
                    found.unknown = true;
                    return;
                }
                let value = by.map_or(0.0, |by| by.of(facts)) * scale;
                let below = entries.partition_point(|(threshold, _)| *threshold <= value);
                match below.checked_sub(1).and_then(|at| entries.get(at)) {
                    Some((_, model)) => {
                        let by_data = matches!(by, Some(Measure::Data(_)));
                        model.find(facts, chosen || by_data, found);
                    }
                    None => fallback.find(facts, chosen, found),
                }
            }
        }
    }
}

/// The models and colours a look name lists, or `None` for the name of an item.
pub fn look_parts(look: &str) -> Option<impl Iterator<Item = (&str, Vec<Option<u32>>)>> {
    let parts = look.strip_prefix(MODEL_LOOK)?;
    Some(
        parts
            .split('+')
            .filter(|part| !part.is_empty())
            .map(|part| {
                let (model, tints) = part.split_once('#').unwrap_or((part, ""));
                let tints = tints
                    .split(',')
                    .filter(|tint| !tint.is_empty())
                    .map(|tint| u32::from_str_radix(tint, 16).ok())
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

    /// Definitions by name from the bytes of their files.
    pub fn from_files<'a>(files: impl IntoIterator<Item = (&'a str, &'a [u8])>) -> Self {
        let by_name = files
            .into_iter()
            .map(|(name, bytes)| (name.to_string(), ItemDefinition::parse(bytes)))
            .collect();
        Self { by_name }
    }

    pub fn has(&self, name: &str) -> bool {
        self.by_name.contains_key(name)
    }

    /// The look of the definition `name`, or `None` when no pack has one.
    pub fn look(&self, name: &str, facts: &Facts) -> Option<Look> {
        let definition = self.by_name.get(name)?;
        Some(definition.as_ref().map_or_else(
            || Look::Models(format!("{MODEL_LOOK}{MISSING_MODEL}")),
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

    fn models(definition: &ItemDefinition, facts: &Facts) -> String {
        match definition.look(facts) {
            Look::Models(look) => look,
            other => panic!("{other:?}"),
        }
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
                models(&definition, &facts),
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
            models(
                &select,
                &Facts {
                    strings: &strings,
                    ..Facts::at(Place::Gui)
                },
            )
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
            assert_eq!(models(&flag, &facts), format!("look:shop:{name}"));
        }
        let place = definition(&format!(
            r#"{{"type":"select","property":"display_context","cases":[{{"when":["gui","fixed"],"model":{}}}],"fallback":{}}}"#,
            model("flat"),
            model("hand"),
        ));
        assert_eq!(models(&place, &Facts::at(Place::Gui)), "look:shop:flat");
        assert_eq!(models(&place, &Facts::at(Place::Fixed)), "look:shop:flat");
        assert_eq!(models(&place, &Facts::at(Place::Head)), "look:shop:hand");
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
        let look = models(
            &definition,
            &Facts {
                colors: &[7, 0x12_3456],
                dye: Some(0xab_cdef),
                ..Facts::at(Place::Gui)
            },
        );
        assert_eq!(
            look,
            "look:minecraft:item/ring#ff7f00,123456+shop:gem#abcdef"
        );
        let parts: Vec<_> = look_parts(&look).unwrap().collect();
        assert_eq!(
            parts[0],
            (
                "minecraft:item/ring",
                vec![Some(0xff_7f00), Some(0x12_3456)]
            )
        );
        assert_eq!(parts[1], ("shop:gem", vec![Some(0xab_cdef)]));
        assert!(look_parts("minecraft:apple").is_none());
        assert_eq!(look_parts("look:").unwrap().count(), 0);
    }

    #[test]
    fn a_dye_without_alpha_hides_what_it_tints() {
        let look = |default: &str, dye| {
            let definition = definition(&format!(
                r#"{{"type":"model","model":"shop:a","tints":[{{"type":"dye","default":{default}}}]}}"#
            ));
            let facts = Facts {
                dye,
                ..Facts::at(Place::Gui)
            };
            models(&definition, &facts)
        };
        assert_eq!(look("3158271", None), "look:shop:a#-");
        assert_eq!(look("-6265536", None), "look:shop:a#a06540");
        assert_eq!(look("[0.0,0.0,1.0]", None), "look:shop:a#0000ff");
        assert_eq!(look("3158271", Some(0xff00)), "look:shop:a#00ff00");
        let hidden: Vec<_> = look_parts("look:shop:a#-,00ff00").unwrap().collect();
        assert_eq!(hidden, [("shop:a", vec![None, Some(0xff00)])]);
    }

    #[test]
    fn a_question_without_an_answer_leaves_the_item_as_it_is() {
        let bow = r#"{"type":"condition","property":"using_item","on_true":{"type":"model","model":"shop:drawn"},"on_false":{"type":"model","model":"shop:rest"}}"#;
        let plain_bow = definition(bow);
        let at = Facts::at(Place::Gui);
        assert_eq!(plain_bow.look(&at), Look::Unknown);
        let named = Facts { named: true, ..at };
        assert_eq!(models(&plain_bow, &named), "look:shop:rest");
        let with_data = definition(&format!(
            r#"{{"type":"range_dispatch","property":"custom_model_data","entries":[{{"threshold":1,"model":{bow}}}],"fallback":{bow}}}"#
        ));
        assert_eq!(with_data.look(&at), Look::Unknown);
        let floats = Facts {
            floats: &[1.0],
            ..at
        };
        assert_eq!(models(&with_data, &floats), "look:shop:rest");
    }

    #[test]
    fn a_chosen_definition_follows_the_use_of_its_stack() {
        let entry =
            |at: f32, name: &str| format!(r#"{{"threshold":{at},"model":{}}}"#, model(name));
        let using = |property: &str, entries: &str| {
            definition(&format!(
                r#"{{"type":"condition","property":"minecraft:using_item","on_false":{},"on_true":
                    {{"type":"range_dispatch",{property},"entries":[{entries}],"fallback":{}}}}}"#,
                model("rest"),
                model("0"),
            ))
        };
        let bow = using(
            r#""property":"minecraft:use_duration","scale":0.05"#,
            &format!("{},{}", entry(0.65, "1"), entry(0.9, "2")),
        );
        let used = |ticks: Option<f32>, pull: f32| Facts {
            named: true,
            in_use: InUse {
                ticks,
                pull,
                cast: false,
            },
            ..Facts::at(Place::FirstPersonRight)
        };
        for (ticks, name) in [
            (None, "rest"),
            (Some(0.0), "0"),
            (Some(12.0), "0"),
            (Some(13.0), "1"),
            (Some(17.0), "1"),
            (Some(18.0), "2"),
            (Some(500.0), "2"),
        ] {
            let look = models(&bow, &used(ticks, 0.0));
            assert_eq!(look, format!("look:shop:{name}"), "{ticks:?}");
        }
        let crossbow = using(
            r#""property":"crossbow/pull""#,
            &format!("{},{}", entry(0.58, "1"), entry(1.0, "2")),
        );
        for (pull, name) in [(0.0, "0"), (0.58, "1"), (1.0, "2")] {
            let look = models(&crossbow, &used(Some(3.0), pull));
            assert_eq!(look, format!("look:shop:{name}"), "{pull}");
        }
        let rod = definition(&format!(
            r#"{{"type":"condition","property":"fishing_rod/cast","on_true":{},"on_false":{}}}"#,
            model("cast"),
            model("rest"),
        ));
        assert_eq!(models(&rod, &used(None, 0.0)), "look:shop:rest");
        let out = InUse {
            cast: true,
            ..InUse::default()
        };
        let facts = Facts {
            in_use: out,
            ..used(None, 0.0)
        };
        assert_eq!(models(&rod, &facts), "look:shop:cast");
        // Without a choice of the server's the item's name says it, as for the game's own items.
        for definition in [&bow, &crossbow, &rod] {
            let facts = Facts {
                named: false,
                ..used(Some(20.0), 1.0)
            };
            assert_eq!(definition.look(&facts), Look::Unknown);
        }
    }

    #[test]
    fn a_stack_answers_for_its_charge_its_trim_and_its_components() {
        let ask = |question: &str| {
            definition(&format!(
                r#"{{"type":"condition",{question},"on_true":{},"on_false":{}}}"#,
                model("yes"),
                model("no"),
            ))
        };
        let at = Facts::at(Place::Gui);
        let has = |name: &str| {
            ask(&format!(
                r#""property":"has_component","component":"{name}""#
            ))
        };
        let dyed = Facts {
            components: &["minecraft:dyed_color"],
            ..at
        };
        assert_eq!(models(&has("dyed_color"), &dyed), "look:shop:yes");
        assert_eq!(models(&has("minecraft:dyed_color"), &at), "look:shop:no");
        let apple = Facts {
            by_default: &|name| name == "minecraft:food",
            ..at
        };
        assert_eq!(models(&has("food"), &apple), "look:shop:yes");
        let beyond = r#""property":"has_component","component":"food","ignore_default":true"#;
        assert_eq!(models(&ask(beyond), &apple), "look:shop:no");
        for (damage, broken, damaged) in [
            ([0, 432], "no", "no"),
            ([1, 432], "no", "yes"),
            ([430, 432], "no", "yes"),
            ([431, 432], "yes", "yes"),
            ([5, 0], "no", "no"),
        ] {
            let facts = Facts { damage, ..at };
            for (property, name) in [("broken", broken), ("damaged", damaged)] {
                let definition = ask(&format!(r#""property":"{property}""#));
                assert_eq!(models(&definition, &facts), format!("look:shop:{name}"));
            }
        }
        let select = |property: &str, when: &str| {
            definition(&format!(
                r#"{{"type":"select","property":"{property}","cases":[{{"when":"{when}","model":{}}}],"fallback":{}}}"#,
                model("yes"),
                model("no"),
            ))
        };
        let charged = select("minecraft:charge_type", "rocket");
        for (charge, name) in [("none", "no"), ("arrow", "no"), ("rocket", "yes")] {
            let facts = Facts { charge, ..at };
            assert_eq!(models(&charged, &facts), format!("look:shop:{name}"));
        }
        let trimmed = select("trim_material", "minecraft:quartz");
        for (trim, name) in [
            (None, "no"),
            (Some("minecraft:gold"), "no"),
            (Some("minecraft:quartz"), "yes"),
        ] {
            let facts = Facts { trim, ..at };
            assert_eq!(models(&trimmed, &facts), format!("look:shop:{name}"));
        }
    }

    #[test]
    fn damage_and_count_are_measured_as_a_share_or_as_a_number() {
        let range = |property: &str, more: &str, at: f32| {
            definition(&format!(
                r#"{{"type":"range_dispatch","property":"{property}"{more},"entries":[{{"threshold":{at},"model":{}}}],"fallback":{}}}"#,
                model("yes"),
                model("no"),
            ))
        };
        let number = r#","normalize":false"#;
        for (property, more, at, value, name) in [
            ("damage", "", 0.5, [50, 100], "yes"),
            ("damage", "", 0.5, [49, 100], "no"),
            ("damage", number, 7.0, [7, 100], "yes"),
            ("damage", number, 7.0, [6, 100], "no"),
            ("damage", "", 0.1, [5, 0], "no"),
            ("count", "", 0.5, [32, 64], "yes"),
            ("count", "", 0.5, [31, 64], "no"),
            ("count", number, 65.0, [99, 64], "no"),
        ] {
            let mut facts = Facts::at(Place::Gui);
            match property {
                "damage" => facts.damage = value,
                _ => facts.count = value,
            }
            let look = models(&range(property, more, at), &facts);
            assert_eq!(look, format!("look:shop:{name}"), "{property} {value:?}");
        }
    }

    #[test]
    fn special_models_are_the_games_own_items() {
        for (model, item) in [
            (r#""type":"minecraft:player_head""#, "player_head"),
            (r#""type":"head","kind":"zombie""#, "zombie_head"),
            (
                r#""type":"head","kind":"wither_skeleton""#,
                "wither_skeleton_skull",
            ),
            (
                r#""type":"chest","texture":"minecraft:ender""#,
                "ender_chest",
            ),
            (r#""type":"chest","texture":"shop:gold""#, "chest"),
            (
                r#""type":"shulker_box","texture":"minecraft:shulker_pink""#,
                "pink_shulker_box",
            ),
            (
                r#""type":"shulker_box","texture":"minecraft:shulker""#,
                "shulker_box",
            ),
            (r#""type":"bed","texture":"minecraft:lime""#, "lime_bed"),
        ] {
            let special = format!(r#"{{"type":"special","base":"item/x","model":{{{model}}}}}"#);
            let look = definition(&special).look(&Facts::at(Place::Gui));
            assert_eq!(look, Look::Item(format!("minecraft:{item}")));
            let two = format!(
                r#"{{"type":"composite","models":[{special},{}]}}"#,
                super::tests::model("a")
            );
            let look = models(&definition(&two), &Facts::at(Place::Gui));
            assert_eq!(look, format!("look:=minecraft:{item}+shop:a"));
        }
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
        let look = models(&some, &Facts::at(Place::Gui));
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
