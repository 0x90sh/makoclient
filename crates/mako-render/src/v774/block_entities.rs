//! Chests and beds are drawn by the game as block entity models, so their
//! block models hold nothing but a particle texture. This module builds the
//! same shapes from their public layouts (the Minecraft Wiki's descriptions
//! of the models and of the 64x64 textures) as ordinary block quads, with the
//! textures read from the player's own jar at runtime.
//!
//! Everything is built for a block that faces south, then turned about the
//! block's vertical axis. Positions are in sixteenths of a block, texture
//! coordinates in texture pixels.

use std::sync::LazyLock;

/// The side length of the entity textures the layouts below assume.
pub const TEXTURE_SIZE: f32 = 64.0;

/// Face directions, in the order of `mako_assets::Dir::ALL`.
pub const UP: u8 = 0;
pub const DOWN: u8 = 1;
pub const NORTH: u8 = 2;
pub const SOUTH: u8 = 3;
pub const EAST: u8 = 4;
pub const WEST: u8 = 5;

/// One textured face: four corners seen from outside as top-left,
/// bottom-left, bottom-right, top-right, each with a texture position.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShapeQuad {
    pub corners: [[f32; 3]; 4],
    pub uvs: [[f32; 2]; 4],
    pub direction: u8,
}

/// A block's shape: its faces, the texture they use and the outline boxes.
#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    pub texture: String,
    /// The texture's size in pixels, as the layout below assumes.
    pub size: [f32; 2],
    pub quads: Vec<ShapeQuad>,
    pub boxes: Vec<[[f32; 3]; 2]>,
}

/// The block names with a shape, as `(texture tile, kind)`.
pub fn texture_of(short_name: &str) -> Option<String> {
    match short_name {
        name if is_chest(name) => {
            chest_texture(name, ChestPart::Single).map(|texture| texture.to_string())
        }
        "shulker_box" => Some("entity/shulker/shulker".to_string()),
        name => {
            if let Some(color) = name.strip_suffix("_shulker_box") {
                return BED_COLORS
                    .contains(&color)
                    .then(|| format!("entity/shulker/shulker_{color}"));
            }
            let color = name.strip_suffix("_bed")?;
            BED_COLORS
                .contains(&color)
                .then(|| format!("entity/bed/{color}"))
        }
    }
}

/// Which half of a double chest a chest block is, by its `type`. Seen by the chest itself: a
/// `right` one that faces south has its other half in the east (the outlines of the real client,
/// `1.21.11-block-probe`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ChestPart {
    Single,
    Left,
    Right,
}

pub const BED_COLORS: [&str; 16] = [
    "white",
    "orange",
    "magenta",
    "light_blue",
    "yellow",
    "lime",
    "pink",
    "gray",
    "light_gray",
    "cyan",
    "purple",
    "blue",
    "brown",
    "green",
    "red",
    "black",
];

/// The shape of a block, `None` when it is drawn by its normal model.
pub fn shape_of(short_name: &str, properties: &[(Box<str>, Box<str>)]) -> Option<Shape> {
    if let Some((wood, kind)) = sign_of(short_name) {
        return Some(sign_shape(wood, kind, properties));
    }
    if let Some(skull) = skull_of(short_name) {
        return Some(skull_shape(skull, properties));
    }
    let mut texture = texture_of(short_name)?;
    let property = |key: &str| {
        properties
            .iter()
            .find(|(name, _)| name.as_ref() == key)
            .map(|(_, value)| value.as_ref())
    };
    if is_shulker(short_name) {
        let (quads, boxes) = shulker(property("facing").unwrap_or("up"));
        return Some(Shape {
            texture,
            size: [TEXTURE_SIZE; 2],
            quads,
            boxes,
        });
    }
    let turns = turns_of(property("facing").unwrap_or("south"));
    let (mut quads, boxes) = if short_name.ends_with("_bed") {
        bed(property("part") == Some("head"))
    } else {
        let part = chest_part_of(short_name, properties);
        texture = chest_texture(short_name, part)?.to_string();
        chest(part)
    };
    for quad in &mut quads {
        *quad = turn(*quad, turns);
    }
    let boxes = boxes.into_iter().map(|b| turn_box(b, turns)).collect();
    Some(Shape {
        texture,
        size: [TEXTURE_SIZE; 2],
        quads,
        boxes,
    })
}

/// Quarter turns from south: south, west, north, east.
pub(super) fn turns_of(facing: &str) -> u8 {
    match facing {
        "west" => 1,
        "north" => 2,
        "east" => 3,
        _ => 0,
    }
}

fn facing_turns(properties: &[(Box<str>, Box<str>)]) -> u8 {
    properties
        .iter()
        .find(|(name, _)| name.as_ref() == "facing")
        .map_or(0, |(_, value)| turns_of(value))
}

fn turn_point(point: [f32; 3], turns: u8) -> [f32; 3] {
    let (mut x, mut z) = (point[0] - 8.0, point[2] - 8.0);
    for _ in 0..turns {
        (x, z) = (-z, x);
    }
    [x + 8.0, point[1], z + 8.0]
}

fn turn_direction(direction: u8, turns: u8) -> u8 {
    // South, west, north, east: each quarter turn moves to the next.
    const RING: [u8; 4] = [SOUTH, WEST, NORTH, EAST];
    match RING.iter().position(|&d| d == direction) {
        Some(index) => RING[(index + usize::from(turns)) % 4],
        None => direction,
    }
}

pub(super) fn turn(quad: ShapeQuad, turns: u8) -> ShapeQuad {
    ShapeQuad {
        corners: quad.corners.map(|p| turn_point(p, turns)),
        uvs: quad.uvs,
        direction: turn_direction(quad.direction, turns),
    }
}

fn turn_box(b: [[f32; 3]; 2], turns: u8) -> [[f32; 3]; 2] {
    let a = turn_point(b[0], turns);
    let c = turn_point(b[1], turns);
    [
        [a[0].min(c[0]), a[1].min(c[1]), a[2].min(c[2])],
        [a[0].max(c[0]), a[1].max(c[1]), a[2].max(c[2])],
    ]
}

/// The corners of a unit cube's face in the order top-left, bottom-left,
/// bottom-right, top-right seen from outside (the order the liquid and
/// element faces use).
const FACE_CORNERS: [[[f32; 3]; 4]; 6] = [
    [
        [0.0, 1.0, 1.0],
        [1.0, 1.0, 1.0],
        [1.0, 1.0, 0.0],
        [0.0, 1.0, 0.0],
    ],
    [
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.0, 0.0, 1.0],
        [0.0, 0.0, 1.0],
    ],
    [
        [1.0, 1.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
    ],
    [
        [0.0, 1.0, 1.0],
        [0.0, 0.0, 1.0],
        [1.0, 0.0, 1.0],
        [1.0, 1.0, 1.0],
    ],
    [
        [1.0, 1.0, 1.0],
        [1.0, 0.0, 1.0],
        [1.0, 0.0, 0.0],
        [1.0, 1.0, 0.0],
    ],
    [
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 0.0],
        [0.0, 0.0, 1.0],
        [0.0, 1.0, 1.0],
    ],
];

/// How a face maps onto its texture rectangle: which block axis the texture's
/// u and v run along and whether they run against it.
#[derive(Debug, Clone, Copy)]
pub(super) struct Mapping {
    /// The rectangle `[u0, v0, u1, v1]` in texture pixels.
    rect: [f32; 4],
    u_axis: usize,
    u_reversed: bool,
    v_axis: usize,
    v_reversed: bool,
}

pub(super) const fn map(
    rect: [f32; 4],
    u_axis: usize,
    u_reversed: bool,
    v_axis: usize,
    v_reversed: bool,
) -> Mapping {
    Mapping {
        rect,
        u_axis,
        u_reversed,
        v_axis,
        v_reversed,
    }
}

pub(super) fn face(min: [f32; 3], max: [f32; 3], direction: u8, mapping: Mapping) -> ShapeQuad {
    let unit = FACE_CORNERS[usize::from(direction)];
    let corners = unit.map(|c| {
        [
            min[0] + c[0] * (max[0] - min[0]),
            min[1] + c[1] * (max[1] - min[1]),
            min[2] + c[2] * (max[2] - min[2]),
        ]
    });
    let along = |point: [f32; 3], axis: usize, reversed: bool| {
        let span = max[axis] - min[axis];
        let t = if span == 0.0 {
            0.0
        } else {
            (point[axis] - min[axis]) / span
        };
        if reversed { 1.0 - t } else { t }
    };
    let [u0, v0, u1, v1] = mapping.rect;
    let uvs = corners.map(|p| {
        [
            u0 + along(p, mapping.u_axis, mapping.u_reversed) * (u1 - u0),
            v0 + along(p, mapping.v_axis, mapping.v_reversed) * (v1 - v0),
        ]
    });
    ShapeQuad {
        corners,
        uvs,
        direction,
    }
}

const X: usize = 0;
const Y: usize = 1;
const Z: usize = 2;

/// The six faces of a box laid out like a Minecraft model box: `u`, `v` is
/// the texture offset and the box measures `w` (x) by `h` (y) by `d` (z).
/// The front is the south side. The four sides follow each other on the strip without a break. Read
/// off real frames with a marked resource pack (`1.21.11-shots-block-pack`, run 52210774408) for
/// signs, hanging signs, banners, heads and shulker boxes.
pub(super) fn model_box(min: [f32; 3], u: f32, v: f32, w: f32, h: f32, d: f32) -> Vec<ShapeQuad> {
    let max = [min[0] + w, min[1] + h, min[2] + d];
    vec![
        // Top and bottom: the strip's lower edge is the front, which it meets on the net.
        face(
            min,
            max,
            UP,
            map([u + d, v, u + d + w, v + d], X, false, Z, false),
        ),
        face(
            min,
            max,
            DOWN,
            map([u + d + w, v, u + d + 2.0 * w, v + d], X, false, Z, false),
        ),
        face(
            min,
            max,
            SOUTH,
            map([u + d, v + d, u + d + w, v + d + h], X, false, Y, true),
        ),
        face(
            min,
            max,
            NORTH,
            map(
                [u + 2.0 * d + w, v + d, u + 2.0 * d + 2.0 * w, v + d + h],
                X,
                true,
                Y,
                true,
            ),
        ),
        face(
            min,
            max,
            WEST,
            map([u, v + d, u + d, v + d + h], Z, false, Y, true),
        ),
        face(
            min,
            max,
            EAST,
            map(
                [u + d + w, v + d, u + 2.0 * d + w, v + d + h],
                Z,
                true,
                Y,
                true,
            ),
        ),
    ]
}

/// [`model_box`] turned over its x axis: its front looks north and its pictures stand on their heads.
/// Chests, bells and conduits lie like that (the latch's mark is right under the lid on real frames,
/// `1.21.11-shots-double-chest`; `1.21.11-shots-block-pack`, run 52210774408).
pub(super) fn turned_box(min: [f32; 3], u: f32, v: f32, w: f32, h: f32, d: f32) -> Vec<ShapeQuad> {
    let mut quads = model_box(min, u, v, w, h, d);
    for quad in &mut quads {
        quad.corners = quad
            .corners
            .map(|[x, y, z]| [x, 2.0 * min[1] + h - y, 2.0 * min[2] + d - z]);
        quad.direction = match quad.direction {
            UP => DOWN,
            DOWN => UP,
            SOUTH => NORTH,
            NORTH => SOUTH,
            side => side,
        };
    }
    quads
}

/// The mirror image of `quads` in x, where `twice` is two times the place of the mirror.
fn mirror(quads: &mut [ShapeQuad], twice: f32) {
    for quad in quads {
        quad.corners = quad.corners.map(|[x, y, z]| [twice - x, y, z]);
        quad.corners.reverse();
        quad.uvs.reverse();
        quad.direction = match quad.direction {
            EAST => WEST,
            WEST => EAST,
            other => other,
        };
    }
}

/// The chest: a body 10 high, a lid 5 high resting on it and a latch on the
/// front. A double chest half is 15 wide with no side face where it joins
/// its other half (the right half's east side, the left half's west side).
fn chest(part: ChestPart) -> (Vec<ShapeQuad>, Vec<[[f32; 3]; 2]>) {
    let (mut quads, lid, boxes) = chest_parts(part);
    quads.extend(lid);
    (quads, boxes)
}

/// The chest's body, its lid with the latch (the part that swings open) and
/// the outline box.
fn chest_parts(part: ChestPart) -> (Vec<ShapeQuad>, Vec<ShapeQuad>, Vec<[[f32; 3]; 2]>) {
    let (x, w, lock_x, lock_w) = match part {
        ChestPart::Single => (1.0, 14.0, 7.0, 2.0),
        ChestPart::Left => (0.0, 15.0, 0.0, 1.0),
        ChestPart::Right => (1.0, 15.0, 15.0, 1.0),
    };
    let mut body = turned_box([x, 0.0, 1.0], 0.0, 19.0, w, 10.0, 14.0);
    let mut lid = turned_box([x, 9.0, 1.0], 0.0, 0.0, w, 5.0, 14.0);
    let joined = match part {
        ChestPart::Single => None,
        ChestPart::Left => Some(WEST),
        ChestPart::Right => Some(EAST),
    };
    for boxed in [&mut body, &mut lid] {
        boxed.retain(|quad| Some(quad.direction) != joined);
    }
    lid.extend(turned_box([lock_x, 7.0, 15.0], 0.0, 0.0, lock_w, 4.0, 1.0));
    (body, lid, vec![[[x, 0.0, 1.0], [x + w, 14.0, 15.0]]])
}

/// The lid and latch of a chest block, kept apart from its body so the game
/// can swing them open: `quads` face south, the lid's hinge is its back edge.
#[derive(Debug, Clone, PartialEq)]
pub struct ChestLid {
    /// The jar texture (a tile name without `.png`) the lid is drawn with.
    pub texture: &'static str,
    pub quads: Vec<ShapeQuad>,
    turns: u8,
}

/// Whether a block name is one of the chests (not a shulker box).
pub fn is_chest(short_name: &str) -> bool {
    chest_texture(short_name, ChestPart::Single).is_some()
}

/// The textures of every chest: single, left half, right half.
const CHESTS: [(&str, [&str; 3]); 7] = [
    (
        "chest",
        [
            "entity/chest/normal",
            "entity/chest/normal_left",
            "entity/chest/normal_right",
        ],
    ),
    (
        "trapped_chest",
        [
            "entity/chest/trapped",
            "entity/chest/trapped_left",
            "entity/chest/trapped_right",
        ],
    ),
    (
        "copper_chest",
        [
            "entity/chest/copper",
            "entity/chest/copper_left",
            "entity/chest/copper_right",
        ],
    ),
    (
        "exposed_copper_chest",
        [
            "entity/chest/copper_exposed",
            "entity/chest/copper_exposed_left",
            "entity/chest/copper_exposed_right",
        ],
    ),
    (
        "weathered_copper_chest",
        [
            "entity/chest/copper_weathered",
            "entity/chest/copper_weathered_left",
            "entity/chest/copper_weathered_right",
        ],
    ),
    (
        "oxidized_copper_chest",
        [
            "entity/chest/copper_oxidized",
            "entity/chest/copper_oxidized_left",
            "entity/chest/copper_oxidized_right",
        ],
    ),
    (
        "ender_chest",
        [
            "entity/chest/ender",
            "entity/chest/ender",
            "entity/chest/ender",
        ],
    ),
];

fn chest_texture(short_name: &str, part: ChestPart) -> Option<&'static str> {
    let bare = short_name.strip_prefix("waxed_").unwrap_or(short_name);
    let (_, textures) = CHESTS.iter().find(|(name, _)| *name == bare)?;
    Some(match part {
        ChestPart::Single => textures[0],
        ChestPart::Left => textures[1],
        ChestPart::Right => textures[2],
    })
}

fn chest_part_of(short_name: &str, properties: &[(Box<str>, Box<str>)]) -> ChestPart {
    let property = properties
        .iter()
        .find(|(name, _)| name.as_ref() == "type")
        .map(|(_, value)| value.as_ref());
    match property {
        Some("left") if short_name != "ender_chest" => ChestPart::Left,
        Some("right") if short_name != "ender_chest" => ChestPart::Right,
        _ => ChestPart::Single,
    }
}

/// The chest block without its lid and latch (a sign without its board), `None` for any other
/// block.
pub fn lidless_shape_of(short_name: &str, properties: &[(Box<str>, Box<str>)]) -> Option<Shape> {
    if is_shulker(short_name) {
        let mut shape = shape_of(short_name, properties)?;
        shape.quads.truncate(shulker_base().len());
        return Some(shape);
    }
    if sign_of(short_name).is_some() {
        // A sign past the draw range of block entities (64 blocks) is not drawn at all: the
        // board has no faces, the outline stays.
        let mut shape = shape_of(short_name, properties)?;
        shape.quads.clear();
        return Some(shape);
    }
    if !is_chest(short_name) {
        return None;
    }
    let mut shape = shape_of(short_name, properties)?;
    let part = chest_part_of(short_name, properties);
    let (_, lid, _) = chest_parts(part);
    let keep = shape.quads.len().checked_sub(lid.len())?;
    shape.quads.truncate(keep);
    Some(shape)
}

/// The lid of a chest block, `None` for any other block.
pub fn chest_lid_of(short_name: &str, properties: &[(Box<str>, Box<str>)]) -> Option<ChestLid> {
    if !is_chest(short_name) {
        return None;
    }
    let part = chest_part_of(short_name, properties);
    let texture = chest_texture(short_name, part)?;
    let facing = properties
        .iter()
        .find(|(name, _)| name.as_ref() == "facing")
        .map_or("south", |(_, value)| value.as_ref());
    let (_, quads, _) = chest_parts(part);
    Some(ChestLid {
        texture,
        quads,
        turns: turns_of(facing),
    })
}

/// Where the lid's hinge lies, in sixteenths: the back edge at the top of the body.
const LID_HINGE: [f32; 2] = [9.0, 1.0];

/// Writes the lid's quads swung open by `angle` radians (0 shut, a quarter
/// turn standing upright) and turned to the chest's facing into `out`.
pub fn lid_quads_into(out: &mut Vec<ShapeQuad>, lid: &ChestLid, angle: f32) {
    let (sin, cos) = angle.sin_cos();
    out.clear();
    out.extend(lid.quads.iter().map(|quad| {
        let corners = quad.corners.map(|p| {
            let (dy, dz) = (p[1] - LID_HINGE[0], p[2] - LID_HINGE[1]);
            let swung = [
                p[0],
                LID_HINGE[0] + dy * cos + dz * sin,
                LID_HINGE[1] + dz * cos - dy * sin,
            ];
            turn_point(swung, lid.turns)
        });
        ShapeQuad {
            corners,
            uvs: quad.uvs,
            direction: turn_direction(quad.direction, lid.turns),
        }
    }));
}

const SHULKER_BASE: f32 = 8.0;
const SHULKER_LID: f32 = 12.0;

/// A closed shulker box: a 16 wide base 8 high and a lid 12 high that
/// reaches from 4 up to 16 (the box is a full block), turned so the lid is on
/// the `facing` side (its texture is laid out right way up, unlike the
/// chest's). The base boxes lie at v 28, the lid at v 0. Where the
/// two overlap their sides are cut in notches that interlock, so both are
/// drawn whole.
fn shulker(facing: &str) -> (Vec<ShapeQuad>, Vec<[[f32; 3]; 2]>) {
    let mut quads = shulker_base();
    quads.extend(shulker_lid_up());
    let turn = ShulkerTurn(facing);
    for quad in &mut quads {
        quad.corners = quad.corners.map(|p| turn.point(p));
        quad.direction = turn.direction(quad.direction);
    }
    (quads, vec![[[0.0; 3], [16.0; 3]]])
}

fn shulker_base() -> Vec<ShapeQuad> {
    model_box([0.0, 0.0, 0.0], 0.0, 28.0, 16.0, SHULKER_BASE, 16.0)
}

/// The lid with the box facing up; the lid sits on the base from 4 to 16.
fn shulker_lid_up() -> Vec<ShapeQuad> {
    model_box(
        [0.0, 16.0 - SHULKER_LID, 0.0],
        0.0,
        0.0,
        16.0,
        SHULKER_LID,
        16.0,
    )
}

/// Turns a shulker box built facing up to its `facing`.
struct ShulkerTurn<'a>(&'a str);

impl ShulkerTurn<'_> {
    fn point(&self, p: [f32; 3]) -> [f32; 3] {
        let (x, y, z) = (p[0] - 8.0, p[1] - 8.0, p[2] - 8.0);
        let (x, y, z) = match self.0 {
            "down" => (x, -y, -z),
            "north" => (-x, -z, -y),
            "south" => (x, -z, y),
            "east" => (y, -z, -x),
            "west" => (-y, -z, x),
            _ => (x, y, z),
        };
        [x + 8.0, y + 8.0, z + 8.0]
    }

    fn direction(&self, d: u8) -> u8 {
        let mut toward = [8.0; 3];
        let (axis, step) = match d {
            UP => (1, 1.0),
            DOWN => (1, -1.0),
            SOUTH => (2, 1.0),
            NORTH => (2, -1.0),
            EAST => (0, 1.0),
            _ => (0, -1.0),
        };
        toward[axis] += step;
        match self.point(toward).map(|v| v as i32 - 8) {
            [_, 1, _] => UP,
            [_, -1, _] => DOWN,
            [_, _, 1] => SOUTH,
            [_, _, -1] => NORTH,
            [1, ..] => EAST,
            _ => WEST,
        }
    }
}

/// How far a fully open shulker lid has risen, in sixteenths of a block, and how far it has
/// turned about the box's axis, in degrees (see the checklist row: measured on real frames).
pub const SHULKER_RISE: f32 = 8.0;
pub const SHULKER_SPIN: f32 = 270.0;

/// The lid of a shulker box block, kept apart so the game can raise and spin it.
#[derive(Debug, Clone, PartialEq)]
pub struct ShulkerLid {
    /// The jar texture (a tile name without `.png`).
    pub texture: String,
    quads: Vec<ShapeQuad>,
    facing: Box<str>,
}

pub fn is_shulker(short_name: &str) -> bool {
    short_name.ends_with("shulker_box")
}

/// The lid of a shulker box block, `None` for any other block.
pub fn shulker_lid_of(short_name: &str, properties: &[(Box<str>, Box<str>)]) -> Option<ShulkerLid> {
    if !is_shulker(short_name) {
        return None;
    }
    let facing = properties
        .iter()
        .find(|(name, _)| name.as_ref() == "facing")
        .map_or("up", |(_, value)| value.as_ref());
    Some(ShulkerLid {
        texture: texture_of(short_name)?,
        quads: shulker_lid_up(),
        facing: facing.into(),
    })
}

/// Writes the lid's quads raised and turned by `progress` (0 shut, 1 open) into `out`.
pub fn shulker_lid_quads_into(out: &mut Vec<ShapeQuad>, lid: &ShulkerLid, progress: f32) {
    let angle = (SHULKER_SPIN * progress).to_radians();
    let (sin, cos) = angle.sin_cos();
    let rise = SHULKER_RISE * progress;
    let turn = ShulkerTurn(&lid.facing);
    out.clear();
    out.extend(lid.quads.iter().map(|quad| {
        let corners = quad.corners.map(|p| {
            let (x, z) = (p[0] - 8.0, p[2] - 8.0);
            let spun = [
                8.0 + x * cos - z * sin,
                p[1] + rise,
                8.0 + x * sin + z * cos,
            ];
            turn.point(spun)
        });
        ShapeQuad {
            corners,
            uvs: quad.uvs,
            direction: turn.direction(quad.direction),
        }
    }));
}

/// The woods that have a sign.
pub const SIGN_WOODS: [&str; 12] = [
    "oak", "spruce", "birch", "jungle", "acacia", "dark_oak", "mangrove", "cherry", "bamboo",
    "crimson", "warped", "pale_oak",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignKind {
    Standing,
    Wall,
    Hanging,
    WallHanging,
}

/// The wood and kind of a sign block, `None` for any other block.
pub fn sign_of(short_name: &str) -> Option<(&'static str, SignKind)> {
    const SUFFIXES: [(&str, SignKind); 4] = [
        ("_wall_hanging_sign", SignKind::WallHanging),
        ("_hanging_sign", SignKind::Hanging),
        ("_wall_sign", SignKind::Wall),
        ("_sign", SignKind::Standing),
    ];
    SUFFIXES.iter().find_map(|(suffix, kind)| {
        let wood = short_name.strip_suffix(suffix)?;
        let wood = SIGN_WOODS.iter().find(|w| **w == wood)?;
        Some((*wood, *kind))
    })
}

/// A sign's textures are 64 by 32; the atlas tile is padded to 64 by 64.
pub const SIGN_TEXTURE: [f32; 2] = [64.0, 64.0];
/// The board and post are modelled 24 wide and scaled by this to make a board
/// one block wide.
const SIGN_SCALE: f32 = 2.0 / 3.0;
/// Where a wall sign's board starts above the block floor, in pixels.
const WALL_SIGN_BOARD_Y: f32 = 4.0 + 1.0 / 3.0;

/// The block's `rotation`: sixteenths of a turn from south, clockwise seen from above.
fn rotation_steps(properties: &[(Box<str>, Box<str>)]) -> u8 {
    properties
        .iter()
        .find(|(name, _)| name.as_ref() == "rotation")
        .and_then(|(_, value)| value.parse::<u8>().ok())
        .unwrap_or(0)
        & 15
}

/// [`rotation_steps`] in degrees.
pub fn rotation_degrees(properties: &[(Box<str>, Box<str>)]) -> f32 {
    -f32::from(rotation_steps(properties)) * 22.5
}

const WALLS: [&str; 4] = ["south", "west", "north", "east"];
/// The ways a head or a banner can stand: at one of four walls, or on the floor in one of sixteen
/// turns.
const STANDS: usize = WALLS.len() + 16;

fn stand_of(wall: bool, properties: &[(Box<str>, Box<str>)]) -> usize {
    if wall {
        usize::from(facing_turns(properties))
    } else {
        WALLS.len() + usize::from(rotation_steps(properties))
    }
}

type Property = (Box<str>, Box<str>);

/// Whether a stand is at a wall, and the block property that gives it.
fn stand_property(stand: usize) -> (bool, [Property; 1]) {
    match WALLS.get(stand) {
        Some(facing) => (true, [("facing".into(), (*facing).into())]),
        None => {
            let steps = (stand - WALLS.len()).to_string();
            (false, [("rotation".into(), steps.into())])
        }
    }
}

fn sign_shape(wood: &str, kind: SignKind, properties: &[(Box<str>, Box<str>)]) -> Shape {
    let facing = properties
        .iter()
        .find(|(name, _)| name.as_ref() == "facing")
        .map_or("south", |(_, value)| value.as_ref());
    let turns = turns_of(facing);
    let hanging = matches!(kind, SignKind::Hanging | SignKind::WallHanging);
    let texture = if hanging {
        format!("entity/signs/hanging/{wood}")
    } else {
        format!("entity/signs/{wood}")
    };
    let (mut quads, boxes): (Vec<ShapeQuad>, Vec<[[f32; 3]; 2]>) = match kind {
        SignKind::Standing => {
            let mut quads = model_box([-12.0, 14.0, -1.0], 0.0, 0.0, 24.0, 12.0, 2.0);
            quads.extend(model_box([-1.0, 0.0, -1.0], 0.0, 14.0, 2.0, 14.0, 2.0));
            let quads = place(quads, SIGN_SCALE, [8.0, 0.0, 8.0]);
            let quads = quads
                .into_iter()
                .map(|q| rotate(q, rotation_degrees(properties)))
                .collect();
            (quads, vec![[[4.0, 0.0, 4.0], [12.0, 16.0, 12.0]]])
        }
        SignKind::Wall => {
            let quads = model_box([-12.0, 0.0, -1.0], 0.0, 0.0, 24.0, 12.0, 2.0);
            let quads = place(quads, SIGN_SCALE, [8.0, WALL_SIGN_BOARD_Y, 1.0]);
            (quads, vec![[[0.0, 4.5, 0.0], [16.0, 12.5, 2.0]]])
        }
        SignKind::Hanging => {
            let mut quads = model_box([-7.0, 0.0, -1.0], 0.0, 12.0, 14.0, 10.0, 2.0);
            let attached = properties
                .iter()
                .any(|(k, v)| k.as_ref() == "attached" && v.as_ref() == "true");
            quads.extend(chains(10.0, 16.0, attached));
            let quads = place(quads, 1.0, [8.0, 0.0, 8.0]);
            let quads = quads
                .into_iter()
                .map(|q| rotate(q, rotation_degrees(properties)))
                .collect();
            (quads, vec![[[1.0, 0.0, 7.0], [15.0, 10.0, 9.0]]])
        }
        SignKind::WallHanging => {
            let mut quads = model_box([-7.0, 0.0, -1.0], 0.0, 12.0, 14.0, 10.0, 2.0);
            quads.extend(model_box([-8.0, 14.0, -2.0], 0.0, 0.0, 16.0, 2.0, 4.0));
            quads.extend(chains(10.0, 14.0, false));
            let quads = place(quads, 1.0, [8.0, 0.0, 8.0]);
            (
                quads,
                vec![
                    [[0.0, 14.0, 6.0], [16.0, 16.0, 10.0]],
                    [[1.0, 0.0, 7.0], [15.0, 10.0, 9.0]],
                ],
            )
        }
    };
    let boxes = if matches!(kind, SignKind::Wall | SignKind::WallHanging) {
        for quad in &mut quads {
            *quad = turn(*quad, turns);
        }
        boxes.into_iter().map(|b| turn_box(b, turns)).collect()
    } else {
        boxes
    };
    Shape {
        texture,
        size: SIGN_TEXTURE,
        quads,
        boxes,
    }
}

/// One flat, double-sided plane of the hanging sign texture, `w` by `h` pixels at `u`, `v`,
/// spanning from `bottom` to `top` (centre points, block pixels before `place`) and turned
/// `yaw` degrees about the vertical.
fn chain_plane(
    bottom: [f32; 3],
    top: [f32; 3],
    yaw: f32,
    (u, v, w, h): (f32, f32, f32, f32),
) -> [ShapeQuad; 2] {
    let (sin, cos) = yaw.to_radians().sin_cos();
    let half = [cos * w / 2.0, sin * w / 2.0];
    let at = |c: [f32; 3], side: f32| [c[0] + half[0] * side, c[1], c[2] + half[1] * side];
    let (tl, bl, br, tr) = (
        at(top, -1.0),
        at(bottom, -1.0),
        at(bottom, 1.0),
        at(top, 1.0),
    );
    let uvs = [[u, v], [u, v + h], [u + w, v + h], [u + w, v]];
    let front = if sin.abs() > 0.7 { EAST } else { SOUTH };
    [
        ShapeQuad {
            corners: [tl, bl, br, tr],
            uvs,
            direction: front,
        },
        ShapeQuad {
            corners: [tr, br, bl, tl],
            uvs: [uvs[3], uvs[2], uvs[1], uvs[0]],
            direction: front ^ 1,
        },
    ]
}

/// The chains of a hanging sign between `y0` and `y1` (block pixels, around x 0 and z 0): two
/// straight chains of two crossed planes each, or, when the sign is `attached`, the arch of two
/// diagonal pieces that meet over the middle (real client, oracle scenario 36: attached signs
/// hang from the arch, the others from two straight chains). The planes' sizes and offsets are the
/// islands of the hanging sign texture (0, 6 and 6, 6: 3 wide; 14, 6 and 20, 6: 6 wide).
fn chains(y0: f32, y1: f32, attached: bool) -> Vec<ShapeQuad> {
    let mut quads = Vec::new();
    if attached {
        let c = [0.0, 0.0, 0.0];
        for (x, u) in [(-3.0, 14.0), (3.0, 20.0)] {
            let bottom = [c[0] + x, y0, c[2]];
            let top = [c[0] + x, y1, c[2]];
            quads.extend(chain_plane(bottom, top, 0.0, (u, 6.0, 6.0, y1 - y0)));
        }
    } else {
        for x in [-5.0, 5.0] {
            let bottom = [x, y0, 0.0];
            let top = [x, y1, 0.0];
            // Which plane has the closed link shows from the side (`bd_hanging`, run 52190467461).
            quads.extend(chain_plane(bottom, top, -45.0, (0.0, 6.0, 3.0, y1 - y0)));
            quads.extend(chain_plane(bottom, top, 45.0, (6.0, 6.0, 3.0, y1 - y0)));
        }
    }
    quads
}

/// Scales the quads about the origin, then moves them by `offset`.
fn place(quads: Vec<ShapeQuad>, scale: f32, offset: [f32; 3]) -> Vec<ShapeQuad> {
    quads
        .into_iter()
        .map(|mut quad| {
            quad.corners = quad.corners.map(|c| place_point(c, scale, offset));
            quad
        })
        .collect()
}

fn place_point(point: [f32; 3], scale: f32, offset: [f32; 3]) -> [f32; 3] {
    [
        point[0] * scale + offset[0],
        point[1] * scale + offset[1],
        point[2] * scale + offset[2],
    ]
}

/// Turns a point about the block's vertical axis.
fn rotate_point(point: [f32; 3], sin: f32, cos: f32) -> [f32; 3] {
    let (x, z) = (point[0] - 8.0, point[2] - 8.0);
    [x * cos + z * sin + 8.0, point[1], -x * sin + z * cos + 8.0]
}

/// Turns a quad about the block's vertical axis by `degrees`; its shading
/// direction becomes the nearest side.
fn rotate(mut quad: ShapeQuad, degrees: f32) -> ShapeQuad {
    let (sin, cos) = degrees.to_radians().sin_cos();
    quad.corners = quad.corners.map(|p| rotate_point(p, sin, cos));
    let (nx, nz) = match quad.direction {
        EAST => (1.0, 0.0),
        WEST => (-1.0, 0.0),
        NORTH => (0.0, -1.0),
        SOUTH => (0.0, 1.0),
        _ => return quad,
    };
    let (x, z) = (nx * cos + nz * sin, -nx * sin + nz * cos);
    quad.direction = if x.abs() > z.abs() {
        if x > 0.0 { EAST } else { WEST }
    } else if z > 0.0 {
        SOUTH
    } else {
        NORTH
    };
    quad
}

/// A mob head or skull block: the tile of its texture and what it looks like.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Skull {
    pub tile: &'static str,
    pub wall: bool,
    /// The piglin's head is 10 wide.
    pub wide: bool,
}

/// The skull a block is, `None` for any other block. A player head shows the default skin; the
/// dragon head is drawn by the entity pass (`dragon_head_quads`).
pub fn skull_of(short_name: &str) -> Option<Skull> {
    let (stem, wall) = match short_name.strip_suffix("_wall_skull") {
        Some(stem) => (stem, true),
        None => match short_name.strip_suffix("_wall_head") {
            Some(stem) => (stem, true),
            None => (
                short_name
                    .strip_suffix("_skull")
                    .or_else(|| short_name.strip_suffix("_head"))?,
                false,
            ),
        },
    };
    let (tile, wide) = match stem {
        "skeleton" => ("entity/skeleton/skeleton", false),
        "wither_skeleton" => ("entity/skeleton/wither_skeleton", false),
        "zombie" => ("entity/zombie/zombie", false),
        "creeper" => ("entity/creeper/creeper", false),
        "piglin" => ("entity/piglin/piglin", true),
        "player" => ("entity/player/wide/steve", false),
        "dragon" => (DRAGON_TILE, false),
        _ => return None,
    };
    Some(Skull { tile, wall, wide })
}

fn skull_shape(skull: Skull, properties: &[(Box<str>, Box<str>)]) -> Shape {
    let (mut quads, boxes) = skull_quads(skull, properties, false);
    if skull.tile == PLAYER_TILE || skull.tile == DRAGON_TILE {
        // A player head's skin comes with the block entity, so the entity pass draws it
        // (`player_head_quads`); only its outline stays here.
        quads.clear();
    }
    Shape {
        texture: skull.tile.to_string(),
        size: [TEXTURE_SIZE; 2],
        quads,
        boxes,
    }
}

/// The tile of the dragon head, a 256 by 256 texture the entity pass draws (the jaw moves).
pub const DRAGON_TILE: &str = "entity/enderdragon/dragon";
/// The side of the dragon texture.
pub const DRAGON_TEXTURE: f32 = 256.0;
/// How big the head is drawn against the model (the skull renderer's scale).
const DRAGON_SCALE: f32 = 0.75;
/// The height of the model's origin above the floor of the head frame, in block pixels.
const DRAGON_LIFT: f32 = 7.3;
/// As a block the head stands on the floor: of all heights the outlines of the real frames fit 6.0
/// best (run 52208216984, `vfd-k6`; four turns in run 52301616949, `07_dragon_heads`). On a wall it
/// is 4 pixels higher and 4 nearer to the wall, like every skull (the same run, `w0` to `w5`).
const DRAGON_BLOCK_LIFT: f32 = 6.0;

/// The tile of the default player head, Steve.
pub const PLAYER_TILE: &str = "entity/player/wide/steve";

/// The faces of a player head block with the skin's hat layer (the head box grown by a quarter
/// pixel on every side, texture 32, 0) in block pixels with texture coordinates in pixels of the
/// 64 by 64 skin.
pub fn player_head_quads(skull: Skull, properties: &[(Box<str>, Box<str>)]) -> Vec<ShapeQuad> {
    static HEADS: LazyLock<[Vec<ShapeQuad>; STANDS]> = LazyLock::new(|| {
        std::array::from_fn(|stand| {
            let (wall, property) = stand_property(stand);
            let skull = Skull {
                tile: PLAYER_TILE,
                wall,
                wide: false,
            };
            skull_quads(skull, &property, true).0
        })
    });
    if skull.wide {
        return skull_quads(skull, properties, true).0;
    }
    HEADS[stand_of(skull.wall, properties)].clone()
}

/// One box of the dragon head in model pixels (y down, front at minus z): corner, texture offset
/// and size. Islands of `entity/enderdragon/dragon.png`.
struct DragonBox {
    min: [f32; 3],
    uv: [f32; 2],
    size: [f32; 3],
    jaw: bool,
    /// The right one of a pair shows the left one's pictures in a mirror (real frames with a marked
    /// pack, run 52210774408).
    mirrored: bool,
}

const DRAGON_BOXES: [DragonBox; 7] = [
    // upper lip, head, two scales, two nostrils
    DragonBox {
        min: [-6.0, -1.0, -24.0],
        uv: [176.0, 44.0],
        size: [12.0, 5.0, 16.0],
        jaw: false,
        mirrored: false,
    },
    DragonBox {
        min: [-8.0, -8.0, -10.0],
        uv: [112.0, 30.0],
        size: [16.0, 16.0, 16.0],
        jaw: false,
        mirrored: false,
    },
    DragonBox {
        min: [-5.0, -12.0, -4.0],
        uv: [0.0, 0.0],
        size: [2.0, 4.0, 6.0],
        jaw: false,
        mirrored: false,
    },
    DragonBox {
        min: [3.0, -12.0, -4.0],
        uv: [0.0, 0.0],
        size: [2.0, 4.0, 6.0],
        jaw: false,
        mirrored: true,
    },
    DragonBox {
        min: [-5.0, -3.0, -22.0],
        uv: [112.0, 0.0],
        size: [2.0, 2.0, 4.0],
        jaw: false,
        mirrored: false,
    },
    DragonBox {
        min: [3.0, -3.0, -22.0],
        uv: [112.0, 0.0],
        size: [2.0, 2.0, 4.0],
        jaw: false,
        mirrored: true,
    },
    // jaw, hinged at (0, 4, -8)
    DragonBox {
        min: [-6.0, 4.0, -24.0],
        uv: [176.0, 65.0],
        size: [12.0, 4.0, 16.0],
        jaw: true,
        mirrored: false,
    },
];
const DRAGON_JAW_PIVOT: [f32; 3] = [0.0, 4.0, -8.0];

/// The faces of the dragon head in the head frame, not turned (see [`worn_skull_quads`]), with
/// texture coordinates in pixels of the 256 by 256 texture; `jaw` is how far the jaw is open in
/// radians.
pub fn worn_dragon_quads(jaw: f32) -> Vec<ShapeQuad> {
    let (sin, cos) = jaw.sin_cos();
    let mut quads = Vec::with_capacity(DRAGON_BOXES.len() * 6);
    for part in &DRAGON_BOXES {
        // Model space (y down, front at minus z) to the head frame (y up, front at plus z).
        let min = [
            -(part.min[0] + part.size[0]),
            -(part.min[1] + part.size[1]),
            -(part.min[2] + part.size[2]),
        ];
        let mut boxed = model_box(
            min,
            part.uv[0],
            part.uv[1],
            part.size[0],
            part.size[1],
            part.size[2],
        );
        if part.mirrored {
            mirror(&mut boxed, 2.0 * min[0] + part.size[0]);
        }
        if part.jaw && jaw != 0.0 {
            let pivot = [
                -DRAGON_JAW_PIVOT[0],
                -DRAGON_JAW_PIVOT[1],
                -DRAGON_JAW_PIVOT[2],
            ];
            for quad in &mut boxed {
                quad.corners = quad.corners.map(|p| {
                    let (dy, dz) = (p[1] - pivot[1], p[2] - pivot[2]);
                    [
                        p[0],
                        pivot[1] + dy * cos - dz * sin,
                        pivot[2] + dy * sin + dz * cos,
                    ]
                });
            }
        }
        quads.extend(boxed);
    }
    place(quads, DRAGON_SCALE, [8.0, DRAGON_LIFT, 8.0])
}

/// The faces of a dragon head block in block pixels, turned like the block.
pub fn dragon_head_quads(
    skull: Skull,
    properties: &[(Box<str>, Box<str>)],
    jaw: f32,
) -> Vec<ShapeQuad> {
    let quads = worn_dragon_quads(jaw);
    let down = DRAGON_BLOCK_LIFT - DRAGON_LIFT;
    if skull.wall {
        let turns = facing_turns(properties);
        place(quads, 1.0, [0.0, 4.0 + down, -4.0])
            .into_iter()
            .map(|q| turn(q, turns))
            .collect()
    } else {
        let angle = rotation_degrees(properties) + 180.0;
        place(quads, 1.0, [0.0, down, 0.0])
            .into_iter()
            .map(|q| rotate(q, angle))
            .collect()
    }
}

/// The faces of a skull's model in the head frame (y up, front at plus z, a block's 16 pixels),
/// not turned: the box, the piglin's parts and the hat layer. A head worn in the head slot of a
/// mob or armor stand is drawn from these (`player_head_quads` and the block pass turn them).
pub fn worn_skull_quads(skull: Skull, hat: bool) -> Vec<ShapeQuad> {
    let (width, x) = if skull.wide { (10.0, 3.0) } else { (8.0, 4.0) };
    let mut quads = model_box([x, 0.0, 4.0], 0.0, 0.0, width, 8.0, 8.0);
    if skull.wide {
        quads.extend(piglin_parts());
    }
    if hat {
        let mut layer = model_box([4.0, 0.0, 4.0], 32.0, 0.0, 8.0, 8.0, 8.0);
        for quad in &mut layer {
            quad.corners = quad.corners.map(|c| {
                [
                    8.0 + (c[0] - 8.0) * HAT_GROW,
                    4.0 + (c[1] - 4.0) * HAT_GROW,
                    8.0 + (c[2] - 8.0) * HAT_GROW,
                ]
            });
        }
        quads.extend(layer);
    }
    quads
}

fn skull_quads(
    skull: Skull,
    properties: &[(Box<str>, Box<str>)],
    hat: bool,
) -> (Vec<ShapeQuad>, Vec<[[f32; 3]; 2]>) {
    let quads = worn_skull_quads(skull, hat);
    if skull.wall {
        let turns = facing_turns(properties);
        let quads = place(quads, 1.0, [0.0, 4.0, -4.0])
            .into_iter()
            .map(|q| turn(q, turns))
            .collect();
        let hitbox = turn_box([[4.0, 4.0, 0.0], [12.0, 12.0, 8.0]], turns);
        (quads, vec![hitbox])
    } else {
        // A standing skull's face points the opposite way to a sign's at the same rotation
        // (real client, oracle scenario 16: rotation 8 shows the back of the head from the south).
        let angle = rotation_degrees(properties) + 180.0;
        let quads = quads.into_iter().map(|q| rotate(q, angle)).collect();
        (quads, vec![[[4.0, 0.0, 4.0], [12.0, 8.0, 12.0]]])
    }
}

/// The hat layer is the head box with a quarter pixel added on each side of a half-size of 4.
const HAT_GROW: f32 = 4.25 / 4.0;

/// The piglin head's snout (a 4 by 4 by 1 box on the lower half of the face, texture 31, 1), its
/// two tusks and its two ears (1 by 5 by 4 boxes at texture 39, 6 and 51, 6, hanging from the
/// side of the head and tilted out). The box sizes and texture offsets are the
/// islands of `entity/piglin/piglin.png` in the jar; the positions are measured on
/// real frames (oracle scenario 35). An ear's hinge and tilt are fitted to 49 rows of a head four
/// times as large (`1.21.11-shots-displays5/07_ears`, oracle run 52351350761), half a pixel off at
/// most. 95 of 100 fits to a part of the rows lie between 4.490 and 4.506, 5.990 and 6.010, 0.698
/// and 0.703.
fn piglin_parts() -> Vec<ShapeQuad> {
    const EAR_HINGE: f32 = 4.499;
    const EAR_TILT: f32 = 0.7009;
    let mut quads = model_box([6.0, 0.0, 12.0], 31.0, 1.0, 4.0, 4.0, 1.0);
    quads.extend(model_box([5.0, 0.0, 12.0], 2.0, 0.0, 1.0, 2.0, 1.0));
    quads.extend(model_box([10.0, 0.0, 12.0], 2.0, 4.0, 1.0, 2.0, 1.0));
    for (side, u) in [(-1.0_f32, 39.0), (1.0, 51.0)] {
        let x = 7.5 + (EAR_HINGE + 0.5) * side;
        let ear = model_box([x, 1.0, 6.0], u, 6.0, 1.0, 5.0, 4.0);
        let pivot = [8.0 + EAR_HINGE * side, 6.0, 8.0];
        let tilt = EAR_TILT.to_degrees() * side;
        quads.extend(ear.into_iter().map(|q| tilt_z(q, pivot, tilt)));
    }
    quads
}

/// Turns a quad about a line through `pivot` along z by `degrees` (counter-clockwise seen from
/// the south); its shading direction becomes the nearest side.
fn tilt_z(mut quad: ShapeQuad, pivot: [f32; 3], degrees: f32) -> ShapeQuad {
    let (sin, cos) = degrees.to_radians().sin_cos();
    quad.corners = quad.corners.map(|p| {
        let (x, y) = (p[0] - pivot[0], p[1] - pivot[1]);
        [
            x * cos - y * sin + pivot[0],
            x * sin + y * cos + pivot[1],
            p[2],
        ]
    });
    let (nx, ny) = match quad.direction {
        EAST => (1.0, 0.0),
        WEST => (-1.0, 0.0),
        UP => (0.0, 1.0),
        DOWN => (0.0, -1.0),
        _ => return quad,
    };
    let (x, y) = (nx * cos - ny * sin, nx * sin + ny * cos);
    quad.direction = if x.abs() > y.abs() {
        if x > 0.0 { EAST } else { WEST }
    } else if y > 0.0 {
        UP
    } else {
        DOWN
    };
    quad
}

/// Where a wall banner's root sits: the top of its bar is 13.67 sixteenths up in the block and its
/// middle plane one from the wall. Read off a frame from 1.3 blocks away, where a sixteenth is 17
/// pixels (`1.21.11-shots-wall-banner`, run 52204905982: the top at 13.66 to 13.68).
const WALL_BANNER_Y: f32 = 41.0 / 3.0 - 44.0 * SIGN_SCALE;
const WALL_BANNER_Z: f32 = 1.0;

/// The faces of a standing (`wall` false) or wall banner, in block pixels with texture
/// coordinates in pixels of the 64 by 64 banner texture: the pole and the bar are the wooden
/// parts, the flag is the cloth the colour and patterns go on (its faces use the rectangle
/// from 0,0 to 42,41 of the texture). Banners are drawn by the entity pass, not baked into
/// terrain, because their texture is made per banner.
pub fn banner_quads(wall: bool, properties: &[(Box<str>, Box<str>)]) -> Vec<ShapeQuad> {
    banner_quads_waving(wall, properties, 0.0)
}

/// How far a banner flag swings, as a fraction of a half turn, for a banner at block `at` at
/// game time `ticks` (whole ticks plus the part of the current one): it rests at -0.0125 and
/// swings 0.01 either side, once every 100 ticks, each banner a different part of the way
/// through by `7x + 9y + 13z`. Fitted to real frames of four banners over 120 ticks: the
/// flag's lean followed it to 0.1 to 0.2 px against a 3 to 6 px swing.
pub fn banner_wave(at: [i32; 3], ticks: f64) -> f32 {
    let skew = i64::from(at[0]) * 7 + i64::from(at[1]) * 9 + i64::from(at[2]) * 13;
    let whole = ticks.floor();
    let phase = (((skew + whole as i64).rem_euclid(100)) as f64 + (ticks - whole)) / 100.0;
    (-0.0125 + 0.01 * (std::f64::consts::TAU * phase).cos()) as f32
}

/// [`banner_quads`] with the flag leaning by `wave` (see [`banner_wave`]) about its top edge,
/// toward the banner's front when negative.
pub fn banner_quads_waving(
    wall: bool,
    properties: &[(Box<str>, Box<str>)],
    wave: f32,
) -> Vec<ShapeQuad> {
    static RESTING: LazyLock<[Vec<ShapeQuad>; STANDS]> = LazyLock::new(|| {
        std::array::from_fn(|stand| {
            let (wall, property) = stand_property(stand);
            resting_banner(wall, &property)
        })
    });
    static FLAG: LazyLock<Vec<ShapeQuad>> = LazyLock::new(banner_flag);
    let mut quads = RESTING[stand_of(wall, properties)].clone();
    if wave == 0.0 {
        return quads;
    }
    let (sin, cos) = (wave * std::f32::consts::PI).sin_cos();
    let turns = facing_turns(properties);
    let (turn_sin, turn_cos) = rotation_degrees(properties).to_radians().sin_cos();
    let flag = quads.len() - FLAG.len();
    for (quad, model) in quads[flag..].iter_mut().zip(FLAG.iter()) {
        quad.corners = model.corners.map(|corner| {
            let placed = place_point(lean(corner, sin, cos), SIGN_SCALE, banner_offset(wall));
            if wall {
                turn_point(placed, turns)
            } else {
                rotate_point(placed, turn_sin, turn_cos)
            }
        });
    }
    quads
}

/// A banner as an item: a standing one whose flag leans as little as a block's does at time 0.
pub fn banner_item_quads() -> Vec<ShapeQuad> {
    let mut quads = model_box([-1.0, 0.0, -1.0], 44.0, 0.0, 2.0, 42.0, 2.0);
    quads.extend(model_box([-10.0, 42.0, -1.0], 0.0, 42.0, 20.0, 2.0, 2.0));
    let (sin, cos) = (banner_wave([0; 3], 0.0) * std::f32::consts::PI).sin_cos();
    let flag = model_box([-10.0, 4.0, 1.0], 0.0, 0.0, 20.0, 40.0, 1.0);
    quads.extend(flag.into_iter().map(|quad| ShapeQuad {
        corners: quad.corners.map(|corner| lean(corner, sin, cos)),
        ..quad
    }));
    place(quads, SIGN_SCALE, banner_offset(false))
}

/// A corner of a flag that leans about its top edge.
fn lean([x, y, z]: [f32; 3], sin: f32, cos: f32) -> [f32; 3] {
    let (down, ahead) = (y - 44.0, z - 1.0);
    [
        x,
        44.0 + down * cos - ahead * sin,
        1.0 + ahead * cos + down * sin,
    ]
}

fn banner_flag() -> Vec<ShapeQuad> {
    model_box([-10.0, 4.0, 1.0], 0.0, 0.0, 20.0, 40.0, 1.0)
}

const fn banner_offset(wall: bool) -> [f32; 3] {
    if wall {
        [8.0, WALL_BANNER_Y, WALL_BANNER_Z]
    } else {
        [8.0, 0.0, 8.0]
    }
}

/// The pole of a standing banner, the bar and last the flag, hanging straight down.
fn resting_banner(wall: bool, properties: &[(Box<str>, Box<str>)]) -> Vec<ShapeQuad> {
    let mut quads = Vec::new();
    if !wall {
        quads.extend(model_box([-1.0, 0.0, -1.0], 44.0, 0.0, 2.0, 42.0, 2.0));
    }
    quads.extend(model_box([-10.0, 42.0, -1.0], 0.0, 42.0, 20.0, 2.0, 2.0));
    quads.extend(banner_flag());
    let placed = place(quads, SIGN_SCALE, banner_offset(wall)).into_iter();
    if wall {
        let turns = facing_turns(properties);
        placed.map(|q| turn(q, turns)).collect()
    } else {
        let angle = rotation_degrees(properties);
        placed.map(|q| rotate(q, angle)).collect()
    }
}

/// The dye colours of banner cloth and sign text, in the order of `DYE_NAMES`.
pub const DYE_NAMES: [&str; 16] = [
    "white",
    "orange",
    "magenta",
    "light_blue",
    "yellow",
    "lime",
    "pink",
    "gray",
    "light_gray",
    "cyan",
    "purple",
    "blue",
    "brown",
    "green",
    "red",
    "black",
];

/// The cloth colour of each dye, `0xRRGGBB` (the Minecraft Wiki's dye table).
pub const DYE_CLOTH: [u32; 16] = [
    0xf9fffe, 0xf9801d, 0xc74ebd, 0x3ab3da, 0xfed83d, 0x80c71f, 0xf38baa, 0x474f52, 0x9d9d97,
    0x169c9c, 0x8932b8, 0x3c44aa, 0x835432, 0x5e7c16, 0xb02e26, 0x1d1d21,
];

/// The dye of a banner block (`red_banner`, `blue_wall_banner`) and whether it is a wall banner.
pub fn banner_of(short_name: &str) -> Option<(usize, bool)> {
    let (color, wall) = match short_name.strip_suffix("_wall_banner") {
        Some(color) => (color, true),
        None => (short_name.strip_suffix("_banner")?, false),
    };
    Some((DYE_NAMES.iter().position(|d| *d == color)?, wall))
}

const BED_LEG: f32 = 3.0;
const BED_TOP: f32 = 9.0;
const BED_SLAB: f32 = 6.0;

/// One half of a bed: a 16 by 16 mattress 6 thick with two legs at the
/// outer end. The head half lies toward south, the foot half toward north,
/// so the pair reads as one bed facing south.
fn bed(head: bool) -> (Vec<ShapeQuad>, Vec<[[f32; 3]; 2]>) {
    // The slab, as a model box lying down: its 16 by 16 faces are the top and
    // bottom, its 6 thick faces the sides and ends.
    let min = [0.0, BED_TOP - BED_SLAB, 0.0];
    let max = [16.0, BED_TOP, 16.0];
    let (u, v) = if head { (0.0, 0.0) } else { (0.0, 22.0) };
    let (w, d) = (16.0, BED_SLAB);
    // The strip's first square is the south end, the second the north end. The one that meets the other
    // half is drawn, too, and shows while that half is missing (marked pack, run 52210774408).
    let end = |side: u8, from: f32| {
        let square = [from, v, from + w, v + d];
        face(min, max, side, map(square, X, true, Y, false))
    };
    let mut quads = vec![
        face(
            min,
            max,
            UP,
            map([u + d, v + d, u + d + w, v + d + 16.0], X, true, Z, true),
        ),
        face(
            min,
            max,
            DOWN,
            map(
                [u + 2.0 * d + w, v + d, u + 2.0 * d + 2.0 * w, v + d + 16.0],
                X,
                false,
                Z,
                true,
            ),
        ),
        end(SOUTH, u + d),
        end(NORTH, u + d + w),
        face(
            min,
            max,
            WEST,
            map(
                [u + d + w, v + d, u + 2.0 * d + w, v + d + 16.0],
                Y,
                true,
                Z,
                true,
            ),
        ),
        face(
            min,
            max,
            EAST,
            map([u, v + d, u + d, v + d + 16.0], Y, false, Z, true),
        ),
    ];
    // The two legs at the outer corners. Each has its own part of the texture and its front turned
    // with the corner it stands in, from the south-west one round the bed.
    let legs = if head {
        [(18.0, 0), (6.0, 3)]
    } else {
        [(0.0, 2), (12.0, 1)]
    };
    for (leg_v, turns) in legs {
        let leg = model_box([0.0, 0.0, 13.0], 50.0, leg_v, BED_LEG, BED_LEG, BED_LEG);
        quads.extend(leg.into_iter().map(|quad| turn(quad, turns)));
    }
    (quads, vec![[[0.0, 0.0, 0.0], [16.0, BED_TOP, 16.0]]])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn props(pairs: &[(&str, &str)]) -> Vec<(Box<str>, Box<str>)> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).into(), (*v).into()))
            .collect()
    }

    #[test]
    fn a_wall_banner_hangs_as_high_as_in_the_real_client() {
        let quads = banner_quads(true, &props(&[("facing", "south")]));
        let (low, high) = bounds(&quads[..6]);
        assert!((high[1] - 13.67).abs() < 0.01 && (low[1] - 12.33).abs() < 0.01);
        assert!((low[2] - 0.33).abs() < 0.01 && (high[2] - 1.67).abs() < 0.01);
    }

    fn bounds(quads: &[ShapeQuad]) -> ([f32; 3], [f32; 3]) {
        let mut lo = [f32::MAX; 3];
        let mut hi = [f32::MIN; 3];
        for corner in quads.iter().flat_map(|q| q.corners) {
            for axis in 0..3 {
                lo[axis] = lo[axis].min(corner[axis]);
                hi[axis] = hi[axis].max(corner[axis]);
            }
        }
        (lo, hi)
    }

    #[test]
    fn only_chests_and_beds_have_a_shape() {
        assert_eq!(texture_of("chest").as_deref(), Some("entity/chest/normal"));
        assert_eq!(
            texture_of("ender_chest").as_deref(),
            Some("entity/chest/ender")
        );
        assert_eq!(texture_of("red_bed").as_deref(), Some("entity/bed/red"));
        assert_eq!(
            texture_of("light_blue_bed").as_deref(),
            Some("entity/bed/light_blue")
        );
        assert_eq!(texture_of("stone"), None);
        assert_eq!(texture_of("crimson_bed"), None);
        assert!(shape_of("dirt", &[]).is_none());
    }

    #[test]
    fn the_chest_is_fourteen_wide_and_fourteen_high() {
        let shape = shape_of("chest", &props(&[("facing", "south")])).unwrap();
        let (lo, hi) = bounds(&shape.quads);
        assert_eq!(lo, [1.0, 0.0, 1.0]);
        assert_eq!(hi, [15.0, 14.0, 16.0], "the latch sticks out in front");
        assert_eq!(shape.boxes, vec![[[1.0, 0.0, 1.0], [15.0, 14.0, 15.0]]]);
        assert_eq!(shape.quads.len(), 18, "body, lid and latch");
    }

    #[test]
    fn every_texture_coordinate_stays_inside_the_texture() {
        for name in ["chest", "red_bed"] {
            for part in ["head", "foot"] {
                for facing in ["north", "south", "east", "west"] {
                    let shape =
                        shape_of(name, &props(&[("facing", facing), ("part", part)])).unwrap();
                    for uv in shape.quads.iter().flat_map(|q| q.uvs) {
                        assert!(
                            (0.0..=TEXTURE_SIZE).contains(&uv[0])
                                && (0.0..=TEXTURE_SIZE).contains(&uv[1]),
                            "{name} {part} {facing}: {uv:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn the_latch_faces_the_way_the_chest_does() {
        for (facing, direction) in [
            ("south", SOUTH),
            ("west", WEST),
            ("north", NORTH),
            ("east", EAST),
        ] {
            let shape = shape_of("chest", &props(&[("facing", facing)])).unwrap();
            let reach = shape
                .quads
                .iter()
                .filter(|q| q.direction == direction)
                .flat_map(|q| q.corners)
                .map(|c| match direction {
                    SOUTH => c[2] - 8.0,
                    NORTH => 8.0 - c[2],
                    EAST => c[0] - 8.0,
                    _ => 8.0 - c[0],
                })
                .fold(f32::MIN, f32::max);
            assert_eq!(reach, 8.0, "{facing}: the latch touches the block's edge");
        }
    }

    #[test]
    fn the_chest_front_uses_the_front_strip_of_the_texture() {
        let shape = shape_of("chest", &props(&[("facing", "south")])).unwrap();
        // The body's front is the last 14 by 10 rectangle of the side row, the one with the
        // latch's mark, upside down: the mark is under the lid (`1.21.11-shots-double-chest`).
        let front = shape
            .quads
            .iter()
            .find(|q| {
                q.direction == SOUTH && q.corners.iter().all(|c| c[1] <= 10.0 && c[2] == 15.0)
            })
            .unwrap();
        for (corner, uv) in front.corners.iter().zip(front.uvs) {
            assert_eq!(uv, [42.0 + 15.0 - corner[0], 33.0 + corner[1]]);
        }
        let rim = shape
            .quads
            .iter()
            .find(|q| q.direction == UP && q.corners.iter().all(|c| c[1] == 10.0))
            .unwrap();
        for (corner, uv) in rim.corners.iter().zip(rim.uvs) {
            assert_eq!(uv[1], 19.0 + 15.0 - corner[2], "the upper edge is in front");
        }
    }

    #[test]
    fn a_turned_chest_keeps_its_texture_mapping() {
        let south = shape_of("chest", &props(&[("facing", "south")])).unwrap();
        let east = shape_of("chest", &props(&[("facing", "east")])).unwrap();
        for (a, b) in south.quads.iter().zip(&east.quads) {
            assert_eq!(a.uvs, b.uvs);
            assert_ne!(a.corners, b.corners);
        }
        assert_eq!(east.quads[3].direction, EAST);
    }

    #[test]
    fn a_bed_half_is_a_slab_with_two_legs_at_its_outer_end() {
        for (part, leg_z) in [("head", 13.0), ("foot", 0.0)] {
            let shape =
                shape_of("red_bed", &props(&[("facing", "south"), ("part", part)])).unwrap();
            let (lo, hi) = bounds(&shape.quads);
            assert_eq!(lo, [0.0, 0.0, 0.0], "{part}");
            assert_eq!(hi, [16.0, 9.0, 16.0], "{part}");
            assert_eq!(shape.quads.len(), 18, "six slab faces and two legs");
            let legs: Vec<f32> = shape
                .quads
                .iter()
                .filter(|q| q.corners.iter().all(|c| c[1] <= 3.0))
                .filter(|q| q.corners.iter().any(|c| c[1] < 3.0) || q.direction == UP)
                .map(|q| q.corners[0][2])
                .collect();
            assert_eq!(legs.len(), 12);
            assert!(
                legs.iter().all(|z| (*z - leg_z).abs() <= 3.0),
                "{part}: {legs:?}"
            );
            assert_eq!(shape.boxes, vec![[[0.0, 0.0, 0.0], [16.0, 9.0, 16.0]]]);
        }
    }

    #[test]
    fn the_mattress_top_is_the_big_square_of_each_half() {
        let head = shape_of("red_bed", &props(&[("facing", "south"), ("part", "head")])).unwrap();
        let top = head
            .quads
            .iter()
            .find(|q| q.direction == UP && q.corners[0][1] == 9.0)
            .unwrap();
        let (u0, u1) = (
            top.uvs.iter().map(|uv| uv[0]).fold(f32::MAX, f32::min),
            top.uvs.iter().map(|uv| uv[0]).fold(f32::MIN, f32::max),
        );
        let (v0, v1) = (
            top.uvs.iter().map(|uv| uv[1]).fold(f32::MAX, f32::min),
            top.uvs.iter().map(|uv| uv[1]).fold(f32::MIN, f32::max),
        );
        assert_eq!([u0, v0, u1, v1], [6.0, 6.0, 22.0, 22.0]);
        let foot = shape_of("red_bed", &props(&[("facing", "south"), ("part", "foot")])).unwrap();
        let top = foot
            .quads
            .iter()
            .find(|q| q.direction == UP && q.corners[0][1] == 9.0)
            .unwrap();
        assert_eq!(
            top.uvs.iter().map(|uv| uv[1]).fold(f32::MAX, f32::min),
            28.0
        );
    }

    #[test]
    fn the_chest_lid_top_is_the_wood_square_not_the_dark_underside() {
        let shape = shape_of("chest", &props(&[("facing", "south")])).unwrap();
        let top = shape
            .quads
            .iter()
            .find(|q| q.direction == UP && q.corners[0][1] == 14.0)
            .unwrap();
        // The lid strip holds the underside first (u 14 to 28), the top second.
        assert_eq!(top.uvs[0][0].min(top.uvs[2][0]), 28.0);
        assert_eq!(top.uvs[0][0].max(top.uvs[2][0]), 42.0);
    }

    /// The outlines are the real client's (`1.21.11-block-probe`).
    #[test]
    fn a_chest_half_lies_where_the_real_client_has_it() {
        for (name, facing, half, outline) in [
            ("chest", "north", "right", [0.0, 1.0, 15.0, 15.0]),
            ("chest", "east", "right", [1.0, 0.0, 15.0, 15.0]),
            ("trapped_chest", "south", "right", [1.0, 1.0, 16.0, 15.0]),
        ] {
            let shape = shape_of(name, &props(&[("facing", facing), ("type", half)])).unwrap();
            let [x, z, far_x, far_z] = outline;
            assert_eq!(shape.boxes, vec![[[x, 0.0, z], [far_x, 14.0, far_z]]]);
        }
    }

    /// Which way the lid's picture lies in the real client: its right and its lower edge in the world, for
    /// each facing (`02_boxes` in `1.21.11-shots-block-pack`, run 52210774408).
    #[test]
    fn a_shulker_box_is_turned_like_the_real_one() {
        for (facing, right, down) in [
            ("up", [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
            ("down", [1.0, 0.0, 0.0], [0.0, 0.0, -1.0]),
            ("north", [-1.0, 0.0, 0.0], [0.0, -1.0, 0.0]),
            ("south", [1.0, 0.0, 0.0], [0.0, -1.0, 0.0]),
            ("east", [0.0, 0.0, -1.0], [0.0, -1.0, 0.0]),
            ("west", [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]),
        ] {
            let turn = ShulkerTurn(facing);
            let middle = turn.point([8.0; 3]);
            let along = |p: [f32; 3]| {
                let to = turn.point(p);
                [0, 1, 2].map(|axis| to[axis] - middle[axis])
            };
            assert_eq!(along([9.0, 8.0, 8.0]), right, "{facing}");
            assert_eq!(along([8.0, 8.0, 9.0]), down, "{facing}");
            let named = [DOWN, UP, NORTH, SOUTH, WEST, EAST];
            let faces = ["down", "up", "north", "south", "west", "east"];
            let at = faces.iter().position(|face| *face == facing).unwrap();
            assert_eq!(turn.direction(UP), named[at], "{facing}");
        }
    }

    /// Neighbouring sides meet at the same column of the texture, and the top and the bottom meet the
    /// front and their neighbours as on a net cut out of paper.
    #[test]
    fn a_box_folds_from_its_net() {
        let (w, h, d) = (6.0, 5.0, 4.0);
        let quads = model_box([0.0; 3], 0.0, 0.0, w, h, d);
        let uv = |direction: u8, corner: [f32; 3]| {
            let quad = quads.iter().find(|q| q.direction == direction).unwrap();
            quad.uvs[quad.corners.iter().position(|c| *c == corner).unwrap()]
        };
        for y in [0.0, h] {
            assert_eq!(uv(WEST, [0.0, y, d]), uv(SOUTH, [0.0, y, d]));
            assert_eq!(uv(SOUTH, [w, y, d]), uv(EAST, [w, y, d]));
            assert_eq!(uv(EAST, [w, y, 0.0]), uv(NORTH, [w, y, 0.0]));
            assert_eq!(uv(NORTH, [0.0, y, 0.0])[0], 2.0 * (w + d));
        }
        for x in [0.0, w] {
            assert_eq!(uv(UP, [x, h, d]), uv(SOUTH, [x, h, d]));
        }
        assert_eq!(uv(UP, [w, h, d]), uv(DOWN, [0.0, 0.0, d]));
        assert_eq!(uv(UP, [w, h, 0.0]), uv(DOWN, [0.0, 0.0, 0.0]));
    }

    /// Around the box the strip runs on without a break, from the front over the east side to the
    /// back and over the west side to the front again. `dc_single-ender_side`, run 52195007996, shows
    /// the ender chest's uneven side that way round.
    #[test]
    fn the_sides_of_a_chest_go_on_where_its_front_ends() {
        let shape = shape_of("ender_chest", &props(&[("facing", "south")])).unwrap();
        let side = |direction: u8| {
            let mut quads = shape.quads.iter().filter(|q| q.direction == direction);
            *quads.next().unwrap()
        };
        let u_at = |quad: ShapeQuad, x: f32, z: f32| {
            let at = quad.corners.iter().position(|c| c[0] == x && c[2] == z);
            quad.uvs[at.unwrap()][0]
        };
        let (front, back, west, east) = (side(SOUTH), side(NORTH), side(WEST), side(EAST));
        assert_eq!(u_at(front, 15.0, 15.0), 42.0);
        assert_eq!(u_at(east, 15.0, 15.0), 42.0);
        assert_eq!(u_at(east, 15.0, 1.0), 28.0);
        assert_eq!(u_at(back, 15.0, 1.0), 28.0);
        assert_eq!(u_at(back, 1.0, 1.0), 14.0);
        assert_eq!(u_at(west, 1.0, 1.0), 14.0);
        assert_eq!(u_at(west, 1.0, 15.0), 0.0);
        assert_eq!(u_at(front, 1.0, 15.0), 56.0);
    }

    #[test]
    fn the_halves_of_a_double_chest_meet_with_one_latch() {
        for name in ["chest", "trapped_chest", "copper_chest"] {
            let half =
                |half| shape_of(name, &props(&[("facing", "south"), ("type", half)])).unwrap();
            // Facing south, the right half is the western one.
            let (right, left) = (half("right"), half("left"));
            assert!(right.texture.ends_with("_right") && left.texture.ends_with("_left"));
            let (lo, hi) = bounds(&right.quads);
            assert_eq!((lo[0], hi[0]), (1.0, 16.0));
            let (lo, hi) = bounds(&left.quads);
            assert_eq!((lo[0], hi[0]), (0.0, 15.0));
            for (shape, open, side) in [(&right, EAST, 16.0), (&left, WEST, 0.0)] {
                assert_eq!(shape.quads.len(), 5 + 5 + 6);
                let shut = |q: &&ShapeQuad| {
                    q.direction == open && q.corners.iter().all(|c| c[0] == side && c[2] < 15.5)
                };
                assert_eq!(shape.quads.iter().filter(shut).count(), 0, "{name}");
                let latch = shape.quads.iter().flat_map(|q| q.corners);
                assert!(
                    latch
                        .filter(|c| c[2] == 16.0)
                        .all(|c| (c[0] - side).abs() <= 1.0)
                );
            }
        }
        let single = shape_of("ender_chest", &props(&[("type", "left")])).unwrap();
        assert_eq!(
            single.texture, "entity/chest/ender",
            "no double ender chests"
        );
        assert!(is_chest("waxed_oxidized_copper_chest") && !is_chest("chest_minecart"));
    }

    #[test]
    fn shulker_boxes_fill_the_block_and_turn_their_lid_to_the_facing() {
        assert_eq!(
            texture_of("purple_shulker_box").as_deref(),
            Some("entity/shulker/shulker_purple")
        );
        assert_eq!(
            texture_of("shulker_box").as_deref(),
            Some("entity/shulker/shulker")
        );
        for (facing, axis, high) in [
            ("up", 1, true),
            ("down", 1, false),
            ("north", 2, false),
            ("south", 2, true),
            ("east", 0, true),
            ("west", 0, false),
        ] {
            let shape = shape_of("red_shulker_box", &props(&[("facing", facing)])).unwrap();
            let (lo, hi) = bounds(&shape.quads);
            assert_eq!((lo, hi), ([0.0; 3], [16.0; 3]), "{facing}");
            // The lid is the 12 high box: its far face is the one on the block's edge.
            let edge = if high { 16.0 } else { 0.0 };
            let lid_top = shape.quads.iter().any(|q| {
                q.corners.iter().all(|c| c[axis] == edge) && q.uvs.iter().all(|uv| uv[1] <= 16.0)
            });
            assert!(lid_top, "{facing}");
            for uv in shape.quads.iter().flat_map(|q| q.uvs) {
                assert!(
                    (0.0..=TEXTURE_SIZE).contains(&uv[0]) && (0.0..=TEXTURE_SIZE).contains(&uv[1])
                );
            }
        }
    }

    #[test]
    fn a_sign_out_of_range_has_no_board_but_keeps_its_outline() {
        for name in [
            "oak_sign",
            "birch_wall_sign",
            "oak_hanging_sign",
            "oak_wall_hanging_sign",
        ] {
            let full = shape_of(name, &[]).unwrap();
            let bare = lidless_shape_of(name, &[]).unwrap();
            assert!(!full.quads.is_empty(), "{name}");
            assert!(bare.quads.is_empty(), "{name}");
            assert_eq!(bare.boxes, full.boxes, "{name}");
        }
    }

    #[test]
    fn every_sign_kind_of_every_wood_has_a_shape_on_its_own_texture() {
        for wood in SIGN_WOODS {
            for (suffix, hanging) in [
                ("sign", false),
                ("wall_sign", false),
                ("hanging_sign", true),
                ("wall_hanging_sign", true),
            ] {
                let shape = shape_of(&format!("{wood}_{suffix}"), &[]).unwrap();
                let expect = if hanging {
                    format!("entity/signs/hanging/{wood}")
                } else {
                    format!("entity/signs/{wood}")
                };
                assert_eq!(shape.texture, expect);
            }
        }
        assert_eq!(sign_of("oak_planks"), None);
        assert_eq!(sign_of("oak_sign"), Some(("oak", SignKind::Standing)));
        assert_eq!(
            sign_of("pale_oak_wall_hanging_sign"),
            Some(("pale_oak", SignKind::WallHanging))
        );
    }

    #[test]
    fn a_standing_sign_is_a_board_one_block_wide_on_a_post() {
        let shape = shape_of("oak_sign", &props(&[("rotation", "0")])).unwrap();
        let (lo, hi) = bounds(&shape.quads);
        assert!(
            (lo[0] - 0.0).abs() < 1e-4 && (hi[0] - 16.0).abs() < 1e-4,
            "{lo:?} {hi:?}"
        );
        assert_eq!(lo[1], 0.0);
        assert!((hi[1] - 17.333_334).abs() < 1e-3);
        assert_eq!(shape.quads.len(), 12);
        for quad in &shape.quads {
            for uv in quad.uvs {
                assert!(uv[0] <= 64.0 && uv[1] <= 32.0, "{uv:?}");
            }
        }
    }

    #[test]
    fn a_standing_sign_turns_with_its_rotation() {
        let south = shape_of("oak_sign", &props(&[("rotation", "0")])).unwrap();
        let north = shape_of("oak_sign", &props(&[("rotation", "8")])).unwrap();
        let (_, south_hi) = bounds(&south.quads[..6]);
        let (_, north_hi) = bounds(&north.quads[..6]);
        assert!((south_hi[0] - north_hi[0]).abs() < 1e-3);
        // The board's front is the south face at rotation 0 and the north face at 8.
        assert_eq!(south.quads[2].direction, SOUTH);
        assert_eq!(north.quads[2].direction, NORTH);
        let east = shape_of("oak_sign", &props(&[("rotation", "12")])).unwrap();
        assert_eq!(east.quads[2].direction, EAST);
    }

    #[test]
    fn a_wall_sign_hugs_the_wall_behind_it() {
        let shape = shape_of("oak_wall_sign", &props(&[("facing", "north")])).unwrap();
        let (lo, hi) = bounds(&shape.quads);
        assert!(hi[2] > 15.5 && lo[2] > 14.0, "{lo:?} {hi:?}");
        assert!((hi[1] - lo[1] - 8.0).abs() < 1e-3);
    }

    #[test]
    fn mob_heads_are_eight_pixel_cubes() {
        let skull = shape_of("zombie_head", &props(&[("rotation", "0")])).unwrap();
        assert_eq!(skull.texture, "entity/zombie/zombie");
        let near = |(lo, hi): ([f32; 3], [f32; 3]), (a, b): ([f32; 3], [f32; 3])| {
            (0..3).all(|i| (lo[i] - a[i]).abs() < 1e-3 && (hi[i] - b[i]).abs() < 1e-3)
        };
        assert!(near(
            bounds(&skull.quads),
            ([4.0, 0.0, 4.0], [12.0, 8.0, 12.0])
        ));
        let wall = shape_of("skeleton_wall_skull", &props(&[("facing", "south")])).unwrap();
        assert!(near(
            bounds(&wall.quads),
            ([4.0, 4.0, 0.0], [12.0, 12.0, 8.0])
        ));
        assert_eq!(skull_of("dragon_head").map(|s| s.tile), Some(DRAGON_TILE));
        assert_eq!(
            skull_of("player_wall_head"),
            Some(Skull {
                tile: "entity/player/wide/steve",
                wall: true,
                wide: false
            })
        );
    }

    /// The end between the halves of a bed is there, too: real frames with a marked pack, run
    /// 52210774408, `vfe-k4v0` and `vfe-k5v1`.
    #[test]
    fn both_ends_of_a_bed_half_have_a_picture() {
        for (part, v) in [("head", 0.0), ("foot", 22.0)] {
            let bed = shape_of("red_bed", &props(&[("facing", "south"), ("part", part)])).unwrap();
            for (side, u) in [(SOUTH, 6.0), (NORTH, 22.0)] {
                let end = bed.quads[..6].iter().find(|q| q.direction == side).unwrap();
                let low = |i: usize| end.uvs.iter().fold(f32::MAX, |l, uv| l.min(uv[i]));
                assert_eq!([low(0), low(1)], [u, v], "{part} {side}");
            }
        }
    }

    /// Real frames with a marked pack, run 52210774408, `vfd-k6v0` and `vfd-k6v1`.
    #[test]
    fn a_dragons_right_scale_and_nostril_mirror_the_left_ones() {
        let quads = worn_dragon_quads(0.0);
        let at = |min: [f32; 3]| {
            let part = DRAGON_BOXES
                .iter()
                .position(|part| part.min == min)
                .unwrap();
            &quads[part * 6..part * 6 + 6]
        };
        for (left, right) in [
            (at([-5.0, -12.0, -4.0]), at([3.0, -12.0, -4.0])),
            (at([-5.0, -3.0, -22.0]), at([3.0, -3.0, -22.0])),
        ] {
            for (a, b) in left.iter().zip(right) {
                for i in 0..4 {
                    let [x, y, z] = a.corners[i];
                    assert_eq!(b.corners[3 - i], [16.0 - x, y, z]);
                    assert_eq!(b.uvs[3 - i], a.uvs[i]);
                }
            }
        }
        // The tongue lies at the hinge: the jaw's upper side starts on the picture at its back.
        let tongue = quads[36..].iter().find(|q| q.direction == UP).unwrap();
        let back = |i: usize| tongue.corners[i][2] < 8.0 + 12.0;
        assert!((0..4).all(|i| tongue.uvs[i][1] == if back(i) { 65.0 } else { 81.0 }));
    }

    /// Fitted outlines of the real client, run 52301616949, `07_dragon_heads`.
    #[test]
    fn a_dragon_head_on_a_wall_is_four_pixels_above_a_standing_one() {
        let head = |name: &str, properties: &[(&str, &str)]| {
            let skull = skull_of(name).unwrap();
            bounds(&dragon_head_quads(skull, &props(properties), 0.0))
        };
        let (stands, _) = head("dragon_head", &[("rotation", "8")]);
        let (hangs, _) = head("dragon_wall_head", &[("facing", "south")]);
        assert!((hangs[1] - stands[1] - 4.0).abs() < 1e-3);
        assert!((stands[1] - (DRAGON_BLOCK_LIFT - 8.0 * DRAGON_SCALE)).abs() < 1e-3);
    }

    #[test]
    fn a_hanging_sign_has_chains_above_its_board_inside_the_block() {
        for attached in ["false", "true"] {
            let shape = shape_of(
                "oak_hanging_sign",
                &props(&[("rotation", "0"), ("attached", attached)]),
            )
            .unwrap();
            // The board's six faces, then at least four flat chain faces.
            assert!(shape.quads.len() >= 6 + 4, "{attached}");
            let chain_quads = &shape.quads[6..];
            for q in chain_quads {
                for c in q.corners {
                    assert!(c.iter().all(|v| (-0.01..=16.01).contains(v)), "{c:?}");
                    assert!((10.0..=16.0).contains(&c[1]), "{c:?}");
                }
                for uv in q.uvs {
                    assert!((0.0..=26.0).contains(&uv[0]) && (6.0..=12.0).contains(&uv[1]));
                }
            }
        }
        let straight = shape_of("oak_hanging_sign", &props(&[("attached", "false")])).unwrap();
        let arch = shape_of("oak_hanging_sign", &props(&[("attached", "true")])).unwrap();
        assert_eq!(arch.quads.len(), 6 + 4);
        assert_eq!(straight.quads.len(), 6 + 8);
    }

    /// From behind it is the same arch: the halves meet in the middle at the top.
    #[test]
    fn a_plane_of_a_chain_shows_the_same_from_both_sides() {
        for attached in ["false", "true"] {
            let properties = props(&[("rotation", "2"), ("attached", attached)]);
            let shape = shape_of("oak_hanging_sign", &properties).unwrap();
            for pair in shape.quads[6..].chunks(2) {
                for (corner, uv) in pair[0].corners.iter().zip(pair[0].uvs) {
                    let behind = pair[1].corners.iter().position(|c| c == corner).unwrap();
                    assert_eq!(pair[1].uvs[behind], uv, "{attached}");
                }
            }
        }
    }

    #[test]
    fn a_wall_hanging_sign_chains_reach_the_beam() {
        let shape = shape_of("oak_wall_hanging_sign", &props(&[("facing", "south")])).unwrap();
        assert_eq!(shape.quads.len(), 12 + 8);
    }

    #[test]
    fn a_piglin_head_has_a_snout_tusks_and_ears() {
        let piglin = shape_of("piglin_head", &props(&[("rotation", "0")])).unwrap();
        let skeleton = shape_of("skeleton_skull", &props(&[("rotation", "0")])).unwrap();
        assert_eq!(skeleton.quads.len(), 6);
        assert_eq!(piglin.quads.len(), 6 + 6 + 12 + 12);
        for q in &piglin.quads {
            for uv in q.uvs {
                assert!((0.0..=64.0).contains(&uv[0]) && (0.0..=64.0).contains(&uv[1]));
            }
        }
    }

    #[test]
    fn a_shut_shulker_lid_is_the_lid_of_the_closed_box_and_an_open_one_rises_and_spins() {
        let props: Vec<(Box<str>, Box<str>)> = vec![("facing".into(), "up".into())];
        let closed = shape_of("shulker_box", &props).unwrap();
        let lid = shulker_lid_of("shulker_box", &props).unwrap();
        let mut quads = Vec::new();
        shulker_lid_quads_into(&mut quads, &lid, 0.0);
        let base = shulker_base().len();
        assert_eq!(quads.len(), closed.quads.len() - base);
        for (a, b) in quads.iter().zip(&closed.quads[base..]) {
            for (p, q) in a.corners.iter().zip(&b.corners) {
                assert!((0..3).all(|i| (p[i] - q[i]).abs() < 1e-4));
            }
        }
        // Fully open: 8 sixteenths higher, and turned three quarters round, so the lid's corner
        // that began at the north west is at the south west.
        shulker_lid_quads_into(&mut quads, &lid, 1.0);
        let top = quads
            .iter()
            .flat_map(|q| q.corners)
            .map(|c| c[1])
            .fold(0.0, f32::max);
        assert!((top - 24.0).abs() < 1e-3);
        // The body without its lid is the base alone.
        let lidless = lidless_shape_of("shulker_box", &props).unwrap();
        assert_eq!(lidless.quads.len(), base);
        assert!(shulker_lid_of("stone", &props).is_none());
    }

    #[test]
    fn a_banner_flag_waves_once_every_hundred_ticks_and_differs_by_position() {
        let at = [3, 70, -5];
        assert!((banner_wave(at, 0.0) - banner_wave(at, 100.0)).abs() < 1e-6);
        assert!((banner_wave(at, 10.5) - banner_wave(at, 110.5)).abs() < 1e-6);
        let waves: Vec<f32> = (0..100).map(|t| banner_wave(at, f64::from(t))).collect();
        let (lo, hi) = waves
            .iter()
            .fold((1.0f32, -1.0f32), |(lo, hi), &w| (lo.min(w), hi.max(w)));
        assert!((hi - -0.0025).abs() < 1e-3 && (lo - -0.0225).abs() < 1e-3);
        assert!(banner_wave([0, 0, 0], 0.0) != banner_wave([1, 0, 0], 0.0));
        // The flag leans about its top edge: the top stays, the bottom moves.
        let props: Vec<(Box<str>, Box<str>)> = vec![("rotation".into(), "0".into())];
        let still = banner_quads(false, &props);
        let leaning = banner_quads_waving(false, &props, -0.0225);
        let n = still.len();
        let (a, b) = (&still[n - 6..], &leaning[n - 6..]);
        let lowest = |q: &[ShapeQuad]| {
            q.iter()
                .flat_map(|q| q.corners)
                .min_by(|x, y| x[1].total_cmp(&y[1]))
                .unwrap()
        };
        assert!((lowest(a)[2] - lowest(b)[2]).abs() > 0.01);
        assert_eq!(still[..n - 6], leaning[..n - 6]);
    }

    #[test]
    fn a_flag_waves_as_modelled_before_it_is_turned() {
        let wave = -0.0181f32;
        let (sin, cos) = (wave * std::f32::consts::PI).sin_cos();
        for stand in 0..STANDS {
            let (wall, property) = stand_property(stand);
            assert_eq!(stand_of(wall, &property), stand);
            let mut flag = banner_flag();
            for corner in flag.iter_mut().flat_map(|quad| &mut quad.corners) {
                let down = corner[1] - 44.0;
                corner[1] = 44.0 + down * cos - (corner[2] - 1.0) * sin;
                corner[2] = 1.0 + (corner[2] - 1.0) * cos + down * sin;
            }
            let placed = place(flag, SIGN_SCALE, banner_offset(wall)).into_iter();
            let expected: Vec<ShapeQuad> = if wall {
                placed.map(|q| turn(q, facing_turns(&property))).collect()
            } else {
                placed
                    .map(|q| rotate(q, rotation_degrees(&property)))
                    .collect()
            };
            let quads = banner_quads_waving(wall, &property, wave);
            assert_eq!(quads[quads.len() - 6..], expected, "stand {stand}");
        }
    }

    #[test]
    fn a_player_head_is_the_skull_of_its_stand() {
        for (name, wall) in [("player_head", false), ("player_wall_head", true)] {
            let skull = skull_of(name).unwrap();
            for stand in (0..STANDS).filter(|&stand| stand_property(stand).0 == wall) {
                let (_, property) = stand_property(stand);
                assert_eq!(
                    player_head_quads(skull, &property),
                    skull_quads(skull, &property, true).0
                );
            }
        }
    }

    #[test]
    fn a_lidless_chest_keeps_the_body_and_the_lid_alone_has_the_rest() {
        let props = props(&[("facing", "north")]);
        let whole = shape_of("chest", &props).unwrap();
        let body = lidless_shape_of("chest", &props).unwrap();
        let lid = chest_lid_of("chest", &props).unwrap();
        assert_eq!(body.quads.len(), 6, "a body is six faces");
        assert_eq!(lid.quads.len(), whole.quads.len() - body.quads.len());
        assert_eq!(body.boxes, whole.boxes);
        assert!(lidless_shape_of("stone", &props).is_none());
        assert!(chest_lid_of("shulker_box", &props).is_none());
    }

    #[test]
    fn a_shut_lid_lies_where_the_whole_chest_has_it() {
        for facing in ["south", "west", "north", "east"] {
            let props = props(&[("facing", facing)]);
            let whole = shape_of("chest", &props).unwrap();
            let lid = chest_lid_of("chest", &props).unwrap();
            let mut out = Vec::new();
            lid_quads_into(&mut out, &lid, 0.0);
            let tail = &whole.quads[whole.quads.len() - out.len()..];
            for (a, b) in out.iter().zip(tail) {
                for (p, q) in a.corners.iter().zip(&b.corners) {
                    for k in 0..3 {
                        assert!((p[k] - q[k]).abs() < 1e-4, "{facing} {a:?} {b:?}");
                    }
                }
                assert_eq!(a.direction, b.direction);
            }
        }
    }

    #[test]
    fn an_open_lid_stands_up_at_the_back_of_the_chest() {
        let lid = chest_lid_of("chest", &props(&[("facing", "south")])).unwrap();
        let mut out = Vec::new();
        lid_quads_into(&mut out, &lid, std::f32::consts::FRAC_PI_2);
        let (low, high) = out
            .iter()
            .flat_map(|q| q.corners)
            .fold((f32::MAX, f32::MIN), |(lo, hi), p| {
                (lo.min(p[1]), hi.max(p[1]))
            });
        // The lid is 14 deep and the latch reaches 1 further: stood on its hinge at 9 it
        // reaches up to 24 sixteenths.
        assert!((high - 24.0).abs() < 1e-3, "{high}");
        assert!(low > 8.9, "{low}");
        for q in &out {
            for p in q.corners {
                // Behind the front of the chest: the lid leans back over its hinge.
                assert!(p[2] <= 3.01, "{p:?}");
            }
        }
    }

    #[test]
    fn a_player_head_is_drawn_by_the_entity_pass_with_a_hat_layer() {
        let shape = shape_of("player_head", &props(&[("rotation", "0")])).unwrap();
        assert!(shape.quads.is_empty());
        assert_eq!(shape.boxes.len(), 1);
        let skull = skull_of("player_head").unwrap();
        let quads = player_head_quads(skull, &props(&[("rotation", "0")]));
        assert_eq!(quads.len(), 12);
        // The hat layer is a hair wider than the head and uses the second texture box.
        let (head, hat) = quads.split_at(6);
        let width = |q: &[ShapeQuad]| {
            let xs = q.iter().flat_map(|q| q.corners.map(|c| c[0]));
            xs.clone().fold(f32::MIN, f32::max) - xs.fold(f32::MAX, f32::min)
        };
        assert!(width(hat) > width(head) && width(hat) < width(head) + 1.0);
        assert!(hat.iter().all(|q| q.uvs.iter().all(|uv| uv[0] >= 32.0)));
    }

    #[test]
    fn a_heads_sides_and_top_meet_its_face_in_the_texture() {
        let skull = skull_of("player_head").unwrap();
        for quad in worn_skull_quads(skull, false) {
            let beside = match quad.direction {
                UP => [None, Some(8.0)],
                WEST => [Some(8.0), None],
                EAST => [Some(16.0), None],
                _ => continue,
            };
            for (corner, uv) in quad.corners.iter().zip(quad.uvs) {
                let front = corner[2] == 12.0;
                for (at, edge) in uv.into_iter().zip(beside) {
                    assert!(edge.is_none_or(|edge| (at == edge) == front), "{quad:?}");
                }
            }
        }
    }
}
