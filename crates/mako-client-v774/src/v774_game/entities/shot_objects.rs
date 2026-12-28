//! Shot and thrown objects with a look of their own: fireballs, wither skulls, wind charges,
//! shulker bullets, llama spit, eyes of ender, firework rockets, evoker fangs and the item of an
//! ominous item spawner. What flies does so between server updates
//! ([`mako_physics_v774::Shot`]).

use std::borrow::Cow;
use std::collections::hash_map::Entry;

use glam::{DVec3, Mat4, Vec3};
use mako_physics_v774::{Aabb, CollisionWorld, Shot, ShotKind};
use mako_protocol::v774::metadata::EntityDataValue;
use mako_render::v774::shot_objects::{self as models, WIND_CELL_SIZE};
use mako_render::v774::{CELL_SIZE, EntityMeshV774, MobQuad, SOLID_ALPHA, fishing, riptide};
use mako_render::{Camera, Frustum};
use mako_world_v774::sizes::{entity_size, eye_fraction};
use mako_world_v774::{Entity, TICK_SECONDS, World};
use rustc_hash::FxHashMap;

use super::dropped::stack_of;
use super::{EntitiesV774Client, EntityScene, item_look};
use crate::v774_game::sheet::Area;
use crate::v774_shot_trails::Trail;

const MAX_CATCH_UP_TICKS: u32 = 10;
/// Half the size of the box that culls an object, the largest being a fireball of 3 blocks.
const CULL: f32 = 2.5;
/// Entity event of evoker fangs that start to bite.
const BITE: i8 = 4;
/// Entity data: a charged wither skull (8), whom a rocket boosts (9), a rocket shot at an angle (10).
const CHARGED_INDEX: u8 = 8;
const BOOSTED_INDEX: u8 = 9;
const ANGLED_INDEX: u8 = 10;
/// A thrown item, a fireball or a wind charge is not drawn in its first ticks while it is this near
/// the eye. The recordings show one at 3.55 blocks and none at 3.45.
const HIDDEN_TICKS: f32 = 2.0;
const HIDDEN_REACH: f32 = 3.5;
/// The tick of a bite that throws the sparks: tick 18 of `fangs`, where the bite began in tick 11.
const BITE_SPARKS: u32 = 8;
/// Ticks between two bursts of an item spawner's stars.
const SPAWNER_BURST: u32 = 5;
/// The most trails kept for a game that does not take them.
const MAX_TRAILS: usize = 256;
/// The display context of an item lying on the ground.
pub const GROUND: u8 = 7;

/// Where a texture lies in its cell, in texels.
#[derive(Clone, Copy)]
struct Place {
    cell: u16,
    at: [u32; 2],
    size: [u32; 2],
}

const SKULL: Place = place(0, [0, 0], models::SKULL_TEX_SIZE);
const BLUE_SKULL: Place = place(0, [64, 0], models::SKULL_TEX_SIZE);
const WIND: Place = place(0, [0, 64], WIND_CELL_SIZE);
const BULLET: Place = place(0, [0, 96], models::SMALL_TEX_SIZE);
const SPIT: Place = place(0, [64, 96], models::SMALL_TEX_SIZE);
const FANGS: Place = place(1, [0, 0], models::SMALL_TEX_SIZE);
const DRAGON_FIREBALL: Place = place(1, [64, 0], models::DRAGON_FIREBALL_TEX_SIZE);
const BOBBER: Place = place(1, [80, 0], fishing::BOBBER_TEX_SIZE);
const SWIRL: Place = place(1, [0, 32], riptide::TEX_SIZE);
pub const CELLS: u16 = 2;

const fn place(cell: u16, at: [u32; 2], size: [u32; 2]) -> Place {
    Place { cell, at, size }
}

/// The first cell of these textures.
pub fn first_cell() -> u16 {
    Area::ShotObjects.start()
}

/// The cells with every texture of these objects, as (cell, size, texels). `load` reads one of a
/// width and height from the player's install; one that is missing stays clear.
pub fn shot_object_cells(
    mut load: impl FnMut(&str, [u32; 2]) -> Option<Vec<u8>>,
) -> Vec<(u16, [u32; 2], Vec<u8>)> {
    let side = CELL_SIZE as usize;
    let mut cells = vec![vec![0; side * side * 4]; usize::from(CELLS)];
    let mut put = |path: &str, place: Place, size: [u32; 2]| {
        let Some(rgba) = load(path, size) else {
            log::warn!("missing entity texture {path}");
            return;
        };
        let row = size[0] as usize * 4;
        for (y, line) in rgba.chunks_exact(row).take(size[1] as usize).enumerate() {
            let start = ((place.at[1] as usize + y) * side + place.at[0] as usize) * 4;
            // The wind lies there twice, side by side.
            for left in (0..place.size[0] as usize * 4).step_by(row) {
                cells[usize::from(place.cell)][start + left..][..row].copy_from_slice(line);
            }
        }
    };
    for (path, place) in [
        (models::SKULL_TEXTURE, SKULL),
        (models::BLUE_SKULL_TEXTURE, BLUE_SKULL),
        (models::BULLET_TEXTURE, BULLET),
        (models::SPIT_TEXTURE, SPIT),
        (models::FANGS_TEXTURE, FANGS),
        (models::DRAGON_FIREBALL_TEXTURE, DRAGON_FIREBALL),
        (fishing::BOBBER_TEXTURE, BOBBER),
        (riptide::TEXTURE, SWIRL),
    ] {
        put(path, place, place.size);
    }
    put(models::WIND_CHARGE_TEXTURE, WIND, models::SMALL_TEX_SIZE);
    (first_cell()..)
        .zip(cells)
        .map(|(cell, rgba)| (cell, [CELL_SIZE; 2], rgba))
        .collect()
}

#[derive(Debug, Clone, Copy)]
enum Object {
    Shot(Shot),
    /// Evoker fangs, with the ticks since their bite started.
    Fangs {
        bite: Option<u32>,
    },
    ItemSpawner,
}

struct Tracked {
    uuid: u128,
    object: Object,
    ticks: u32,
}

/// The objects in the world, by entity id.
#[derive(Default)]
pub struct ShotObjects {
    tracked: FxHashMap<i32, Tracked>,
    accumulator: f64,
    scratch: Vec<Aabb>,
    quads: Vec<MobQuad>,
    /// What the objects left since the game last took the list.
    trails: Vec<Trail>,
}

/// The item an object of type `kind` is drawn as: the one the server names or the default one.
pub fn item<'a>(world: &'a World, entity: &Entity, kind: &str) -> Option<Cow<'a, str>> {
    let default = match kind.strip_prefix("minecraft:").unwrap_or(kind) {
        "fireball" | "small_fireball" => "minecraft:fire_charge",
        "eye_of_ender" => "minecraft:ender_eye",
        "firework_rocket" => "minecraft:firework_rocket",
        "ominous_item_spawner" => "",
        _ => return None,
    };
    if let Some(stack) = stack_of(entity).filter(|stack| !stack.is_empty()) {
        return item_look(world, stack, mako_assets::Place::Ground);
    }
    let id = world.registries.item_id(default)?;
    world.item_name(i32::try_from(id).ok()?).map(Cow::Borrowed)
}

/// What a shot leaves in the tick it just ran. `start` is its place and speed before it.
fn shot_trail(shot: &Shot, was_wet: bool, start: ([f64; 3], [f64; 3]), ticks: u32) -> Trail {
    let first = ticks == 1;
    let spits = shot.kind() == ShotKind::LlamaSpit;
    Trail::Shot {
        kind: shot.kind(),
        from: shot.before(),
        to: shot.position(),
        motion: if spits { start.1 } else { shot.velocity() },
        // An eye looks before its move, what pushes itself after it.
        wet: if shot.kind() == ShotKind::EyeOfEnder {
            shot.is_wet()
        } else {
            was_wet
        },
        first,
    }
}

/// The glider a rocket pushes.
pub fn boosted_by(entity: &Entity) -> Option<i32> {
    match entity.metadata.get(&BOOSTED_INDEX) {
        Some(EntityDataValue::OptionalUnsignedInt(glider)) => *glider,
        _ => None,
    }
}

fn flag(entity: &Entity, index: u8) -> bool {
    matches!(
        entity.metadata.get(&index),
        Some(EntityDataValue::Boolean(true))
    )
}

/// Whether something thrown is still too young and too near to be drawn.
pub fn hidden(position: Vec3, eye: Vec3, age: f32) -> bool {
    age < HIDDEN_TICKS && position.distance_squared(eye) < HIDDEN_REACH * HIDDEN_REACH
}

/// The turn of something that lies parallel to the picture.
pub fn parallel(camera: &Camera) -> Mat4 {
    let (sin, cos) = camera.yaw.sin_cos();
    models::facing(Vec3::new(cos, 0.0, -sin), camera.forward())
}

/// The pose of a thrown item, for its [`GROUND`] display.
pub fn thrown_pose(position: Vec3, camera: &Camera, scale: f32, angled: bool) -> Mat4 {
    models::shot_item_pose(position, parallel(camera), scale, angled)
}

/// Puts the quads' texture places into `place` and draws them from its cell.
fn push(
    quads: &mut [MobQuad],
    place: Place,
    brightness: f32,
    alpha: f32,
    mesh: &mut EntityMeshV774,
) {
    let side = CELL_SIZE as f32;
    for corner in quads.iter_mut().flat_map(|quad| &mut quad.uvs) {
        *corner = [0, 1].map(|i| (place.at[i] as f32 + corner[i] * place.size[i] as f32) / side);
    }
    mesh.push_alpha(
        quads,
        false,
        first_cell() + place.cell,
        [CELL_SIZE; 2],
        brightness,
        false,
        [1.0; 3],
        alpha,
    );
}

pub fn push_bobber(quads: &mut [MobQuad], brightness: f32, mesh: &mut EntityMeshV774) {
    push(quads, BOBBER, brightness, 1.0, mesh);
}

pub fn push_swirl(quads: &mut [MobQuad], brightness: f32, mesh: &mut EntityMeshV774) {
    push(quads, SWIRL, brightness, 1.0, mesh);
}

/// A fishing line is plain black in any light.
pub fn push_line(quads: &[MobQuad], mesh: &mut EntityMeshV774) {
    let black = [0.0, 0.0, 0.0, SOLID_ALPHA];
    mesh.push_flat(quads, first_cell(), [CELL_SIZE; 2], black);
}

impl ShotObjects {
    pub fn clear(&mut self) {
        self.tracked.clear();
        self.accumulator = 0.0;
    }

    pub fn event(&mut self, world: &World, id: i32, status: i8) {
        self.track(world);
        if status == BITE
            && let Some(tracked) = self.tracked.get_mut(&id)
            && let Object::Fangs { bite } = &mut tracked.object
        {
            *bite = Some(0);
        }
    }

    fn track(&mut self, world: &World) {
        self.tracked.retain(|id, tracked| {
            world
                .entities
                .get(*id)
                .is_some_and(|e| e.uuid == tracked.uuid)
        });
        for entity in world.entities.iter() {
            let Entry::Vacant(place) = self.tracked.entry(entity.id) else {
                continue;
            };
            let Some(name) = world.entity_name(entity.id) else {
                continue;
            };
            let object = if let Some(kind) = ShotKind::of_entity(name) {
                Object::Shot(Shot::new(kind, entity))
            } else {
                match name {
                    "minecraft:evoker_fangs" => Object::Fangs { bite: None },
                    "minecraft:ominous_item_spawner" => Object::ItemSpawner,
                    _ => continue,
                }
            };
            place.insert(Tracked {
                uuid: entity.uuid,
                object,
                ticks: 0,
            });
        }
    }

    /// Runs the whole ticks in `dt` (seconds).
    pub fn advance(&mut self, dt: f32, world: &World, blocks: &impl CollisionWorld) {
        self.track(world);
        self.accumulator += f64::from(dt.max(0.0));
        let mut ticks = 0;
        while self.accumulator >= TICK_SECONDS {
            self.accumulator -= TICK_SECONDS;
            ticks += 1;
            if ticks > MAX_CATCH_UP_TICKS {
                self.accumulator = 0.0;
                break;
            }
            for (id, tracked) in &mut self.tracked {
                let Some(entity) = world.entities.get(*id) else {
                    continue;
                };
                tracked.ticks = tracked.ticks.saturating_add(1);
                let trail =
                    match &mut tracked.object {
                        Object::Shot(shot) => {
                            let was_wet = shot.is_wet();
                            let spit = (shot.position(), shot.velocity());
                            shot.tick(entity, blocks, &mut self.scratch);
                            // What boosts a player leaves its sparks at the player.
                            boosted_by(entity)
                                .is_none()
                                .then(|| shot_trail(shot, was_wet, spit, tracked.ticks))
                        }
                        Object::Fangs { bite } => {
                            *bite = bite.map(|ticks| ticks.saturating_add(1));
                            (*bite == Some(BITE_SPARKS)).then_some(Trail::Bite {
                                at: entity.position,
                            })
                        }
                        Object::ItemSpawner => tracked
                            .ticks
                            .is_multiple_of(SPAWNER_BURST)
                            .then_some(Trail::ItemSpawner {
                                at: entity.position,
                            }),
                    };
                if self.trails.len() < MAX_TRAILS {
                    self.trails.extend(trail);
                }
            }
        }
    }

    pub fn drain_trails(&mut self) -> std::vec::Drain<'_, Trail> {
        self.trails.drain(..)
    }

    fn partial(&self) -> f32 {
        super::partial_tick(self.accumulator)
    }

    /// Where a flying object is this frame.
    pub fn place(&self, id: i32) -> Option<[f64; 3]> {
        match self.get(id)?.0 {
            Object::Shot(shot) => Some(shot.sample(self.partial()).position),
            _ => None,
        }
    }

    fn get(&self, id: i32) -> Option<(Object, f32)> {
        let tracked = self.tracked.get(&id)?;
        Some((tracked.object, tracked.ticks as f32 + self.partial()))
    }

    fn push(&mut self, place: Place, brightness: f32, alpha: f32, mesh: &mut EntityMeshV774) {
        push(&mut self.quads, place, brightness, alpha, mesh);
    }
}

impl EntitiesV774Client {
    /// Draws the entity if it is one of these objects; `false` if it is not.
    pub(super) fn draw_shot_object(
        &mut self,
        scene: &EntityScene<'_>,
        entity: &Entity,
        name: &str,
        frustum: &Frustum,
        max_distance: f32,
        mesh: &mut EntityMeshV774,
    ) -> bool {
        let Some((object, age)) = self.shot_objects.get(entity.id) else {
            return false;
        };
        let camera = scene.camera;
        let partial = self.shot_objects.partial();
        let (absolute, yaw, pitch) = match object {
            Object::Shot(shot) => {
                let pose = shot.sample(partial);
                (pose.position, pose.yaw, pose.pitch)
            }
            _ => (entity.position, entity.yaw, entity.pitch),
        };
        let absolute = DVec3::from_array(absolute);
        let position = (absolute - camera.render_origin().as_dvec3()).as_vec3();
        let eye = camera.eye_offset();
        if entity.is_invisible()
            || position.distance_squared(eye) > max_distance * max_distance
            || !frustum.intersects_aabb(position - Vec3::splat(CULL), position + Vec3::splat(CULL))
        {
            return true;
        }
        let glows = matches!(
            object,
            Object::Shot(shot) if !matches!(
                shot.kind(),
                ShotKind::WindCharge | ShotKind::LlamaSpit | ShotKind::Rocket
            )
        );
        let (brightness, tint) = if matches!(object, Object::ItemSpawner) {
            self.light_levels(15, 15)
        } else {
            let height = entity_size(name).map_or(0.0, |size| size.height);
            let cell = absolute + DVec3::Y * f64::from(height * eye_fraction(name));
            let [x, y, z] = cell.to_array().map(|v| v.floor() as i32);
            let sky = scene.world.sky_light(x, y, z).unwrap_or(15);
            let block = scene.world.block_light(x, y, z).unwrap_or(0);
            self.light_levels(sky, if glows { 15 } else { block })
        };
        mesh.set_light_tint(Some(tint));
        let own = &mut self.shot_objects;
        match object {
            Object::Fangs { bite } => {
                if let Some(ticks) = bite.filter(|ticks| *ticks > 0) {
                    models::fangs_quads(position, yaw, ticks as f32 + partial, &mut own.quads);
                    models::face_all(&mut own.quads, eye);
                    own.push(FANGS, brightness, 1.0, mesh);
                }
            }
            Object::ItemSpawner => {
                let pose = models::spawner_item_pose(position, age);
                self.draw_shot_item(scene.world, entity, name, pose, brightness, mesh);
            }
            Object::Shot(shot) => match shot.kind() {
                ShotKind::DragonFireball => {
                    models::dragon_fireball_quads(position, parallel(camera), &mut own.quads);
                    own.push(DRAGON_FIREBALL, brightness, 1.0, mesh);
                }
                ShotKind::WitherSkull => {
                    models::skull_quads(position, yaw, pitch, &mut own.quads);
                    let place = if flag(entity, CHARGED_INDEX) {
                        BLUE_SKULL
                    } else {
                        SKULL
                    };
                    own.push(place, brightness, 1.0, mesh);
                }
                ShotKind::WindCharge => {
                    if !hidden(position, eye, age) {
                        models::wind_charge_quads(position, eye, age, &mut own.quads);
                        own.push(WIND, brightness, 1.0, mesh);
                    }
                }
                ShotKind::ShulkerBullet => {
                    for (halo, alpha) in [(false, 1.0), (true, models::HALO_ALPHA)] {
                        models::bullet_quads(position, yaw, pitch, age, halo, &mut own.quads);
                        models::face_all(&mut own.quads, eye);
                        own.push(BULLET, brightness, alpha, mesh);
                    }
                }
                ShotKind::LlamaSpit => {
                    models::spit_quads(position, yaw, pitch, &mut own.quads);
                    own.push(SPIT, brightness, 1.0, mesh);
                }
                ShotKind::Rocket => {
                    if boosted_by(entity).is_none() {
                        let angled = flag(entity, ANGLED_INDEX);
                        let pose = thrown_pose(position, camera, 1.0, angled);
                        self.draw_shot_item(scene.world, entity, name, pose, brightness, mesh);
                    }
                }
                ShotKind::Fireball | ShotKind::SmallFireball | ShotKind::EyeOfEnder => {
                    if !hidden(position, eye, age) {
                        let scale = match shot.kind() {
                            ShotKind::Fireball => models::FIREBALL_SCALE,
                            ShotKind::SmallFireball => models::SMALL_FIREBALL_SCALE,
                            _ => 1.0,
                        };
                        let pose = thrown_pose(position, camera, scale, false);
                        self.draw_shot_item(scene.world, entity, name, pose, brightness, mesh);
                    }
                }
            },
        }
        mesh.set_light_tint(None);
        // They burn from their second tick on, in water too and whatever the server says.
        if let Object::Shot(shot) = object
            && matches!(shot.kind(), ShotKind::Fireball | ShotKind::SmallFireball)
            && age >= 1.0
            && self.flames
            && !hidden(position, eye, age)
        {
            self.push_flames(name, entity, position, camera, mesh);
        }
        true
    }

    fn draw_shot_item(
        &mut self,
        world: &World,
        entity: &Entity,
        name: &str,
        pose: Mat4,
        brightness: f32,
        mesh: &mut EntityMeshV774,
    ) {
        if let Some(item) = item(world, entity, name) {
            self.dropped
                .draw_display_item(&item, GROUND, pose, brightness, mesh);
            if stack_of(entity).is_some_and(|s| crate::v774_hud::glints(s, &world.registries)) {
                self.dropped.draw_glint(mesh);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cells_are_free_and_hold_every_texture() {
        assert!(first_cell() > super::super::beam_slot());
        let cells = shot_object_cells(|_, [w, h]| Some(vec![255; (w * h * 4) as usize]));
        assert_eq!(cells.len(), usize::from(CELLS));
        let texels = |place: Place| {
            let rgba = &cells[usize::from(place.cell)].2;
            let [x, y] = place.at;
            let [w, h] = place.size;
            let filled = |x: u32, y: u32| rgba[((y * CELL_SIZE + x) * 4) as usize] == 255;
            (y..y + h).all(|y| (x..x + w).all(|x| filled(x, y)))
        };
        let places = [
            SKULL,
            BLUE_SKULL,
            WIND,
            BULLET,
            SPIT,
            FANGS,
            DRAGON_FIREBALL,
            BOBBER,
            SWIRL,
        ];
        assert!(places.into_iter().all(texels));
        let area: u32 = places.iter().map(|p| p.size[0] * p.size[1]).sum();
        let white = cells.iter().flat_map(|c| c.2.as_chunks::<4>().0);
        assert_eq!(white.filter(|t| t[0] == 255).count(), area as usize);
        assert_eq!(shot_object_cells(|_, _| None).len(), usize::from(CELLS));
    }

    #[test]
    fn only_a_young_object_near_the_eye_is_hidden() {
        let eye = Vec3::new(0.0, 1.62, 0.0);
        assert!(hidden(eye + Vec3::Z * 3.45, eye, 1.9));
        assert!(!hidden(eye + Vec3::Z * 3.55, eye, 0.5));
        assert!(!hidden(eye + Vec3::Z, eye, 2.0));
    }
}
