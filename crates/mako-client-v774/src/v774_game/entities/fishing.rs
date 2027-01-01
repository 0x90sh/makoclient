//! Fishing bobbers and their lines, of the local player and of others.

use std::collections::hash_map::Entry;

use glam::{DVec3, Vec3};
use mako_physics_v774::bobber::{Bobber, hooked};
use mako_physics_v774::pose::{Pose, remote_pose};
use mako_physics_v774::{Aabb, CollisionWorld};
use mako_protocol::v774::metadata::EntityDataValue;
use mako_render::v774::fishing::{self, LineView};
use mako_render::v774::{EntityMeshV774, MobQuad};
use mako_render::{Camera, Frustum};
use mako_world_v774::sizes::entity_size;
use mako_world_v774::{Entity, TICK_SECONDS, World};
use rustc_hash::FxHashMap;

use super::dropped::MAIN_HAND;
use super::shot_objects::{self, parallel};
use super::{AVATAR_MAIN_HAND, EntitiesV774Client, EntityScene};

pub const BOBBER: &str = "minecraft:fishing_bobber";
const ROD: &str = "minecraft:fishing_rod";
/// The rod without its bobber, as `items/fishing_rod.json` shows it while the line is out.
pub const CAST_ROD: &str = "minecraft:fishing_rod_cast";
const MAX_CATCH_UP_TICKS: u32 = 10;
/// A line reaches from its bobber to the angler: both ends are inside the box that culls them, this
/// much larger.
const CULL: f32 = 2.5;
/// The height of a bobber's eye, where it takes its light from.
const EYE: f32 = 0.2125;
/// How high on its catch a bobber hangs, as a part of its height.
const HOOK_HEIGHT: f64 = 0.8;

/// What the local player's line needs from the game.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Angler {
    /// Size of the picture in pixels.
    pub size: [f32; 2],
    /// The rod is on the left of the picture.
    pub left: bool,
    /// How far the swing of the hand with the rod is, 0 to 1.
    pub swing: f32,
}

impl Default for Angler {
    fn default() -> Self {
        Self {
            size: [1.0; 2],
            left: false,
            swing: 0.0,
        }
    }
}

#[derive(Default)]
pub struct Bobbers {
    tracked: FxHashMap<i32, (u128, Bobber)>,
    pub angler: Angler,
    accumulator: f64,
    scratch: Vec<Aabb>,
    quads: Vec<MobQuad>,
}

impl Bobbers {
    pub fn clear(&mut self) {
        self.tracked.clear();
        self.accumulator = 0.0;
    }

    /// Runs the whole ticks in `dt` (seconds).
    pub fn advance(&mut self, dt: f32, world: &World, blocks: &impl CollisionWorld) {
        self.tracked
            .retain(|id, (uuid, _)| world.entities.get(*id).is_some_and(|e| e.uuid == *uuid));
        for entity in world.entities.iter() {
            if let Entry::Vacant(place) = self.tracked.entry(entity.id)
                && world.entity_name(entity.id) == Some(BOBBER)
            {
                place.insert((entity.uuid, Bobber::new(entity)));
            }
        }
        self.accumulator += f64::from(dt.max(0.0));
        let mut ticks = 0;
        while self.accumulator >= TICK_SECONDS {
            self.accumulator -= TICK_SECONDS;
            ticks += 1;
            if ticks > MAX_CATCH_UP_TICKS {
                self.accumulator = 0.0;
                break;
            }
            for (id, (_, bobber)) in &mut self.tracked {
                if let Some(entity) = world.entities.get(*id) {
                    bobber.tick(entity, blocks, &mut self.scratch);
                }
            }
        }
    }
}

/// Whether the player holds the rod on the left: the other hand than the main one counts when the
/// main one holds something else.
pub fn rod_on_left(main_hand: Option<&str>, left_handed: bool) -> bool {
    (main_hand == Some(ROD)) == left_handed
}

fn is_left_handed(entity: &Entity) -> bool {
    matches!(
        entity.metadata.get(&AVATAR_MAIN_HAND),
        Some(EntityDataValue::HumanoidArm(0))
    )
}

impl EntitiesV774Client {
    /// Whether the fishing line of `id` is out.
    pub fn has_cast(&self, id: i32) -> bool {
        let mut bobbers = self.bobbers.tracked.values();
        bobbers.any(|(_, bobber)| bobber.owner() == id)
    }

    /// Which of `items`, in the main and the off hand of the player `id`, is a rod whose line is out.
    pub fn cast_rods(&self, id: i32, items: [Option<&str>; 2]) -> [bool; 2] {
        let [main, off] = items.map(|item| item == Some(ROD));
        let cast = (main || off) && self.has_cast(id);
        [cast && main, cast && !main]
    }

    /// The models in the main and the off hand of the player `id`: a rod whose line is out has lost
    /// its bobber.
    pub fn rod_models<'a>(&self, id: i32, hands: [Option<&'a str>; 2]) -> [Option<&'a str>; 2] {
        if !self.has_cast(id) {
            return hands;
        }
        match hands {
            [Some(ROD), off] => [Some(CAST_ROD), off],
            [main, Some(ROD)] => [main, Some(CAST_ROD)],
            _ => hands,
        }
    }

    pub fn set_angler(&mut self, angler: Angler) {
        self.bobbers.angler = angler;
    }

    /// The end of the line of `owner`, relative to the render origin.
    fn line_end(&self, scene: &EntityScene<'_>, owner: i32, view: &LineView) -> Option<Vec3> {
        let angler = self.bobbers.angler;
        let own = owner == scene.local_id;
        if own && !self.own.shown {
            let side = if angler.left { -1.0 } else { 1.0 };
            return Some(fishing::own_line_end(view, side, angler.swing));
        }
        let (entity, pose) = if own {
            (
                self.own.store.get(self.own.id)?,
                self.own.motions.sample(self.own.id)?,
            )
        } else {
            (
                scene.world.entities.get(owner)?,
                self.motions.sample(owner)?,
            )
        };
        let main = entity
            .equipment
            .get(&MAIN_HAND)
            .and_then(|stack| scene.world.item_name(stack.item_id));
        let side = if rod_on_left(main, is_left_handed(entity)) {
            -1.0
        } else {
            1.0
        };
        let origin = scene.camera.render_origin().as_dvec3();
        let feet = (DVec3::from_array(pose.position) - origin).as_vec3();
        let sneaking = remote_pose(entity) == Pose::Crouching;
        Some(fishing::seen_line_end(feet, pose.body_yaw, side, sneaking))
    }

    /// Draws the entity if it is a bobber; `false` if it is not.
    pub(super) fn draw_bobber(
        &mut self,
        scene: &EntityScene<'_>,
        entity: &Entity,
        frustum: &Frustum,
        max_distance: f32,
        mesh: &mut EntityMeshV774,
    ) -> bool {
        let Some((_, bobber)) = self.bobbers.tracked.get(&entity.id) else {
            return false;
        };
        let world = scene.world;
        let camera = scene.camera;
        let mut absolute =
            DVec3::from_array(bobber.sample(super::partial_tick(self.bobbers.accumulator)));
        if let Some(id) = hooked(entity)
            && let Some(name) = world.entity_name(id)
            && let Some(pose) = self.motions.sample(id)
        {
            let height = entity_size(name).map_or(0.0, |size| f64::from(size.height));
            absolute = DVec3::from_array(pose.position) + DVec3::Y * (height * HOOK_HEIGHT);
        }
        let position = (absolute - camera.render_origin().as_dvec3()).as_vec3();
        let eye = camera.eye_offset();
        let view = line_view(camera, self.bobbers.angler.size);
        let end = self.line_end(scene, entity.data, &view);
        let far = end.unwrap_or(position);
        let reach = Vec3::splat(CULL);
        if position.distance_squared(eye) > max_distance * max_distance
            || !frustum.intersects_aabb(position.min(far) - reach, position.max(far) + reach)
        {
            return true;
        }
        let (brightness, tint) = self.light_at(world, absolute.as_vec3(), EYE);
        mesh.set_light_tint(Some(tint));
        let quads = &mut self.bobbers.quads;
        fishing::bobber_quads(position, parallel(camera), quads);
        shot_objects::push_bobber(quads, brightness, mesh);
        mesh.set_light_tint(None);
        if let Some(end) = end {
            fishing::fishing_line_quads(position, end, &view, quads);
            shot_objects::push_line(quads, mesh);
        }
        true
    }
}

fn line_view(camera: &Camera, size: [f32; 2]) -> LineView {
    let (sin, cos) = camera.yaw.sin_cos();
    let forward = camera.forward();
    let right = Vec3::new(cos, 0.0, -sin);
    LineView {
        eye: camera.eye_offset(),
        right,
        up: right.cross(forward),
        forward,
        fov: camera.fov_y.to_degrees(),
        size,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rod_is_in_the_main_hand_or_else_in_the_other() {
        assert!(!rod_on_left(Some(ROD), false));
        assert!(rod_on_left(Some(ROD), true));
        assert!(rod_on_left(Some("minecraft:stone"), false));
        assert!(!rod_on_left(None, true));
    }
}
