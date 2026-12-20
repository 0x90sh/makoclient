use glam::Vec3;
use mako_physics::{
    Aabb, Pick, Target as AttackTarget, dragon_parts, entity_box, eye_medium, outline_box, pick,
};
use mako_world::{Entities, EntityKind, Medium, World};

pub const PLAYER_WIDTH: f32 = 0.6;
pub const PLAYER_HEIGHT: f32 = 1.8;
pub const PLAYER_BORDER: f32 = 0.1;

pub fn block_outline(
    world: &World,
    eye: [f64; 3],
    rotation: (f32, f32),
    creative: bool,
    vehicle: Option<i32>,
    scratch: &mut Vec<Aabb>,
) -> Option<(Vec3, Vec3)> {
    block_outline_where(world, eye, rotation, creative, vehicle, scratch, |_| true)
}

pub fn block_outline_where(
    world: &World,
    eye: [f64; 3],
    (yaw, pitch): (f32, f32),
    creative: bool,
    vehicle: Option<i32>,
    scratch: &mut Vec<Aabb>,
    shown: impl Fn(u16) -> bool,
) -> Option<(Vec3, Vec3)> {
    if eye_medium(world, eye) == Medium::Water {
        return None;
    }
    let picked = pick(
        world,
        eye,
        yaw,
        pitch,
        creative,
        attack_targets(&world.entities, vehicle),
        scratch,
    );
    let Pick::Block { block, .. } = picked else {
        return None;
    };
    if !shown(world.block(block[0], block[1], block[2]).id()) {
        return None;
    }
    let b = outline_box(world, block, scratch)?;
    Some((
        Vec3::new(b.min_x as f32, b.min_y as f32, b.min_z as f32),
        Vec3::new(b.max_x as f32, b.max_y as f32, b.max_z as f32),
    ))
}

pub fn crosshair_over_entity(
    world: &World,
    eye: [f64; 3],
    (yaw, pitch): (f32, f32),
    creative: bool,
    vehicle: Option<i32>,
    scratch: &mut Vec<Aabb>,
) -> bool {
    matches!(
        pick(
            world,
            eye,
            yaw,
            pitch,
            creative,
            attack_targets(&world.entities, vehicle),
            scratch,
        ),
        Pick::Entity { .. }
    )
}

pub fn attack_targets(
    entities: &Entities,
    vehicle: Option<i32>,
) -> impl Iterator<Item = AttackTarget> + '_ {
    let plain = entities.iter().filter_map(move |(id, entity)| {
        let (width, height, border, player) = match entity.kind {
            EntityKind::Player { .. } => (PLAYER_WIDTH, PLAYER_HEIGHT, PLAYER_BORDER, true),
            _ => {
                let size = entity.target_size()?;
                (size.width, size.height, size.border, false)
            }
        };
        let (origin, bb) = match entity.hanging_box() {
            Some(hanging) => {
                let [a, b, c, d, e, f] = hanging.bounds;
                (hanging.center, Aabb::new(a, b, c, d, e, f))
            }
            None => {
                let (x, y, z) = entity.smoothed_position();
                ([x, y, z], entity_box(x, y, z, width, height))
            }
        };
        Some(AttackTarget {
            id: *id,
            origin,
            bb,
            border,
            player,
            vehicle: vehicle == Some(*id),
        })
    });
    let parts = entities.iter().flat_map(|(id, entity)| {
        entities
            .dragon_trail(*id)
            .map(|trail| dragon_parts(*id, entity, trail))
            .into_iter()
            .flatten()
            .map(|part| AttackTarget {
                id: part.id,
                origin: part.origin,
                bb: part.bb,
                border: part.border,
                player: false,
                vehicle: false,
            })
    });
    plain.chain(parts)
}
