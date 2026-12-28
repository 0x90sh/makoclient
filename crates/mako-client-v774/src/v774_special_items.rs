//! The items that the game draws from the shape of a block or an entity instead of a model file:
//! chests, beds, shulker boxes, banners, shields, decorated pots, the conduit and the copper golem
//! statue. One shape serves the slots, both hands, item frames, displays and what lies on the
//! ground; how it is turned and scaled in each place says the definition's `base` model.

use std::fmt::Write;

use mako_assets::{HELD_ATLAS, HeldQuad, HeldSprite, Image, TINT_NONE, VersionJar, decode_png};
use mako_protocol::v774::slot::{DataComponent, RegistryHolder, Slot};
use mako_world_v774::RegistryLookups;
use serde_json::Value;

use crate::v774_game::banners;
use crate::v774_icons::{face_frame, special_elements, strip_namespace};

type Vec3 = [f32; 3];
type Read<'a> = dyn FnMut(&str) -> Option<Vec<u8>> + 'a;

/// The texture of banners and shields, which is made from the stack's patterns.
pub(crate) const CLOTH: &str = "special/cloth";
/// Between an item's name and what its stack changes about the shape.
const BANNER: &str = "|banner:";
const SHERDS: &str = "|sherds:";
const POSE: &str = "|pose:";
const MAX_LAYERS: usize = 16;
const WHITE: usize = 0;

/// The shape of a special item.
pub(crate) struct Special {
    /// The model with the displays.
    pub base: String,
    /// Boxes and faces like those of a model file, with the textures by their path.
    pub elements: Vec<Value>,
    pub cloth: Option<Image>,
}

/// Writes what the stack changes about the shape, to stand behind the item's name:
/// `|banner:<colour of a shield>:<pattern>.<dye>,..`, `|sherds:<back>,<left>,<right>,<front>` or
/// `|pose:<pose>`. Says whether there is anything.
pub fn write_state(name: &str, stack: &Slot, lookups: &RegistryLookups, out: &mut String) -> bool {
    let short = strip_namespace(name);
    if short == "shield" || short.ends_with("_banner") {
        let colour = stack.added.iter().find_map(|component| match component {
            DataComponent::BaseColor(dye) if short == "shield" => Some(*dye),
            _ => None,
        });
        let layers = stack.added.iter().find_map(|component| match component {
            DataComponent::BannerPatterns(layers) if !layers.is_empty() => Some(layers),
            _ => None,
        });
        if colour.is_none() && layers.is_none() {
            return false;
        }
        out.push_str(BANNER);
        if let Some(colour) = colour {
            let _ = write!(out, "{colour}");
        }
        out.push(':');
        for layer in layers.into_iter().flatten().take(MAX_LAYERS) {
            let pattern = match &layer.pattern {
                RegistryHolder::Registry(id) => lookups.name("minecraft:banner_pattern", *id),
                RegistryHolder::Direct(data) => Some(data.asset_id.as_str()),
            };
            if let Some(pattern) = pattern {
                let _ = write!(out, "{}.{},", strip_namespace(pattern), layer.color);
            }
        }
        return true;
    }
    if short == "decorated_pot" {
        let sherds = stack.added.iter().find_map(|component| match component {
            DataComponent::PotDecorations(items) => Some(items),
            _ => None,
        });
        let Some(sherds) = sherds else { return false };
        out.push_str(SHERDS);
        for id in sherds.iter().take(4) {
            let sherd = lookups.item_name(*id).map_or("brick", strip_namespace);
            let _ = write!(out, "{sherd},");
        }
        return true;
    }
    if !short.ends_with("copper_golem_statue") {
        return false;
    }
    let pose = stack.added.iter().find_map(|component| match component {
        DataComponent::BlockState(properties) => properties
            .iter()
            .find(|(key, _)| key == "copper_golem_pose"),
        _ => None,
    });
    pose.is_some_and(|(_, pose)| write!(out, "{POSE}{pose}").is_ok())
}

/// Whether [`write_state`] put something behind the name.
pub fn has_state(look: &str) -> bool {
    [BANNER, SHERDS, POSE].iter().any(|key| look.contains(key))
}

/// The item and what [`write_state`] put behind it.
fn split(look: &str) -> (&str, &str) {
    look.split_at(look.find('|').unwrap_or(look.len()))
}

/// The shape of `look`, an item's name with or without its state; `None` for an item with a model
/// file and for heads and tridents, which are drawn elsewhere.
pub(crate) fn special(read: &mut Read<'_>, look: &str) -> Option<Special> {
    let (item, state) = split(look);
    let item = strip_namespace(item);
    let raised = item == "shield_blocking";
    let file = if raised { "shield" } else { item };
    let path = format!("assets/minecraft/items/{file}.json");
    let definition: Value = serde_json::from_slice(&read(&path)?).ok()?;
    let pose = state.strip_prefix(POSE);
    let node = special_node(definition.get("model")?, pose)?;
    let model = node.get("model")?;
    let kind = strip_namespace(model.get("type")?.as_str()?);
    let base = if raised {
        "item/shield_blocking".to_string()
    } else {
        strip_namespace(node.get("base")?.as_str()?).to_string()
    };
    let mut elements = special_elements(kind, model)?;
    let cloth = match kind {
        "banner" => {
            let colour = model.get("color")?.as_str()?;
            let colour = banners::dye_of(colour)?;
            let (_, layers) = patterns(state);
            Some(banners::texture(colour, &layers, read)?)
        }
        "shield" => {
            let plain = state.is_empty();
            let picture = if plain {
                "entity/shield_base_nopattern"
            } else {
                "entity/shield_base"
            };
            let mut image = picture_of(read, picture)?;
            if !plain {
                let (colour, layers) = patterns(state);
                let ground = [("base", colour.unwrap_or(WHITE))];
                for &(pattern, dye) in ground.iter().chain(&layers) {
                    let path = format!("entity/shield/{pattern}");
                    if let Some(top) = picture_of(read, &path) {
                        banners::lay_over(&mut image, &top, dye);
                    }
                }
            }
            Some(image)
        }
        _ => None,
    };
    if let Some(sherds) = state.strip_prefix(SHERDS) {
        for (wall, sherd) in sherds.split(',').take(4).enumerate() {
            if let Some(name) = sherd.strip_suffix("_pottery_sherd").filter(|n| safe(n)) {
                let path = format!("entity/decorated_pot/{name}_pottery_pattern");
                crate::v774_icons::set_pot_wall(&mut elements, wall, &path);
            }
        }
    }
    Some(Special {
        base,
        elements,
        cloth,
    })
}

/// The special node of a definition for the plain item: a golem's in `pose`, a chest without its
/// Christmas picture, a shield that is not raised.
fn special_node<'a>(node: &'a Value, pose: Option<&str>) -> Option<&'a Value> {
    let kind = node.get("type").and_then(Value::as_str);
    if kind.map(strip_namespace) == Some("special") {
        return Some(node);
    }
    if let Some(pose) = pose {
        let cases = node.get("cases").and_then(Value::as_array)?;
        let case = cases.iter().find(|case| case["when"] == pose);
        if let Some(case) = case {
            return special_node(case.get("model")?, None);
        }
    }
    for key in ["fallback", "on_false", "on_true"] {
        if let Some(found) = node.get(key).and_then(|node| special_node(node, None)) {
            return Some(found);
        }
    }
    ["entries", "cases", "models"].iter().find_map(|key| {
        let entries = node.get(key)?.as_array()?;
        entries
            .iter()
            .find_map(|entry| special_node(entry.get("model").unwrap_or(entry), None))
    })
}

fn safe(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// The colour of a shield and the pattern layers (pattern, dye) behind [`BANNER`].
fn patterns(state: &str) -> (Option<usize>, Vec<(&str, usize)>) {
    let dye = |text: &str| text.parse().ok().filter(|dye| *dye < banners::DYES);
    let Some((colour, layers)) = state
        .strip_prefix(BANNER)
        .and_then(|rest| rest.split_once(':'))
    else {
        return (None, Vec::new());
    };
    let layers = layers.split(',').take(MAX_LAYERS).filter_map(|layer| {
        let (pattern, colour) = layer.rsplit_once('.')?;
        Some((pattern, dye(colour)?)).filter(|_| safe(pattern))
    });
    (dye(colour), layers.collect())
}

fn picture_of(read: &mut Read<'_>, name: &str) -> Option<Image> {
    let bytes = read(&format!("assets/minecraft/textures/{name}.png"))?;
    let image = decode_png(&bytes).ok()?;
    (image.width > 0 && image.height > 0).then_some(image)
}

/// An item of the game as hands, frames and the ground draw it: a special one from its shape,
/// another from its model.
pub fn held_item(jar: &mut VersionJar, look: &str) -> Option<HeldSprite> {
    let item = split(look).0;
    // Heads have quads of their own, with the skin of their profile.
    let head = item.ends_with("_head") || item.ends_with("_skull");
    if !head
        && let Some(special) = special(&mut |path| jar.read(path).ok(), look)
        && let Some(frame) = jar.held_base_v774(&special.base)
        && let Some(sprite) = sprite(&mut |path| jar.read(path).ok(), &special, frame)
    {
        return Some(sprite);
    }
    jar.held_item_v774(item)
}

/// The faces of `special` with their pictures side by side in the sprite's own atlas.
fn sprite(read: &mut Read<'_>, special: &Special, mut frame: HeldSprite) -> Option<HeldSprite> {
    let mut placed: Vec<(&str, [u32; 2], [u32; 2])> = Vec::new();
    let mut shelf = [0u32; 3];
    let side = HELD_ATLAS;
    let mut quads = Vec::new();
    for element in &special.elements {
        let corner = |key: &str| triple(element.get(key)?.as_array()?);
        let (from, to) = (corner("from")?, corner("to")?);
        for (name, face) in element.get("faces")?.as_object()? {
            let texture = face.get("texture")?.as_str()?;
            let known = placed.iter().position(|(name, ..)| *name == texture);
            let at = match known {
                Some(at) => at,
                None => {
                    let image = match &special.cloth {
                        Some(cloth) if texture == CLOTH => cloth.clone(),
                        _ => picture_of(read, texture)?,
                    };
                    let [x, y, tall] = shelf;
                    let (x, y, tall) = if x + image.width > side {
                        (0, y + tall, 0)
                    } else {
                        (x, y, tall)
                    };
                    if x + image.width > side || y + image.height > side {
                        log::warn!("{texture} has no room beside the item's other pictures");
                        return None;
                    }
                    for row in 0..image.height {
                        let from = (row * image.width * 4) as usize;
                        let to = (((y + row) * side + x) * 4) as usize;
                        let length = (image.width * 4) as usize;
                        frame.atlas.rgba[to..to + length]
                            .copy_from_slice(&image.rgba[from..from + length]);
                    }
                    shelf = [x + image.width, y, tall.max(image.height)];
                    placed.push((texture, [x, y], [image.width, image.height]));
                    placed.len() - 1
                }
            };
            let (_, start, size) = placed[at];
            quads.push(quad(name, face, (from, to), start, size)?);
        }
    }
    if quads.is_empty() {
        return None;
    }
    frame.model.quads = quads;
    Some(frame)
}

fn triple(values: &[Value]) -> Option<Vec3> {
    let number = |i: usize| values.get(i).and_then(Value::as_f64).map(|v| v as f32);
    Some([number(0)?, number(1)?, number(2)?])
}

fn quad(
    name: &str,
    face: &Value,
    (from, to): (Vec3, Vec3),
    start: [u32; 2],
    size: [u32; 2],
) -> Option<HeldQuad> {
    use glam::Vec3 as V;
    let (origin, across, down) = match face.get("frame").and_then(Value::as_array) {
        Some(frame) => (
            triple(frame)?,
            triple(frame.get(3..)?)?,
            triple(frame.get(6..)?)?,
        ),
        None => face_frame(name, from, to)?,
    };
    let [origin, across, down] = [origin, across, down].map(|v| V::from(v) / 16.0);
    let uv = face.get("uv")?.as_array()?;
    let uv = |i: usize| uv.get(i).and_then(Value::as_f64).map(|v| v as f32);
    let texel = |axis: usize, value: f32| start[axis] as f32 + value * size[axis] as f32 / 16.0;
    let (u0, u1) = (texel(0, uv(0)?), texel(0, uv(2)?));
    let (v0, v1) = (texel(1, uv(1)?), texel(1, uv(3)?));
    let mut corners = [
        origin,
        origin + across,
        origin + across + down,
        origin + down,
    ];
    let mut uvs = [[u0, v0], [u1, v0], [u1, v1], [u0, v1]];
    let outward = V::from(match name {
        "up" => [0.0, 1.0, 0.0],
        "down" => [0.0, -1.0, 0.0],
        "north" => [0.0, 0.0, -1.0],
        "south" => [0.0, 0.0, 1.0],
        "east" => [1.0, 0.0, 0.0],
        _ => [-1.0, 0.0, 0.0],
    });
    // Seen from outside the corners run clockwise; a mirrored picture runs the other way round.
    let mut normal = down.cross(across).normalize_or_zero();
    if normal.dot(outward) < 0.0 {
        normal = -normal;
        corners = [corners[1], corners[0], corners[3], corners[2]];
        uvs = [uvs[1], uvs[0], uvs[3], uvs[2]];
    }
    Some(HeldQuad {
        corners: corners.map(|corner| corner.to_array()),
        uv: uvs,
        normal: normal.to_array(),
        tint: TINT_NONE,
    })
}
