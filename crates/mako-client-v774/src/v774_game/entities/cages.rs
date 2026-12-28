//! The mob that turns in the cage of a spawner or a trial spawner.
//!
//! Its size, place and turning are the recorded model matrices of `1.21.11-shots-spawner-mob`
//! (oracle run 52200714720).

use glam::{DVec3, Mat4, Vec3};
use mako_protocol::v774::entities::LpVec3;
use mako_protocol::v774::entities::clientbound::{RemoveEntities, SpawnEntity};
use mako_protocol::v774::metadata::clientbound::SetEntityData;
use mako_protocol::v774::metadata::{EntityDataEntry, EntityDataValue};
use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::slot::Slot;
use mako_protocol::v774::slot::clientbound::SetEquipment;
use mako_render::v774::EntityMeshV774;
use mako_world_v774::sizes::{baby_hitbox_scale, baby_metadata_index, entity_size};
use mako_world_v774::{BlockRegistry, Entity, EntityPose, EntityStore, RegistryLookups, World};
use rustc_hash::FxHashMap;

use super::kinds::{Kind, Role};
use super::{EntitiesV774Client, EntityScene};
use crate::v774_game::near::{self, NearBlocks};

/// Edge of the space a mob is shrunk into when it is larger than a block.
const ROOM: f32 = 0.53125;
/// How high over the bottom of the block its feet are, and how far it leans back.
const LIFT: f32 = 0.2;
const LEAN: f32 = -30.0;
/// Within this many blocks of a player a spawner turns, unless it says otherwise.
const PLAYER_RANGE: f64 = 16.0;
/// Degrees a trial spawner turns in a tick while it waits. One that spawns turns like a spawner
/// (`1.21.11-shots-spawner-trial`, oracle run 52207638701).
const TRIAL_WAITS: f32 = 10.0;
/// The states of a trial spawner in which it shows its mob.
const WAITS: &str = "waiting_for_players";
const SPAWNS: &str = "active";
/// The Block Event with which a spawner starts to count again.
const STARTS_AGAIN: u8 = 1;
/// The bits of a cage's mob in the numbers of entities, where no server's lie.
const FIRST_ID: i32 = i32::MIN;

/// Degrees a spawner turns in a tick with `delay` ticks to go: a turn in 720 ticks at 20000, in
/// seven just before it spawns.
fn turn_in_a_tick(delay: i32) -> f32 {
    10_000.0 / (delay.max(0) as f32 + 200.0)
}

struct Cage {
    /// The number of its mob in the store, `None` for an empty cage.
    mob: Option<i32>,
    name: String,
    kind: Kind,
    /// What the server said stands in it.
    shown: Option<Nbt>,
    /// The ticks to the next spawn as the server sent them, and as counted down since.
    sent: Option<i32>,
    delay: i32,
    shortest: i32,
    range: f64,
    /// The turn in degrees now and a tick ago.
    turn: [f32; 2],
    seen: u32,
}

/// What drawing the mob of a cage needs to know of the world around it.
pub(super) struct InCage {
    /// The sky and block light of the spawner's block.
    pub light: [u8; 2],
    /// The camera's eye, seen from the mob as it stands before it is put into the cage.
    pub eye: Vec3,
}

impl Cage {
    fn new() -> Self {
        Self {
            mob: None,
            name: String::new(),
            kind: Kind::of(""),
            shown: None,
            sent: None,
            delay: 0,
            shortest: 0,
            range: PLAYER_RANGE,
            turn: [0.0; 2],
            seen: 0,
        }
    }

    /// One tick less to the next mob; how far the cage turns in it.
    fn count_down(&mut self) -> f32 {
        self.delay = self.delay.saturating_sub(1).max(0);
        turn_in_a_tick(self.delay)
    }

    fn turn_by(&mut self, step: f32) {
        self.turn = [self.turn[1], self.turn[1] + step];
        if self.turn[0] >= 360.0 {
            self.turn = self.turn.map(|turn| turn - 360.0);
        }
    }

    /// The turn in degrees `partial` of a tick after the last one.
    fn turn_at(&self, partial: f32) -> f32 {
        self.turn[0] + (self.turn[1] - self.turn[0]) * partial
    }
}

#[derive(Default)]
pub struct Cages {
    cages: FxHashMap<[i32; 3], Cage>,
    /// The mobs, for whoever loads what mobs need.
    pub mobs: EntityStore,
    next: i32,
    tick: u32,
}

impl Cages {
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn on_event(&mut self, at: [i32; 3], event: u8) {
        if event == STARTS_AGAIN
            && let Some(cage) = self.cages.get_mut(&at)
        {
            cage.delay = cage.shortest;
        }
    }

    /// One client tick at the world age `now`, with the player at `player`.
    pub fn tick(
        &mut self,
        world: &World,
        registry: &BlockRegistry,
        near: &NearBlocks,
        player: [f64; 3],
        now: i64,
    ) {
        self.tick = self.tick.wrapping_add(1);
        for (at, state) in near.of(near::Kind::Cage) {
            let data = world
                .block_entity(at[0], at[1], at[2])
                .and_then(|entry| entry.data.as_ref());
            let trial = registry.property(state, "trial_spawner_state");
            // Nothing stands in a trial spawner that is done.
            let empty = trial.is_some_and(|state| !matches!(state, WAITS | SPAWNS));
            let shown = data
                .filter(|_| !empty)
                .and_then(|data| {
                    data.get(if trial.is_some() {
                        "spawn_data"
                    } else {
                        "SpawnData"
                    })
                })
                .and_then(|spawn| spawn.get("entity"));
            let cage = self.cages.entry(at).or_insert_with(Cage::new);
            cage.seen = self.tick;
            if cage.shown.as_ref() != shown {
                cage.shown = shown.cloned();
                if let Some(old) = cage.mob.take() {
                    forget(&mut self.mobs, old);
                }
                if let Some(name) = shown.and_then(|entity| entity.get("id")?.as_str()) {
                    let middle = at.map(|v| f64::from(v) + 0.5);
                    let id = FIRST_ID + self.next;
                    self.next = (self.next + 1) % (1 << 20);
                    let name = full_name(name);
                    if spawn(&mut self.mobs, id, &name, middle, shown, &world.registries) {
                        cage.mob = Some(id);
                        cage.kind = Kind::of(&name);
                        cage.name = name;
                    }
                }
            }
            let number = |key: &str| data.and_then(|data| whole(data.get(key)?));
            let sent = number("Delay");
            if cage.sent != sent {
                cage.sent = sent;
                cage.delay = sent.unwrap_or(0);
                cage.shortest = number("MinSpawnDelay").unwrap_or(200);
                cage.range = number("RequiredPlayerRange").map_or(PLAYER_RANGE, f64::from);
            }
            let step = match trial {
                Some(WAITS) => TRIAL_WAITS,
                Some(SPAWNS) => {
                    let next = match data.and_then(|data| data.get("next_mob_spawns_at")) {
                        Some(Nbt::Long(next)) => next.saturating_sub(now),
                        _ => 0,
                    };
                    turn_in_a_tick(next.clamp(0, i64::from(i32::MAX)) as i32)
                }
                Some(_) => 0.0,
                None if near::distance_squared(at, player) > cage.range * cage.range => 0.0,
                None => cage.count_down(),
            };
            cage.turn_by(step);
        }
        let (tick, mobs) = (self.tick, &mut self.mobs);
        self.cages.retain(|_, cage| {
            let stays = cage.seen == tick;
            if let (false, Some(mob)) = (stays, cage.mob) {
                forget(mobs, mob);
            }
            stays
        });
    }
}

fn forget(mobs: &mut EntityStore, id: i32) {
    mobs.remove(&RemoveEntities {
        entity_ids: vec![id],
    });
}

fn full_name(name: &str) -> String {
    if name.contains(':') {
        name.to_string()
    } else {
        format!("minecraft:{name}")
    }
}

fn whole(value: &Nbt) -> Option<i32> {
    match value {
        Nbt::Byte(v) => Some(i32::from(*v)),
        Nbt::Short(v) => Some(i32::from(*v)),
        Nbt::Int(v) => Some(*v),
        _ => None,
    }
}

/// Puts the mob the data describe into `mobs`; false for a kind the registry does not know.
fn spawn(
    mobs: &mut EntityStore,
    id: i32,
    name: &str,
    position: [f64; 3],
    data: Option<&Nbt>,
    registries: &RegistryLookups,
) -> bool {
    let Some(kind) = registries.id("minecraft:entity_type", name) else {
        return false;
    };
    mobs.spawn(&SpawnEntity {
        entity_id: id,
        uuid: id as u32 as u128,
        kind: kind as i32,
        position,
        velocity: LpVec3([0.0; 3]),
        pitch: 0,
        yaw: 0,
        head_yaw: 0,
        data: 0,
    });
    // Without ground under it a chicken would flap its wings.
    if let Some(mob) = mobs.get_mut(id) {
        mob.on_ground = true;
    }
    let mut entries = data.map_or_else(Vec::new, |data| entity_data(name, data));
    if let (true, Some(item)) = (
        name == "minecraft:item",
        data.and_then(|data| stack(data.get("Item")?, registries)),
    ) {
        let value = EntityDataValue::ItemStack(Box::new(item));
        entries.push(EntityDataEntry { index: 8, value });
    }
    mobs.apply_metadata(&SetEntityData {
        entity_id: id,
        entries,
    });
    let worn = data.and_then(|data| data.get("equipment"));
    let slots = ["mainhand", "offhand", "feet", "legs", "chest", "head"]
        .into_iter()
        .zip(0..)
        .filter_map(|(place, slot)| Some((slot, stack(worn?.get(place)?, registries)?)))
        .collect();
    mobs.apply_equipment(&SetEquipment {
        entity_id: id,
        slots,
    });
    true
}

/// The entity data of what changes how a mob looks most: its age, its size and its colour.
fn entity_data(name: &str, data: &Nbt) -> Vec<EntityDataEntry> {
    let number = |key: &str| whole(data.get(key)?);
    let mut entries = Vec::new();
    let mut add =
        |index: u8, value: EntityDataValue| entries.push(EntityDataEntry { index, value });
    let young = number("Age").is_some_and(|age| age < 0) || number("IsBaby") == Some(1);
    if let Some(index) = baby_metadata_index(name).filter(|_| young) {
        add(index, EntityDataValue::Boolean(true));
    }
    match name.trim_start_matches("minecraft:") {
        "slime" | "magma_cube" => {
            let size = number("Size").unwrap_or(0).clamp(0, 126) + 1;
            add(16, EntityDataValue::Int(size));
        }
        "phantom" => add(
            16,
            EntityDataValue::Int(number("Size").unwrap_or(0).clamp(0, 64)),
        ),
        "sheep" => {
            if let Some(colour) = number("Color") {
                add(17, EntityDataValue::Byte((colour & 15) as i8));
            }
        }
        "shulker" => {
            if let Some(colour) = number("Color") {
                add(18, EntityDataValue::Byte(colour.clamp(0, 16) as i8));
            }
        }
        "creeper" if number("powered") == Some(1) => add(17, EntityDataValue::Boolean(true)),
        _ => {}
    }
    entries
}

fn stack(data: &Nbt, registries: &RegistryLookups) -> Option<Slot> {
    let name = full_name(data.get("id")?.as_str()?);
    Some(Slot {
        count: data.get("count").and_then(whole).unwrap_or(1),
        item_id: registries.id("minecraft:item", &name)? as i32,
        ..Slot::default()
    })
}

/// How much smaller than elsewhere a mob is in its cage: what is larger than a block fits into it.
fn shrink(name: &str, kind: &Kind, mob: &Entity) -> f32 {
    let factor = match mob.metadata.get(&16) {
        Some(EntityDataValue::Int(size)) if name.ends_with("slime") || name.ends_with("cube") => {
            *size as f32
        }
        _ if kind.is_baby(mob) => baby_hitbox_scale(name),
        _ => 1.0,
    };
    let (width, height) = entity_size(name).map_or((0.0, 0.0), |size| (size.width, size.height));
    ROOM / (width.max(height) * factor).max(1.0)
}

impl EntitiesV774Client {
    /// The camera's eye in the space the quads are made in.
    pub(super) fn eye(&self, scene: &EntityScene<'_>) -> Vec3 {
        match &self.in_cage {
            Some(cage) => cage.eye,
            None => scene.camera.eye_offset(),
        }
    }

    /// Draws the mobs in the cages, `partial` of a tick after the last one.
    pub fn draw_cages(&mut self, scene: &EntityScene<'_>, partial: f32, mesh: &mut EntityMeshV774) {
        if self.cages.cages.is_empty() {
            return;
        }
        let cages = std::mem::take(&mut self.cages);
        let origin = scene.camera.render_origin().as_dvec3();
        let (frustum, max_distance) = scene.view();
        self.dropped.look_from(None);
        mesh.hide_shadows(true);
        for (at, cage) in &cages.cages {
            let Some(mob) = cage.mob.and_then(|id| cages.mobs.get(id)) else {
                continue;
            };
            let corner = (DVec3::from(at.map(f64::from)) - origin).as_vec3();
            let eye = scene.camera.eye_offset();
            if corner.distance_squared(eye) > max_distance * max_distance
                || !frustum.intersects_aabb(corner - Vec3::splat(0.5), corner + Vec3::splat(1.5))
                || matches!(cage.kind.role, Role::Other)
            {
                continue;
            }
            let turn = cage.turn_at(partial);
            let place = Mat4::from_translation(corner + Vec3::new(0.5, LIFT, 0.5))
                * Mat4::from_rotation_y(turn.to_radians())
                * Mat4::from_rotation_x(LEAN.to_radians())
                * Mat4::from_scale(Vec3::splat(shrink(&cage.name, &cage.kind, mob)));
            mesh.set_pose(Some(place));
            let [x, y, z] = *at;
            self.in_cage = Some(InCage {
                light: [
                    scene.world.sky_light(x, y, z).unwrap_or(15),
                    scene.world.block_light(x, y, z).unwrap_or(0),
                ],
                eye: place.inverse().transform_point3(eye),
            });
            let middle = DVec3::from(at.map(|v| f64::from(v) + 0.5));
            let pose = standing(mob.position, partial);
            self.draw_living(
                scene,
                mob,
                &cage.name,
                &cage.kind,
                &pose,
                middle,
                Vec3::ZERO,
                mesh,
            );
        }
        self.in_cage = None;
        mesh.set_pose(None);
        mesh.hide_shadows(self.shadows_off);
        mesh.set_light_tint(None);
        self.cages = cages;
    }
}

/// The pose of a mob that does nothing: the real one never gets older than the current tick.
fn standing(position: [f64; 3], partial: f32) -> EntityPose {
    EntityPose {
        position,
        body_yaw: 0.0,
        head_yaw: 0.0,
        pitch: 0.0,
        limb_swing: 0.0,
        limb_amount: 0.0,
        age: partial,
        swing: 0.0,
        swing_off_hand: false,
        hurt: false,
        swim: 0.0,
        gliding: None,
        using: None,
        velocity: [0.0; 3],
        wings: [0.0; 3],
        cape_lag: [0.0; 3],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_spawner_turns_faster_the_nearer_the_next_mob_is() {
        // Degrees a tick between two recorded frames, at the delay the spawner had there.
        for (delay, recorded) in [
            (20_000, 0.5),
            (278, 20.91),
            (181, 26.2),
            (69, 37.17),
            (0, 50.0),
        ] {
            assert!((turn_in_a_tick(delay) - recorded).abs() < 0.3, "{delay}");
        }
        assert_eq!(turn_in_a_tick(-5), 50.0);
        let mut cage = Cage::new();
        cage.delay = i32::MIN;
        assert_eq!(cage.count_down(), 50.0);
    }

    /// The turn in frames of `1.21.11-shots-spawner-mob/01_turn`, ticks after the spawner appeared
    /// with 300 and with 60 ticks to go.
    #[test]
    fn a_cage_turns_as_far_as_the_real_one() {
        let frames = [
            (300, 4, 0.82, 76.773),
            (300, 19, 0.78, 23.229),
            (300, 52, 0.44, 6.81),
            (300, 119, 0.92, 199.113),
            (300, 228, 0.1, 303.362),
            (60, 4, 0.82, 148.311),
            (60, 52, 0.44, 49.327),
            (60, 174, 0.68, 33.42),
            (60, 228, 0.1, 184.42),
        ];
        for (delay, ticks, partial, recorded) in frames {
            let mut cage = Cage::new();
            cage.delay = delay;
            for _ in 0..ticks {
                let step = cage.count_down();
                cage.turn_by(step);
            }
            let off = (cage.turn_at(partial) - recorded + 540.0).rem_euclid(360.0) - 180.0;
            assert!(off.abs() < 0.3, "{delay} {ticks}: {off}");
        }
    }

    #[test]
    fn large_mobs_shrink_into_the_cage_and_small_ones_keep_their_size() {
        let mut mobs = EntityStore::new();
        let mut scale = |name: &str, entries: Vec<EntityDataEntry>| {
            mobs.spawn(&SpawnEntity {
                entity_id: 1,
                uuid: 1,
                kind: 0,
                position: [0.0; 3],
                velocity: LpVec3([0.0; 3]),
                pitch: 0,
                yaw: 0,
                head_yaw: 0,
                data: 0,
            });
            mobs.apply_metadata(&SetEntityData {
                entity_id: 1,
                entries,
            });
            shrink(name, &Kind::of(name), mobs.get(1).unwrap())
        };
        // Recorded: scale of the model matrix.
        for (name, recorded) in [
            ("minecraft:chicken", 0.53125),
            ("minecraft:zombie", 0.27244),
            ("minecraft:iron_golem", 0.19676),
            ("minecraft:enderman", 0.18319),
            ("minecraft:ghast", 0.13281),
        ] {
            assert!((scale(name, Vec::new()) - recorded).abs() < 1e-4, "{name}");
        }
        let size = |size| Nbt::Compound(vec![("Size".into(), Nbt::Int(size))]);
        let slime = entity_data("minecraft:slime", &size(3));
        // The slime's own size of 4 is in the recorded 1.02061 as well.
        assert!((scale("minecraft:slime", slime) * 4.0 - 1.02061).abs() < 2e-3);
    }

    #[test]
    fn odd_data_from_a_server_is_no_mob_or_a_plain_one() {
        let data = Nbt::Compound(vec![
            ("Size".into(), Nbt::Int(i32::MAX)),
            ("Age".into(), Nbt::String("old".into())),
        ]);
        let entries = entity_data("minecraft:slime", &data);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].value, EntityDataValue::Int(127));
        assert!(entity_data("minecraft:pig", &data).is_empty());
    }
}
