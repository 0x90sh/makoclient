//! What F3+B and F3+G draw into the world.

use glam::{DVec3, IVec3, Vec3};
use mako_render::{boxes::Boxes, rgba};
use mako_world_v774::World;
use mako_world_v774::sizes::entity_size;

use crate::chunk_borders::ChunkBorders;
use crate::v774_server_hud::entity_height;

const YELLOW: u32 = 0xffff00ff;
const RED: u32 = 0xff0000ff;
/// How far the line along an entity's look reaches.
const LOOK_REACH: f32 = 2.0;

const BORDERS: ChunkBorders = ChunkBorders {
    color: YELLOW,
    grid: true,
    nearby: Some((1, RED)),
};

fn colour(rgba_value: u32) -> mako_render::Color {
    rgba(rgba_value >> 8, (rgba_value & 0xff) as f32 / 255.0)
}

/// `feet` is the player's position; `floor` and `ceiling` bound the dimension.
pub fn chunk_borders(boxes: &mut Boxes, feet: [f64; 3], floor: i32, ceiling: i32) {
    let shift = boxes.origin().as_vec3();
    BORDERS.lines_between(feet, floor, ceiling, |a, b, rgba_value| {
        boxes.line(a - shift, b - shift, colour(rgba_value));
    });
}

/// A white box around every entity but `own`, with a blue line along its look.
pub fn hitboxes(boxes: &mut Boxes, world: &World, own: i32) {
    let origin = boxes.origin().as_dvec3();
    for entity in world.entities.iter().filter(|entity| entity.id != own) {
        let Some(kind) = world.entity_name(entity.id) else {
            continue;
        };
        let width = entity_size(kind).map_or(0.6, |size| f64::from(size.width));
        let height = entity_height(kind, entity);
        let feet = DVec3::from_array(entity.position) - origin;
        let half = DVec3::new(width / 2.0, 0.0, width / 2.0);
        boxes.wire(
            (feet - half).as_vec3(),
            (feet + half + DVec3::Y * height).as_vec3(),
            colour(0xffffffff),
        );
        let eye = (feet + DVec3::Y * height * 0.85).as_vec3();
        let (yaw, pitch) = (entity.head_yaw.to_radians(), entity.pitch.to_radians());
        let look = Vec3::new(
            -yaw.sin() * pitch.cos(),
            -pitch.sin(),
            yaw.cos() * pitch.cos(),
        );
        for step in 0..8 {
            let at = |n: i32| eye + look * (LOOK_REACH * n as f32 / 8.0);
            boxes.line(at(step), at(step + 1), colour(0x0000ffff));
        }
    }
}

/// The origin the lines are built from, in whole blocks.
pub fn begin(boxes: &mut Boxes, origin: IVec3) {
    boxes.clear();
    boxes.set_origin(origin);
}
