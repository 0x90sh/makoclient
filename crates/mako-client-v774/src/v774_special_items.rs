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

/// The item a block display shows instead of the block's own model, which is empty: a pot, a conduit,
/// a banner, a golem statue or a head. Like a chest it stands as the item does, whatever the state
/// says of its turn, its wall or its pose (`1.21.11-shots-displays4`, oracle run 52336741424: a
/// sitting, a running and a star shaped statue all stand).
pub fn displayed_look(block: &str) -> Option<String> {
    if matches!(block, "decorated_pot" | "conduit") {
        return Some(block.to_string());
    }
    if let Some(colour) = block.strip_suffix("_banner") {
        let colour = colour.strip_suffix("_wall").unwrap_or(colour);
        return Some(format!("{colour}_banner"));
    }
    if block != "piston_head" && (block.ends_with("_head") || block.ends_with("_skull")) {
        return Some(block.replace("_wall_", "_"));
    }
    (block.ends_with("copper_golem_statue")).then(|| format!("{block}{POSE}standing"))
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
                        let top = resized(top, image.width, image.height);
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
        safe(pattern).then_some((pattern, dye(colour)?))
    });
    (dye(colour), layers.collect())
}

fn picture_of(read: &mut Read<'_>, name: &str) -> Option<Image> {
    let bytes = read(&format!("assets/minecraft/textures/{name}.png"))?;
    let image = decode_png(&bytes).ok()?;
    (image.width > 0 && image.height > 0).then_some(image)
}

/// An item of the game as hands, frames and the ground draw it: a special one from its shape,
/// another from its model with textures of at most `finest` texels.
pub fn held_item(jar: &mut VersionJar, look: &str, finest: u32) -> Option<HeldSprite> {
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
    jar.held_item_v774(model_look(look), finest)
}

/// `look` without what [`write_state`] added: a trim stays, it is a model of its own.
fn model_look(look: &str) -> &str {
    if has_state(look) { split(look).0 } else { look }
}

/// The faces of `special` with their pictures side by side in the sprite's own atlas, those of a
/// pack with more texels than the atlas has room for made smaller.
fn sprite(read: &mut Read<'_>, special: &Special, frame: HeldSprite) -> Option<HeldSprite> {
    let mut limits = [64, 32].into_iter();
    limits.find_map(|limit| sprite_within(read, special, frame.clone(), limit))
}

/// `image` at half its size until no side is longer than `limit`.
fn shrunk(mut image: Image, limit: u32) -> Image {
    while image.width.max(image.height) > limit && image.width > 1 && image.height > 1 {
        let (width, height) = (image.width / 2, image.height / 2);
        let texel = |x: u32, y: u32| ((y * image.width + x) * 4) as usize;
        let mut rgba = Vec::with_capacity((width * height * 4) as usize);
        for (y, x) in (0..height).flat_map(|y| (0..width).map(move |x| (y, x))) {
            let four = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(i, j)| texel(2 * x + i, 2 * y + j));
            let alpha: u32 = four.iter().map(|at| u32::from(image.rgba[at + 3])).sum();
            for channel in 0..3 {
                let light = |at: &usize| {
                    u32::from(image.rgba[at + channel]) * u32::from(image.rgba[at + 3])
                };
                let sum: u32 = four.iter().map(light).sum();
                rgba.push((sum / alpha.max(1)) as u8);
            }
            rgba.push((alpha / 4) as u8);
        }
        image = Image {
            width,
            height,
            rgba,
        };
    }
    image
}

/// `image` with `width` by `height` texels, each the nearest one.
fn resized(image: Image, width: u32, height: u32) -> Image {
    if (image.width, image.height) == (width, height) {
        return image;
    }
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for (y, x) in (0..height).flat_map(|y| (0..width).map(move |x| (y, x))) {
        let (from_x, from_y) = (x * image.width / width, y * image.height / height);
        let at = ((from_y * image.width + from_x) * 4) as usize;
        rgba.extend_from_slice(&image.rgba[at..at + 4]);
    }
    Image {
        width,
        height,
        rgba,
    }
}

fn sprite_within(
    read: &mut Read<'_>,
    special: &Special,
    mut frame: HeldSprite,
    limit: u32,
) -> Option<HeldSprite> {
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
                    let image = shrunk(image, limit);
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

#[cfg(test)]
mod tests {
    use mako_assets::{HeldModel, ICON, MinecraftDir, encode_png};
    use mako_protocol::v774::slot::{BannerPatternData, BannerPatternLayer};

    use super::*;

    #[test]
    fn a_piston_head_is_no_head() {
        assert_eq!(displayed_look("piston_head"), None);
        let zombie = displayed_look("zombie_wall_head");
        assert_eq!(zombie.as_deref(), Some("zombie_head"));
        let red = displayed_look("red_wall_banner");
        assert_eq!(red.as_deref(), Some("red_banner"));
    }

    /// The kinds of special models with a definition of each, as short as the game's own.
    fn definitions() -> Vec<(&'static str, String)> {
        let plain = |kind: &str, rest: &str| {
            format!(
                r#"{{"model":{{"type":"minecraft:special","base":"minecraft:item/base","model":{{"type":"minecraft:{kind}"{rest}}}}}}}"#
            )
        };
        let special = |rest: &str| {
            format!(
                r#"{{"type":"minecraft:special","base":"minecraft:item/base","model":{{"type":"minecraft:{rest}"}}}}"#
            )
        };
        let golem = |pose: &str| {
            special(&format!(
                r#"copper_golem_statue","pose":"{pose}","texture":"minecraft:textures/entity/copper_golem/copper_golem.png"#
            ))
        };
        vec![
            (
                "ender_chest",
                plain("chest", r#","texture":"minecraft:ender""#),
            ),
            (
                "chest",
                format!(
                    r#"{{"model":{{"type":"minecraft:select","cases":[{{"model":{},"when":["12-24"]}}],"fallback":{}}}}}"#,
                    special(r#"chest","texture":"minecraft:christmas"#),
                    special(r#"chest","texture":"minecraft:normal"#),
                ),
            ),
            ("red_bed", plain("bed", r#","texture":"minecraft:red""#)),
            (
                "shulker_box",
                plain("shulker_box", r#","texture":"minecraft:shulker""#),
            ),
            ("red_banner", plain("banner", r#","color":"red""#)),
            ("decorated_pot", plain("decorated_pot", "")),
            ("conduit", plain("conduit", "")),
            (
                "shield",
                format!(
                    r#"{{"model":{{"type":"minecraft:condition","on_true":{0},"on_false":{0}}}}}"#,
                    special("shield"),
                ),
            ),
            (
                "copper_golem_statue",
                format!(
                    r#"{{"model":{{"type":"minecraft:select","cases":[{{"model":{},"when":"star"}}],"fallback":{}}}}}"#,
                    golem("star"),
                    golem("standing"),
                ),
            ),
        ]
    }

    /// The files of a game whose textures are all one colour.
    fn files(path: &str) -> Option<Vec<u8>> {
        if let Some(item) = path.strip_prefix("assets/minecraft/items/") {
            let item = item.strip_suffix(".json")?;
            let known = definitions().into_iter().find(|(name, _)| *name == item)?;
            return Some(known.1.into_bytes());
        }
        let texture = path.strip_prefix("assets/minecraft/textures/")?;
        let (width, height) = match texture {
            t if t.contains("decorated_pot_base") => (32, 32),
            t if t.contains("decorated_pot") => (16, 16),
            t if t.contains("conduit") => (32, 16),
            _ => (64, 64),
        };
        let shade = texture.bytes().fold(0u8, u8::wrapping_add) | 1;
        encode_png(&Image {
            width,
            height,
            rgba: [shade, 200, 200, 255].repeat((width * height) as usize),
        })
        .ok()
    }

    fn frame() -> HeldSprite {
        HeldSprite {
            model: HeldModel {
                quads: Vec::new(),
                block: true,
                frame_turned: false,
                third_person: Default::default(),
                first_person: Default::default(),
                head: Default::default(),
            },
            special: None,
            atlas: Image {
                width: HELD_ATLAS,
                height: HELD_ATLAS,
                rgba: vec![0; (HELD_ATLAS * HELD_ATLAS * 4) as usize],
            },
            textures: Default::default(),
            first_person_left: None,
            contexts: Box::default(),
            stack_colour: 0xff_ffff,
            more: Vec::new(),
        }
    }

    fn baked(look: &str) -> HeldSprite {
        let read = &mut |path: &str| files(path);
        let special = special(read, look).unwrap_or_else(|| panic!("{look} has no shape"));
        sprite(read, &special, frame()).unwrap_or_else(|| panic!("{look} has no faces"))
    }

    /// Every texel a face shows is painted, and every face looks away from its corners' order.
    #[test]
    fn every_kind_of_special_item_has_a_painted_shape() {
        let raised = ["shield_blocking"];
        let names = definitions();
        let names = names.iter().map(|(name, _)| *name).chain(raised);
        for name in names {
            let sprite = baked(&format!("minecraft:{name}"));
            assert!(sprite.model.quads.len() >= 6, "{name}");
            for quad in &sprite.model.quads {
                let middle: [f32; 2] =
                    std::array::from_fn(|i| quad.uv.iter().map(|uv| uv[i]).sum::<f32>() / 4.0);
                let at = (middle[1] as u32 * HELD_ATLAS + middle[0] as u32) as usize * 4;
                assert_eq!(
                    sprite.atlas.rgba[at + 3],
                    255,
                    "{name}: a face without a picture"
                );
                let corner = quad.corners.map(glam::Vec3::from);
                let turn = (corner[3] - corner[0]).cross(corner[1] - corner[0]);
                assert!(
                    turn.dot(quad.normal.into()) > 0.0,
                    "{name}: a face inside out"
                );
            }
        }
    }

    #[test]
    fn the_plain_item_is_chosen_and_a_statue_keeps_its_pose() {
        let read = &mut |path: &str| files(path);
        let chest = special(read, "minecraft:chest").unwrap();
        let texture = chest.elements[0]["faces"]["up"]["texture"].as_str();
        assert_eq!(
            texture,
            Some("entity/chest/normal"),
            "not the Christmas one"
        );
        let top = |look: &str| {
            let quads = baked(look).model.quads;
            let heights = quads.iter().flat_map(|quad| quad.corners.map(|c| c[1]));
            heights.fold(f32::MAX, f32::min)
        };
        let plain = baked("minecraft:copper_golem_statue");
        assert_ne!(plain, baked("minecraft:copper_golem_statue|pose:star"));
        assert_eq!(plain, baked("minecraft:copper_golem_statue|pose:standing"));
        assert!(top("minecraft:copper_golem_statue") >= -0.01);
    }

    #[test]
    fn only_the_state_of_a_special_item_is_taken_off_its_name() {
        for look in [
            "minecraft:iron_boots|trim:minecraft:quartz",
            "minecraft:leather_boots|tint:ff0000",
            "minecraft:leather_boots|trim:minecraft:gold|tint:ff0000",
            "minecraft:potion|tint:33ebff",
            "minecraft:apple",
        ] {
            assert_eq!(model_look(look), look);
        }
        assert_eq!(
            model_look("minecraft:shield|banner:14:"),
            "minecraft:shield"
        );
        assert_eq!(
            model_look("minecraft:decorated_pot|sherds:brick,"),
            "minecraft:decorated_pot"
        );
    }

    /// A pack with four times the texels: the item has the same faces, with a smaller picture.
    #[test]
    fn a_pack_with_large_pictures_still_shows_every_kind() {
        let read = &mut |path: &str| {
            let bytes = files(path)?;
            let Ok(image) = decode_png(&bytes) else {
                return Some(bytes);
            };
            encode_png(&resized(image.clone(), image.width * 4, image.height * 4)).ok()
        };
        for (name, _) in definitions() {
            // Banners take their patterns in one size only.
            if name == "red_banner" {
                continue;
            }
            let look = format!("minecraft:{name}");
            let shape = special(read, &look).unwrap_or_else(|| panic!("{name}"));
            let large = sprite(read, &shape, frame()).unwrap_or_else(|| panic!("{name}"));
            assert_eq!(
                large.model.quads.len(),
                baked(&look).model.quads.len(),
                "{name}"
            );
        }
    }

    #[test]
    fn a_smaller_picture_keeps_its_colours_beside_clear_texels() {
        let mut image = Image {
            width: 128,
            height: 128,
            rgba: vec![0; 128 * 128 * 4],
        };
        image.rgba[..4].copy_from_slice(&[200, 100, 50, 255]);
        let small = shrunk(image, 64);
        assert_eq!((small.width, small.height), (64, 64));
        assert_eq!(small.rgba[..4], [200, 100, 50, 63]);
    }

    #[test]
    fn patterns_and_sherds_go_from_the_stack_into_the_picture() {
        let mut lookups = RegistryLookups::empty();
        lookups.set_names(
            "minecraft:item",
            &[
                "minecraft:brick".into(),
                "minecraft:heart_pottery_sherd".into(),
            ],
        );
        let layer = |pattern: &str, color| BannerPatternLayer {
            pattern: RegistryHolder::Direct(Box::new(BannerPatternData {
                asset_id: format!("minecraft:{pattern}"),
                translation_key: String::new(),
            })),
            color,
        };
        let look = |name: &str, added| {
            let mut look = name.to_string();
            let stack = Slot {
                count: 1,
                added,
                ..Slot::default()
            };
            write_state(name, &stack, &lookups, &mut look);
            look
        };
        let shield = "minecraft:shield";
        assert_eq!(look(shield, vec![]), shield);
        let layers = DataComponent::BannerPatterns(vec![layer("creeper", 4), layer("cross", 11)]);
        let patterned = look(shield, vec![DataComponent::BaseColor(14), layers.clone()]);
        assert_eq!(patterned, "minecraft:shield|banner:14:creeper.4,cross.11,");
        assert_ne!(baked(&patterned).atlas, baked(shield).atlas);
        let banner = look("minecraft:red_banner", vec![layers]);
        assert_eq!(banner, "minecraft:red_banner|banner::creeper.4,cross.11,");
        assert_ne!(baked(&banner).atlas, baked("minecraft:red_banner").atlas);
        let sherds = vec![DataComponent::PotDecorations(vec![1, 0, 0, 1])];
        let pot = look("minecraft:decorated_pot", sherds);
        assert_eq!(pot.matches("heart_pottery_sherd").count(), 2);
        assert_ne!(baked(&pot).atlas, baked("minecraft:decorated_pot").atlas);
        // A name from a server cannot leave the folder.
        let odd = look(
            shield,
            vec![DataComponent::BannerPatterns(vec![layer("../../x", 1)])],
        );
        assert_eq!(patterns(split(&odd).1).1, []);
    }

    /// With the game installed: every item it has draws something in every place.
    #[test]
    fn no_item_of_the_installed_game_is_missing_anywhere() {
        let Some(mut jar) = MinecraftDir::locate()
            .ok()
            .and_then(|dir| dir.version(crate::v774_game::VERSION_ID).ok())
        else {
            return;
        };
        let names = jar.names_with("assets/minecraft/items/", ".json");
        assert!(names.len() > 1000, "{}", names.len());
        let mut missing = Vec::new();
        for file in names {
            let name = &file["assets/minecraft/items/".len()..file.len() - ".json".len()];
            let look = format!("minecraft:{name}");
            let Some(sprite) = held_item(&mut jar, &look, ICON) else {
                missing.push(format!("{name}: nothing"));
                continue;
            };
            // A head has its faces with the skin of its profile, a trident in the hand its own.
            if sprite.model.quads.is_empty() && sprite.special.is_none() {
                missing.push(format!("{name}: no faces"));
            }
            let contexts = &sprite.contexts;
            for (place, display) in [
                ("first person", &sprite.model.first_person),
                ("third person", &sprite.model.third_person),
                ("head", &sprite.model.head),
                ("ground", &contexts.ground),
                ("frame", &contexts.fixed),
                ("slot", &contexts.gui),
            ] {
                if display.scale.contains(&0.0) {
                    missing.push(format!("{name}: no size in {place}"));
                }
            }
        }
        let trimmed = held_item(&mut jar, "minecraft:iron_boots|trim:minecraft:quartz", ICON);
        assert!(trimmed.is_some());
        assert_ne!(
            trimmed,
            held_item(&mut jar, "minecraft:iron_boots", ICON),
            "the trim is lost"
        );
        // Air has a definition too, and nothing to show.
        missing.retain(|line| !line.starts_with("air: "));
        assert!(missing.is_empty(), "{missing:#?}");
    }
}
