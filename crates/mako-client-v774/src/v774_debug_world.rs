//! What F3+B and F3+G draw into the world. Colours and widths are measured from a real
//! 1.21.11 frame.

use glam::{DVec3, IVec3, Vec3};
use mako_physics_v774::combat::{baby_metadata, entity_box};
use mako_physics_v774::pose::{is_posed_player, remote_dimensions};
use mako_protocol::v774::metadata::EntityDataValue;
use mako_render::{
    boxes::{Boxes, LineView},
    rgba,
};
use mako_world_v774::Entity;
use mako_world_v774::hanging::Hanging;
use mako_world_v774::sizes::{baby_eye_fraction, eye_fraction, is_living};

use crate::chunk_borders::ChunkBorders;
use crate::hitbox::HitboxColors;
use crate::v774_game::entities::Stance;

const YELLOW: u32 = 0xffff00;
const CYAN: u32 = 0x009b9b;
const BLUE: u32 = 0x4040ff;
const RED: u32 = 0xff0000;
const WHITE: u32 = 0xffffff;
const LOOK_BLUE: u32 = 0x0000ff;
const THIN: f32 = 1.0;
const HITBOX: f32 = 2.5;
const NEIGHBOUR: f32 = 4.0;
/// How far the line along an entity's look reaches, and the strokes of its head.
const LOOK_REACH: f32 = 2.0;
const HEAD: f32 = 0.2;
const CHUNK: i32 = 16;
/// How far above and below the player the level lines go.
const LEVELS: i32 = 32;

/// The line along a wall of the chunk, `at` blocks from its corner.
fn wall_colour(at: i32) -> u32 {
    if at % CHUNK == 0 {
        BLUE
    } else if at % 4 == 0 {
        CYAN
    } else {
        YELLOW
    }
}

fn level_colour(y: i32) -> u32 {
    if y.rem_euclid(CHUNK) == 0 {
        BLUE
    } else if y.rem_euclid(8) == 0 {
        CYAN
    } else {
        YELLOW
    }
}

/// `feet` is the player's position; `floor` and `ceiling` bound the dimension.
pub fn chunk_borders(boxes: &mut Boxes, view: &LineView, feet: [f64; 3], floor: i32, ceiling: i32) {
    if !feet.iter().all(|v| v.is_finite()) || floor >= ceiling {
        return;
    }
    let block = |v: f64| v.floor().clamp(-3.0e7, 3.0e7) as i32;
    let corner = IVec3::new(
        block(feet[0]).div_euclid(CHUNK) * CHUNK,
        0,
        block(feet[2]).div_euclid(CHUNK) * CHUNK,
    );
    let shift = boxes.origin();
    let at = |x: i32, y: i32, z: i32| (corner + IVec3::new(x, y, z) - shift).as_vec3();
    let y = block(feet[1]).clamp(floor, ceiling);
    let (low, high) = (
        (y - LEVELS).max(floor) & !1,
        y.saturating_add(LEVELS).min(ceiling),
    );
    for along in (0..CHUNK).step_by(2) {
        let back = CHUNK - along;
        for (x, z) in [(along, 0), (CHUNK, along), (back, CHUNK), (0, back)] {
            let color = rgba(wall_colour(along), 1.0);
            boxes.stroke(at(x, floor, z), at(x, ceiling, z), view, THIN, color);
        }
    }
    for level in (low..=high).step_by(2) {
        let ring = [(0, 0), (CHUNK, 0), (CHUNK, CHUNK), (0, CHUNK), (0, 0)];
        for pair in ring.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let color = rgba(level_colour(level), 1.0);
            boxes.stroke(at(a.0, level, a.1), at(b.0, level, b.1), view, THIN, color);
        }
    }
    // The corners of this chunk and of the ones around it.
    for x in -1..=2 {
        for z in -1..=2 {
            let (x, z) = (x * CHUNK, z * CHUNK);
            let color = rgba(RED, 0.5);
            boxes.stroke(at(x, floor, z), at(x, ceiling, z), view, NEIGHBOUR, color);
        }
    }
}

/// The Chunk Borders mod's own lines, in its colours, over the whole height of the world.
pub fn mod_borders(
    boxes: &mut Boxes,
    view: &LineView,
    borders: &ChunkBorders,
    feet: [f64; 3],
    (floor, ceiling): (i32, i32),
) {
    let shift = boxes.origin().as_vec3();
    borders.lines_between(feet, floor, ceiling, |a, b, color| {
        let color = rgba(color >> 8, (color & 0xff) as f32 / 255.0);
        boxes.stroke(a - shift, b - shift, view, THIN, color);
    });
}

/// Whether the real client draws the box of `entity` where its body is near enough to be drawn. An
/// invisible one has no box for anybody: not for its own team, not for a spectator, not when it
/// glows or wears armour (oracle run 52171251439, `1.21.11-shots-hitboxes`).
pub fn box_shown(entity: &Entity, spectator: bool) -> bool {
    // A spectator has the flag from the server; the player list says it too.
    !entity.is_invisible() && !spectator
}

/// The box of `entity` from its feet, as large as the crosshair has it (`scale` is the attribute), `None` for one without a size (a display, a marker stand),
/// of which only the arrow shows.
fn extent(
    kind: &str,
    entity: &Entity,
    hanging: Option<Hanging>,
    scale: Option<i32>,
) -> Option<(DVec3, DVec3)> {
    if let Some(Hanging { place, min, max }) = hanging {
        let place = DVec3::from(place);
        return Some((DVec3::from(min) - place, DVec3::from(max) - place));
    }
    let short = kind.strip_prefix("minecraft:").unwrap_or(kind);
    let around = |width: f64, height: f64| {
        let half = DVec3::new(width / 2.0, 0.0, width / 2.0);
        (-half, half + DVec3::Y * height)
    };
    match short {
        "block_display" | "item_display" | "text_display" => None,
        "area_effect_cloud" => {
            let radius = match entity.metadata.get(&8) {
                Some(EntityDataValue::Float(radius)) => f64::from(radius.clamp(0.0, 32.0)),
                _ => 3.0,
            };
            Some(around(radius * 2.0, 0.5))
        }
        _ => {
            let marker = short == "armor_stand"
                && matches!(entity.metadata.get(&15), Some(EntityDataValue::Byte(flags)) if flags & 0x10 != 0);
            let place = DVec3::from_array(entity.position);
            let bounds = entity_box(kind, entity, entity.position, scale).filter(|_| !marker)?;
            let low = DVec3::new(bounds.min_x, bounds.min_y, bounds.min_z) - place;
            let high = DVec3::new(bounds.max_x, bounds.max_y, bounds.max_z) - place;
            (low.is_finite() && high.is_finite()).then_some((low, high))
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Boxed<'a> {
    pub kind: &'a str,
    pub entity: &'a Entity,
    pub pose: Stance,
    /// The box of a frame, painting or knot.
    pub hanging: Option<Hanging>,
}

/// A white box around an entity, a red one at the eyes of a living one, and a blue arrow along the
/// look. They go with the body from frame to frame, not from tick to tick and not to where the
/// server has it already (oracle run 52181329928, `1.21.11-shots-hitbox-moving`).
pub fn hitboxes<'a>(
    boxes: &mut Boxes,
    view: &LineView,
    scale: Option<i32>,
    (tint, detail): (Option<HitboxColors>, bool),
    shown: impl Iterator<Item = Boxed<'a>>,
) {
    let origin = boxes.origin().as_dvec3();
    for boxed in shown {
        let Boxed {
            kind, entity, pose, ..
        } = boxed;
        let feet = DVec3::from_array(pose.feet) - origin;
        let extent = extent(kind, entity, boxed.hanging, scale);
        let height = extent.map_or(0.0, |(low, high)| high.y - low.y);
        let eye = (feet + DVec3::Y * eyes(kind, entity, height)).as_vec3();
        let line = tint.map_or(WHITE, |colors| {
            colors.color_of(kind == "minecraft:player", is_living(kind)) >> 8
        });
        if let Some((low, high)) = extent {
            let (min, max) = ((feet + low).as_vec3(), (feet + high).as_vec3());
            for level in [min.y, max.y] {
                square(boxes, view, min, max, level, line);
            }
            for (x, z) in [
                (min.x, min.z),
                (max.x, min.z),
                (max.x, max.z),
                (min.x, max.z),
            ] {
                let (a, b) = (Vec3::new(x, min.y, z), Vec3::new(x, max.y, z));
                boxes.stroke(a, b, view, HITBOX, rgba(line, 1.0));
            }
            if detail && is_living(kind) {
                square(boxes, view, min, max, eye.y, RED);
            }
        }
        let (yaw, pitch) = (pose.yaw.to_radians(), pose.pitch.to_radians());
        let look = Vec3::new(
            -yaw.sin() * pitch.cos(),
            -pitch.sin(),
            yaw.cos() * pitch.cos(),
        );
        if detail {
            arrow(boxes, view, eye, look);
        }
    }
}

/// How high over the feet the eyes are in a box of this height.
fn eyes(kind: &str, entity: &Entity, height: f64) -> f64 {
    if is_posed_player(kind) {
        let plain = remote_dimensions(entity, 1.0);
        return height * f64::from(plain.eye_height / plain.height);
    }
    let share = if baby_metadata(kind, entity) {
        baby_eye_fraction(kind)
    } else {
        eye_fraction(kind)
    };
    height * f64::from(share)
}

fn square(boxes: &mut Boxes, view: &LineView, min: Vec3, max: Vec3, y: f32, color: u32) {
    let ring = [
        Vec3::new(min.x, y, min.z),
        Vec3::new(max.x, y, min.z),
        Vec3::new(max.x, y, max.z),
        Vec3::new(min.x, y, max.z),
    ];
    for i in 0..ring.len() {
        let next = ring[(i + 1) % ring.len()];
        boxes.stroke(ring[i], next, view, HITBOX, rgba(color, 1.0));
    }
}

fn arrow(boxes: &mut Boxes, view: &LineView, from: Vec3, look: Vec3) {
    let tip = from + look * LOOK_REACH;
    let color = rgba(LOOK_BLUE, 1.0);
    boxes.stroke(from, tip, view, HITBOX, color);
    let side = look.cross(Vec3::Y).try_normalize().unwrap_or(Vec3::X);
    let up = side.cross(look);
    for out in [side, -side, up, -up] {
        boxes.stroke(tip, tip + (out - look) * HEAD, view, HITBOX, color);
    }
}

/// The origin the lines are built from, in whole blocks.
pub fn begin(boxes: &mut Boxes, origin: IVec3) {
    boxes.clear();
    boxes.set_origin(origin);
}

#[cfg(test)]
mod tests {
    use mako_protocol::v774::entities::{LpVec3, clientbound::SpawnEntity};
    use mako_world_v774::RegistryLookups;
    use mako_world_v774::entities::{AttributeInstance, EntityStore};

    use super::*;

    #[test]
    fn the_border_colours_follow_the_blocks() {
        assert_eq!([0, 2, 4, 14].map(wall_colour), [BLUE, YELLOW, CYAN, YELLOW]);
        assert_eq!(
            [-16, -8, 4, 8, 16].map(level_colour),
            [BLUE, CYAN, YELLOW, CYAN, BLUE]
        );
    }

    fn entity(metadata: Vec<(u8, EntityDataValue)>) -> Entity {
        let mut store = EntityStore::default();
        store.spawn(&SpawnEntity {
            entity_id: 7,
            uuid: 7,
            kind: 0,
            position: [0.0; 3],
            velocity: LpVec3([0.0; 3]),
            pitch: 0,
            yaw: 0,
            head_yaw: 0,
            data: 0,
        });
        let mut entity = store.get(7).unwrap().clone();
        entity.metadata.extend(metadata);
        entity
    }

    /// Players of the own team, glowing ones, ones in armour and spectators have the flag as well
    /// (`players`, `team`, `mobs` and the same as a spectator).
    #[test]
    fn an_invisible_entity_has_no_box() {
        let flags = |flags| entity(vec![(0, EntityDataValue::Byte(flags))]);
        assert!(box_shown(&entity(vec![]), false));
        assert!(box_shown(&flags(0x40), false));
        assert!(!box_shown(&flags(0x20), false));
        assert!(!box_shown(&flags(0x60), false));
        assert!(!box_shown(&entity(vec![]), true));
    }

    #[test]
    fn only_the_arrow_shows_of_things_without_a_size() {
        let none = None;
        let plain = entity(vec![]);
        for kind in ["text_display", "item_display", "block_display"] {
            assert!(extent(&format!("minecraft:{kind}"), &plain, none, None).is_none());
        }
        let marker = entity(vec![(15, EntityDataValue::Byte(0x10))]);
        assert!(extent("minecraft:armor_stand", &marker, none, None).is_none());
        assert!(extent("minecraft:armor_stand", &plain, none, None).is_some());
    }

    /// `sizes_slime` and `sizes_scale`, oracle run 52181329928.
    #[test]
    fn a_box_is_as_large_as_its_entity() {
        const SCALE: i32 = 25;
        let height = |kind: &str, entity: &Entity| {
            let extent = extent(kind, entity, None, Some(SCALE));
            extent.map_or(0.0, |(low, high)| (high.y - low.y) as f32)
        };
        let slime = |size| entity(vec![(16, EntityDataValue::Int(size))]);
        assert!((height("minecraft:slime", &slime(4)) - 2.08).abs() < 1e-4);
        assert!((height("minecraft:magma_cube", &slime(3)) - 1.56).abs() < 1e-4);
        let puffed = entity(vec![(17, EntityDataValue::Int(0))]);
        assert!((height("minecraft:pufferfish", &puffed) - 0.35).abs() < 1e-4);
        let baby = entity(vec![(16, EntityDataValue::Boolean(true))]);
        assert!((height("minecraft:husk", &baby) - 0.975).abs() < 1e-4);
        let mut large = entity(vec![]);
        large.attributes.insert(
            SCALE,
            AttributeInstance {
                base: 1.5,
                modifiers: Default::default(),
            },
        );
        assert!((height("minecraft:player", &large) - 2.7).abs() < 1e-4);
        assert!((height("minecraft:husk", &large) - 2.925).abs() < 1e-4);
    }

    /// `sneak`, `sizes_scale` and `eyes_*`, oracle runs 52181329928 and 52183482172.
    #[test]
    fn the_eyes_follow_pose_age_and_scale() {
        let near = |ours: f64, real: f64| assert!((ours - real).abs() < 0.003, "{ours} {real}");
        let standing = entity(vec![]);
        near(eyes("minecraft:player", &standing, 1.8), 1.62);
        near(eyes("minecraft:player", &standing, 2.7), 2.43);
        let sneaking = entity(vec![(6, EntityDataValue::Pose(5))]);
        near(eyes("minecraft:player", &sneaking, 1.5), 1.27);
        near(eyes("minecraft:husk", &standing, 1.95), 1.74);
        let baby = entity(vec![(16, EntityDataValue::Boolean(true))]);
        near(eyes("minecraft:husk", &baby, 0.975), 0.93);
        near(eyes("minecraft:cow", &baby, 0.7), 0.665);
        near(eyes("minecraft:villager", &baby, 0.975), 0.81);
        let small = entity(vec![(15, EntityDataValue::Byte(1))]);
        near(eyes("minecraft:armor_stand", &small, 0.9875), 0.9875);
    }

    #[test]
    fn interactions_and_hanging_things_have_their_own_boxes() {
        let sides = vec![
            (8, EntityDataValue::Float(1.0)),
            (9, EntityDataValue::Float(1.5)),
        ];
        let (low, high) = extent("minecraft:interaction", &entity(sides), None, None).unwrap();
        assert_eq!(
            (low, high),
            (DVec3::new(-0.5, 0.0, -0.5), DVec3::new(0.5, 1.5, 0.5))
        );
        let west = entity(vec![(8, EntityDataValue::Direction(4))]);
        let hanging = Hanging::of("minecraft:painting", &RegistryLookups::empty(), &west);
        let (low, high) = extent("minecraft:painting", &west, hanging, None).unwrap();
        assert_eq!(high - low, DVec3::new(0.0625, 1.0, 1.0));
    }
}
