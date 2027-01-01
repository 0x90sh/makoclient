//! Mobs of the singleplayer world: natural spawning, physics, a little AI,
//! fighting and drops, plus the packets that show them to clients.
//!
//! Numbers come from the Minecraft Wiki (Mob, Spawn, Damage, Knockback,
//! Experience pages) and from the real 1.21.11 server's packet stream
//! (`traces/1.21.11-entity-state`: spawn, hurt, death and removal packets).
//! Mobs steer in a straight line toward their goal (no pathfinding yet) and
//! see solid full blocks only.

use mako_protocol::packet::Packet;
use mako_protocol::v774::entities::clientbound::{EntityEvent, RemoveEntities};
use mako_protocol::v774::slot::Slot;
use mako_world_v774::{AIR, BlockRegistry, BlockRenderClass, ItemRegistry};

mod arrows;
mod collision;
mod combat;
mod difficulty;
mod explosion;
mod gear;
mod goals;
mod husbandry;
mod jockey;
mod kinds;
mod lightning;
mod loot;
mod movement;
mod orbs;
mod packets;
mod shade;
mod sounds;
mod spawn_lists;

pub(super) use collision::fits;
pub use combat::{Attacker, armour_applies, armour_piece, armour_reduction, hit_knockback, weapon};
pub use difficulty::Difficulty;
pub use explosion::{Blast, blast_knockback};
pub use husbandry::{Husbandry, ItemUse};
pub use kinds::MobKind;
pub(crate) use lightning::DAMAGE_LIGHTNING;
pub(super) use sounds::{named_sound_payload, sound_payload};
pub use spawn_lists::SpawnLists;

use super::commands::Sky;
use super::game_data::EntityIds;
use super::item_data::Budget;
use super::items::{ItemDrop, Rng};
use super::save::{MAX_SAVED_MOBS, SavedMobV774, SavedMobsV774};
use super::server::angle_byte;
use super::world::ServerWorld;
use arrows::Arrow;
use collision::{EPSILON, clip, is_solid, is_water, solid_at, water_at};
use gear::Gear;
use jockey::Jockey;
pub use loot::ENCHANTMENT as LOOTING;
use mako_physics_v774::BlockPhysicsTable;
use orbs::Orb;
use sounds::{AMBIENT_QUIET, STRIDE, SoundEvent};

const ID_BASE: i32 = 0x2000_0000;
const UUID_PREFIX: u128 = 0x6d61_6b6f_6d6f_6200 << 64;

/// The server's sync interval for living entities.
const SYNC_INTERVAL: u64 = 3;
/// Ticks a dead mob lies on its side before it is removed.
const DEATH_TICKS: u32 = 20;
/// Entity event 3: the entity died. 60: the poof of its removal.
const EVENT_DEATH: i8 = 3;
const EVENT_POOF: i8 = 60;
/// `damage_type` ids in the registry order of 1.21.11 (alphabetical; `explosion` 9, `generic`
/// 18 and `trident` 45 were read from real packets, the others sit between them).
pub const DAMAGE_EXPLOSION: i32 = 9;
pub const DAMAGE_GENERIC: i32 = 18;
pub const DAMAGE_MOB_ATTACK: i32 = 28;
pub const DAMAGE_MOB_PROJECTILE: i32 = 30;
pub const DAMAGE_ON_FIRE: i32 = 31;
pub const DAMAGE_PLAYER_ATTACK: i32 = 34;
pub const DAMAGE_FALL: i32 = 10;
pub const DAMAGE_GENERIC_KILL: i32 = 19;

/// Ticks a day has; night for monsters runs from 13000 to 23000.
const DAY_LENGTH: i64 = 24_000;
const SPAWN_MIN_DISTANCE: f64 = 24.0;
const SPAWN_MAX_DISTANCE: f64 = 56.0;
const DESPAWN_FAR: f64 = 128.0;
const DESPAWN_NEAR: f64 = 32.0;
const DESPAWN_CHANCE: f64 = 1.0 / 800.0;
const ANIMAL_LIGHT: i32 = 9;
const HOSTILE_CAP: usize = 70;
const PASSIVE_CAP: usize = 10;
const IDLE_BEFORE_DESPAWN: u32 = 600;
const SPAWN_EVERY: u64 = 20;
const PACK_ATTEMPTS: usize = 4;
/// Herds a new chunk gets at most.
const HERDS_IN_A_CHUNK: usize = 8;
const CHUNKS_PER_TICK: usize = 2;
const MAX_MOBS: usize = 400;
/// Animals stay in the world at least this many chunks around a player, farther than anybody makes
/// one out.
const ANIMALS_STAY: i32 = 10;
/// With this many in a world, no more come with new land. The rest of the file is for those the
/// players breed and for monsters.
const MOST_KEPT: usize = MAX_SAVED_MOBS - 1024;
const VOID_DEPTH: f64 = 64.0;

/// A player as the mobs see them.
#[derive(Debug, Clone, Copy)]
pub struct PlayerRef {
    pub peer: u64,
    pub entity_id: i32,
    pub position: [f64; 3],
    /// Survival and not dead: the only players mobs attack.
    pub targetable: bool,
    /// Item ids in the main and off hand, 0 for an empty one.
    pub held: [i32; 2],
    /// The loaded area around the player, in chunks.
    pub radius: i32,
}

const PLAYER_WIDTH: f64 = 0.6;
const PLAYER_HEIGHT: f64 = 1.8;
const PLAYER_EYE: f64 = 1.62;

/// The light a lamp gives off; 0 for everything else.
fn emission(blocks: &BlockRegistry, state: u32) -> i32 {
    match blocks.short_name(state) {
        Some("torch" | "wall_torch" | "lantern" | "campfire" | "fire") => 14,
        Some(
            "glowstone"
            | "sea_lantern"
            | "lava"
            | "jack_o_lantern"
            | "shroomlight"
            | "redstone_lamp"
            | "ochre_froglight"
            | "verdant_froglight"
            | "pearlescent_froglight",
        ) => 15,
        Some("soul_torch" | "soul_wall_torch" | "soul_lantern") => 10,
        _ => 0,
    }
}

/// What a mob wants to do this tick.
#[derive(Debug, Clone, Copy, Default)]
struct Intent {
    /// Walk toward this point (x, z) at this fraction of the speed.
    walk_to: Option<([f64; 2], f64)>,
    look_at: Option<[f64; 3]>,
    /// Keep still and face this way (a creeper swelling).
    hold: bool,
    /// Forward and leftward input while circling a target.
    strafe: Option<[f64; 2]>,
    /// Degrees the head may turn this tick; 0 means the idle 10.
    turn: f32,
}

#[derive(Debug, Clone, Copy)]
enum Goal {
    Idle {
        ticks: u32,
    },
    Wander {
        target: [f64; 2],
        ticks: u32,
        speed: f64,
    },
}

#[derive(Debug, Clone)]
pub struct Mob {
    pub id: i32,
    pub kind: MobKind,
    pub position: [f64; 3],
    pub velocity: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub head_yaw: f32,
    pub health: f32,
    pub on_ground: bool,
    pub age: u32,
    /// Ticks of invulnerability left after a hit.
    pub hurt_time: u32,
    last_damage: f32,
    /// The age at which a player last hit it.
    player_hit: Option<u32>,
    /// Ticks a monster has had nothing to do with anyone near, for despawning.
    idle: u32,
    /// Zero while alive; counts up to `DEATH_TICKS` once dead.
    pub death_time: u32,
    pub burning: u32,
    goal: Goal,
    look_ticks: u32,
    look_target: Option<[f64; 3]>,
    attack_cooldown: u32,
    /// Creeper fuse in ticks, 0 while idle.
    pub fuse: i32,
    pub swelling: bool,
    pub farm: Husbandry,
    target: Option<i32>,
    provoked: bool,
    persistent: bool,
    fall_distance: f64,
    sent_position: [f64; 3],
    sent_velocity: [f64; 3],
    sent_yaw: i8,
    sent_pitch: i8,
    sent_head: i8,
    sent_flags: i8,
    /// Set when the mob vanishes without dying (a creeper that blew up).
    discard: bool,
    /// Fall distance of the last landing that is worth damage.
    landed_fall: f64,
    panic_speed: f64,
    /// The last move ran into a block sideways.
    blocked: bool,
    /// Waypoints (cell middles) still to walk, nearest first.
    path: Vec<[f64; 2]>,
    path_goal: [f64; 2],
    stuck: u32,
    path_cooldown: u32,
    /// Ticks a zombie has pushed on the same wooden door (Hard only).
    door_ticks: u32,
    ambient_time: i32,
    refuge: Option<shade::Refuge>,
    bow: Bow,
    /// What it wears and holds, once it has been dressed.
    gear: Option<Gear>,
    /// The Looting of the weapon that hits it.
    looting: i32,
    jockey: Jockey,
    aggressive: bool,
    /// Ticks spent walking at the target since it last stood still or hit.
    chase_ticks: u32,
    /// The tick in which a zombie last began to go for its target.
    chase_began: Option<u64>,
    sent_living_flags: i8,
    sent_mob_flags: i8,
    sent_climbing: i8,
    /// A spider's last look at the light around it.
    bright: bool,
    /// The target hit this mob, or a zombie nearby.
    grudge: bool,
    /// Ticks the target has been out of sight.
    unseen: u32,
    step_distance: f64,
    rng: Rng,
}

/// What a skeleton's bow goal remembers.
#[derive(Debug, Clone, Copy, Default)]
struct Bow {
    drawing: Option<u32>,
    wait: i32,
    /// Ticks the target has been in sight (positive) or out of it (negative).
    seen: i32,
    strafing: i32,
    left: bool,
    back: bool,
}

impl Mob {
    fn new(id: i32, kind: MobKind, position: [f64; 3], yaw: f32, rng_seed: u64) -> Self {
        let mut rng = Rng::new(rng_seed);
        let wait = 20 + (rng.unit() * 100.0) as u32;
        Self {
            id,
            kind,
            position,
            velocity: [0.0; 3],
            yaw,
            pitch: 0.0,
            head_yaw: yaw,
            health: kind.max_health(),
            on_ground: false,
            age: 0,
            hurt_time: 0,
            last_damage: 0.0,
            death_time: 0,
            burning: 0,
            goal: Goal::Idle { ticks: wait },
            look_ticks: 0,
            look_target: None,
            attack_cooldown: 0,
            fuse: 0,
            swelling: false,
            farm: Husbandry::default(),
            target: None,
            provoked: false,
            persistent: false,
            idle: 0,
            player_hit: None,
            fall_distance: 0.0,
            sent_position: position,
            sent_velocity: [0.0; 3],
            sent_yaw: angle_byte(yaw),
            sent_pitch: 0,
            sent_head: angle_byte(yaw),
            sent_flags: 0,
            discard: false,
            landed_fall: 0.0,
            panic_speed: 1.0,
            blocked: false,
            path: Vec::new(),
            path_goal: [0.0; 2],
            stuck: 0,
            path_cooldown: 0,
            door_ticks: 0,
            ambient_time: 0,
            refuge: None,
            bow: Bow::default(),
            gear: None,
            looting: 0,
            jockey: Jockey::default(),
            aggressive: false,
            chase_ticks: 0,
            chase_began: None,
            sent_living_flags: 0,
            sent_mob_flags: 0,
            sent_climbing: 0,
            bright: false,
            grudge: false,
            unseen: 0,
            step_distance: 0.0,
            rng,
        }
    }

    pub fn is_dead(&self) -> bool {
        self.death_time > 0
    }

    /// Whether it may be put aside while nobody is near. Monsters and their chickens vanish on
    /// their own instead.
    fn can_wait(&self) -> bool {
        let leaves = self.kind.hostile() || self.jockey.ridden || self.jockey.rider.is_some();
        !leaves && !self.is_dead() && !self.discard
    }

    fn forget(&mut self) {
        self.target = None;
        self.grudge = false;
        self.unseen = 0;
    }

    /// Stops a walk that nothing but the mob itself wanted.
    fn end_walk(&mut self) {
        if matches!(self.goal, Goal::Wander { .. }) {
            self.goal = Goal::Idle { ticks: 0 };
        }
    }

    fn hunt(&mut self, player: i32) {
        self.target = Some(player);
        self.grudge = true;
        self.unseen = 0;
    }

    fn centre(&self) -> [f64; 3] {
        let (_, height) = self.size();
        [
            self.position[0],
            self.position[1] + height / 2.0,
            self.position[2],
        ]
    }
}

/// A hit on a player, for the server to apply.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayerHit {
    pub entity_id: i32,
    pub amount: f32,
    /// The attacker's position, for the knockback direction.
    pub from: [f64; 3],
    /// Its number and what it is: a creeper that blew up can't be asked any more.
    pub attacker: Option<(i32, MobKind)>,
    pub damage_type: i32,
    /// Knockback strength (0 for none).
    pub knockback: f64,
}

/// What a tick of the mobs asks the rest of the server to do.
#[derive(Debug, Default)]
pub struct MobOutput {
    pub broadcast: Vec<Vec<u8>>,
    pub hits: Vec<PlayerHit>,
    pub drops: Vec<ItemDrop>,
    pub blocks: Vec<([i32; 3], u32)>,
    /// (peer, experience points) taken by a player.
    pub experience: Vec<(u64, i32)>,
    /// Creeper blasts; the server sends each player the blast packet with their own knockback.
    pub blasts: Vec<Blast>,
}

pub struct World<'a> {
    pub world: &'a mut ServerWorld,
    pub blocks: &'a BlockRegistry,
    pub items: &'a ItemRegistry,
    pub physics: &'a BlockPhysicsTable,
}

#[derive(Debug, Default)]
pub struct Mobs {
    list: Vec<Mob>,
    /// The animals that nobody is near, by chunk. They wait there, and no player knows of them.
    parked: std::collections::BTreeMap<(i32, i32), Vec<Mob>>,
    orbs: Vec<Orb>,
    arrows: Vec<Arrow>,
    next_id: i32,
    ticks: u64,
    rng: Option<Rng>,
    populated: std::collections::HashSet<(i32, i32)>,
    pending_loot: Vec<PendingLoot>,
    /// Dropped pieces of equipment, still without their wear.
    pending_gear: Vec<(Slot, [f64; 3])>,
    bolts: Vec<lightning::Bolt>,
    spawn_time: i64,
    sky: Sky,
    lists: std::sync::Arc<SpawnLists>,
    /// The `doMobSpawning` rule turned off.
    no_spawning: bool,
    difficulty: Difficulty,
    entity_ids: EntityIds,
}

#[derive(Debug, Clone)]
struct PendingLoot {
    name: String,
    count: i32,
    position: [f64; 3],
}

impl Mobs {
    pub fn new(seed: u64) -> Self {
        Self {
            rng: Some(Rng::new(seed)),
            ..Self::default()
        }
    }

    fn rng(&mut self) -> &mut Rng {
        self.rng.get_or_insert_with(|| Rng::new(1))
    }

    /// Turns natural spawning off or on (the `doMobSpawning` game rule).
    pub fn set_spawning(&mut self, on: bool) {
        self.no_spawning = !on;
    }

    pub(super) fn set_entity_ids(&mut self, ids: EntityIds) {
        self.entity_ids = ids;
    }

    /// What may appear in each biome.
    pub fn set_spawn_lists(&mut self, lists: std::sync::Arc<SpawnLists>) {
        self.lists = lists;
    }

    pub fn set_sky(&mut self, sky: Sky) {
        self.sky = sky;
    }

    pub fn difficulty(&self) -> Difficulty {
        self.difficulty
    }

    pub fn set_difficulty(&mut self, difficulty: Difficulty) {
        self.difficulty = difficulty;
    }

    pub fn len(&self) -> usize {
        self.list.len()
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// All of the world, also those that nobody is near.
    fn kept(&self) -> usize {
        self.list.len() + self.parked.values().map(Vec::len).sum::<usize>()
    }

    pub fn iter(&self) -> impl Iterator<Item = &Mob> {
        self.list.iter()
    }

    pub fn get(&self, id: i32) -> Option<&Mob> {
        self.list.iter().find(|mob| mob.id == id)
    }

    pub fn orb_count(&self) -> usize {
        self.orbs.len()
    }

    pub fn arrow_count(&self) -> usize {
        self.arrows.len()
    }

    /// Marks chunks as already populated with their animals (they exist in the save).
    pub fn mark_populated(&mut self, chunks: impl IntoIterator<Item = (i32, i32)>) {
        self.populated.extend(chunks);
    }

    fn allocate(&mut self) -> i32 {
        let id = ID_BASE + self.next_id;
        self.next_id = (self.next_id + 1) & 0x0fff_ffff;
        id
    }

    /// Adds a mob and returns the packets that show it.
    pub fn spawn(&mut self, kind: MobKind, position: [f64; 3], yaw: f32) -> (i32, Vec<Vec<u8>>) {
        let payloads = self.spawn_with(kind, position, yaw, Husbandry::default(), false);
        (self.list.last().map_or(0, |mob| mob.id), payloads)
    }

    fn spawn_with(
        &mut self,
        kind: MobKind,
        position: [f64; 3],
        yaw: f32,
        farm: Husbandry,
        persistent: bool,
    ) -> Vec<Vec<u8>> {
        let id = self.allocate();
        let seed = (id as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ self.ticks;
        let mut mob = Mob::new(id, kind, position, yaw, seed);
        mob.farm = farm;
        mob.persistent = persistent;
        let payloads = mob.spawn_payloads(&self.entity_ids);
        self.list.push(mob);
        payloads
    }

    /// Whether one more monster, or one more animal, has room. Neither takes the room of the other.
    fn has_room(&self, hostile: bool) -> bool {
        let most = if hostile {
            MAX_MOBS
        } else {
            MAX_MOBS - HOSTILE_CAP
        };
        let same = self.list.iter().filter(|mob| mob.kind.hostile() == hostile);
        same.count() < most
    }

    /// Puts the animals that are far from everybody aside and takes back those of chunks that
    /// somebody comes near again. They are kept for good, and would fill the world otherwise.
    pub(super) fn park_far(&mut self, players: &[PlayerRef], out: &mut MobOutput) {
        let chunk_of = |at: [f64; 3]| {
            let chunk = |v: f64| (v.floor() as i32) >> 4;
            (chunk(at[0]), chunk(at[2]))
        };
        let centres: Vec<((i32, i32), i32)> = players
            .iter()
            .map(|player| {
                let stay = (player.radius + 1).max(ANIMALS_STAY);
                (chunk_of(player.position), stay)
            })
            .collect();
        let near = |(x, z): (i32, i32), more: i32| {
            centres
                .iter()
                .any(|&((cx, cz), stay)| (x - cx).abs().max((z - cz).abs()) <= stay + more)
        };
        let back: Vec<(i32, i32)> = self
            .parked
            .keys()
            .copied()
            .filter(|&c| near(c, 0))
            .collect();
        for mut mob in back.iter().filter_map(|c| self.parked.remove(c)).flatten() {
            // Players see it here for the first time, so its next move goes on from here.
            mob.sent_position = mob.position;
            out.broadcast.extend(mob.spawn_payloads(&self.entity_ids));
            self.list.push(mob);
        }
        let mut entity_ids = Vec::new();
        let mut index = 0;
        while let Some(mob) = self.list.get(index) {
            let chunk = chunk_of(mob.position);
            // One chunk more, or a player at the border would have them come and go.
            if near(chunk, 1) || !mob.can_wait() {
                index += 1;
                continue;
            }
            entity_ids.push(mob.id);
            let mob = self.list.swap_remove(index);
            self.parked.entry(chunk).or_default().push(mob);
        }
        if !entity_ids.is_empty() {
            out.broadcast
                .extend(RemoveEntities { entity_ids }.encode().ok());
        }
    }

    /// The mobs that stay with the world (the ones dying or about to vanish are left out), as many
    /// as can be read again.
    pub fn to_saved(&self, items: &ItemRegistry) -> SavedMobsV774 {
        let mut budget = Budget::world();
        let mut populated: Vec<[i32; 2]> = self.populated.iter().map(|&(x, z)| [x, z]).collect();
        populated.sort_unstable();
        SavedMobsV774 {
            mobs: self
                .list
                .iter()
                .chain(self.parked.values().flatten())
                .filter(|mob| {
                    !mob.is_dead()
                        && !mob.discard
                        && mob.health.is_finite()
                        && mob.position.iter().all(|v| v.is_finite())
                })
                .take(MAX_SAVED_MOBS)
                .map(|mob| SavedMobV774 {
                    kind: mob.kind.name().to_string(),
                    position: mob.position,
                    yaw: mob.yaw,
                    health: mob.health,
                    age: mob.age,
                    persistent: mob.persistent,
                    colour: mob.farm.colour,
                    sheared: mob.farm.sheared,
                    growth: mob.farm.growth,
                    breed_wait: mob.farm.breed_wait(),
                    rides: mob.jockey.steed.is_some(),
                    ridden: mob.jockey.ridden,
                    gear: mob
                        .gear
                        .as_ref()
                        .map(|gear| gear.to_saved(items, &mut budget)),
                })
                .collect(),
            populated,
        }
    }

    /// Puts saved mobs back; unknown kinds are skipped.
    pub fn restore(&mut self, saved: &SavedMobsV774, items: &ItemRegistry) {
        self.populated
            .extend(saved.populated.iter().map(|c| (c[0], c[1])));
        for entry in &saved.mobs {
            let Some(kind) = MobKind::from_name(&entry.kind) else {
                continue;
            };
            self.spawn(kind, entry.position, entry.yaw);
            if let Some(mob) = self.list.last_mut() {
                mob.health = entry.health.clamp(0.5, kind.max_health());
                mob.age = entry.age;
                mob.persistent = entry.persistent;
                mob.farm.colour = entry.colour.min(15);
                mob.farm.sheared = entry.sheared;
                mob.farm.growth = entry.growth.clamp(0, 24_000);
                mob.farm.set_breed_wait(entry.breed_wait);
                mob.jockey.steed = entry.rides.then_some(0);
                mob.jockey.ridden = entry.ridden;
                let gear = entry.gear.as_ref();
                mob.gear = gear.map(|gear| Gear::from_saved(gear, items));
            }
        }
        self.remount();
    }

    /// The packets that show everything to a player who just joined.
    pub fn announce(&self) -> Vec<Vec<u8>> {
        let ids = &self.entity_ids;
        let mobs = self.list.iter().flat_map(|mob| mob.spawn_payloads(ids));
        let mut payloads: Vec<Vec<u8>> = mobs.collect();
        let ridden = self.list.iter().filter(|mob| mob.jockey.rider.is_some());
        payloads.extend(ridden.filter_map(Mob::passengers_payload));
        payloads.extend(self.orbs.iter().flat_map(|orb| orb.spawn_payloads(ids)));
        payloads.extend(
            self.arrows
                .iter()
                .flat_map(|arrow| arrow.spawn_payloads(ids)),
        );
        payloads
    }

    fn nearest_player(players: &[PlayerRef], position: [f64; 3]) -> Option<(&PlayerRef, f64)> {
        players
            .iter()
            .map(|player| {
                let dx = player.position[0] - position[0];
                let dz = player.position[2] - position[2];
                (player, (dx * dx + dz * dz).sqrt())
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
    }

    /// Runs one tick.
    pub fn tick(
        &mut self,
        ctx: &mut World,
        players: &[PlayerRef],
        time_of_day: i64,
        out: &mut MobOutput,
    ) {
        self.ticks += 1;
        if players.is_empty() {
            return;
        }
        self.park_far(players, out);
        let first_hit = out.hits.len();
        let peaceful = self.difficulty == Difficulty::Peaceful;
        let reach = players
            .iter()
            .map(|p| f64::from(p.radius.max(2) + 1) * 16.0)
            .fold(0.0, f64::max);
        if !self.no_spawning {
            self.populate_chunks(ctx, players, out);
        }
        if !self.no_spawning && self.ticks.is_multiple_of(SPAWN_EVERY) {
            self.spawn_cycle(ctx, players, time_of_day, out);
        }
        let sunny = shade::sun_burns(time_of_day, self.sky);
        let mut dead_ids = Vec::new();
        let mut index = 0;
        while index < self.list.len() {
            let mut mob = std::mem::replace(
                &mut self.list[index],
                Mob::new(0, MobKind::Pig, [0.0; 3], 0.0, 1),
            );
            let near = Self::nearest_player(players, mob.position);
            // Animals never leave by distance; their chunks are not populated a second time.
            let leaves = mob.kind.hostile() || mob.jockey.ridden;
            let far = leaves
                && !mob.persistent
                && near.is_none_or(|(_, distance)| distance > DESPAWN_FAR);
            let near_distance = near.map_or(f64::MAX, |(_, d)| d);
            let mut remove = false;
            if (far || (peaceful && mob.kind.hostile())) && !mob.is_dead() {
                remove = true;
            } else if near_distance <= reach || mob.is_dead() {
                remove = self.step_mob(&mut mob, ctx, players, time_of_day, out);
            }
            if !remove && leaves && !mob.persistent {
                if near_distance <= DESPAWN_NEAR {
                    mob.idle = 0;
                } else {
                    mob.idle = mob.idle.saturating_add(1);
                    // In bright light the counter runs three times as fast, checked once a second.
                    if (self.ticks + mob.id as u64).is_multiple_of(SPAWN_EVERY)
                        && Self::brightly_lit(ctx, mob.position, sunny)
                    {
                        mob.idle = mob.idle.saturating_add(2 * SPAWN_EVERY as u32);
                    }
                    remove = mob.idle > IDLE_BEFORE_DESPAWN && self.rng().unit() < DESPAWN_CHANCE;
                }
            }
            if remove {
                dead_ids.push(mob.id);
                self.list.swap_remove(index);
                // `swap_remove` moved the last element into `index`; it is visited next.
                continue;
            }
            if (self.ticks + mob.id as u64).is_multiple_of(SYNC_INTERVAL) {
                out.broadcast.extend(mob.sync_payloads());
            }
            self.list[index] = mob;
            index += 1;
        }
        self.seat_riders(out);
        if !dead_ids.is_empty()
            && let Ok(payload) = (RemoveEntities {
                entity_ids: dead_ids,
            })
            .encode()
        {
            out.broadcast.push(payload);
        }
        self.breed(out);
        self.tick_arrows(ctx, players, out);
        self.tick_orbs(ctx, players, out);
        self.flush_loot(ctx.items, out);
        for hit in &mut out.hits[first_hit..] {
            hit.amount = self.difficulty.scale(hit.amount);
        }
    }

    /// One tick of one mob. Returns true when the mob is gone.
    fn step_mob(
        &mut self,
        mob: &mut Mob,
        ctx: &mut World,
        players: &[PlayerRef],
        time_of_day: i64,
        out: &mut MobOutput,
    ) -> bool {
        let sunny = shade::sun_burns(time_of_day, self.sky);
        if mob.gear.is_none() {
            // Its own draw, so that what it wears does not change what it does later.
            let mut rng = Rng::new((mob.id as u64).rotate_left(40) ^ self.ticks);
            let gear = Gear::roll(mob.kind, self.difficulty, time_of_day, ctx.items, &mut rng);
            mob.gear = Some(gear);
            out.broadcast.extend(mob.equipment_payload());
        }
        self.take_seat(mob);
        mob.age += 1;
        mob.hurt_time = mob.hurt_time.saturating_sub(1);
        if mob.is_dead() {
            mob.death_time += 1;
            if mob.jockey.steed.is_none() {
                Self::physics(mob, ctx, Intent::default());
            }
            if mob.death_time >= DEATH_TICKS {
                if let Ok(payload) = (EntityEvent {
                    entity_id: mob.id,
                    status: EVENT_POOF,
                })
                .encode()
                {
                    out.broadcast.push(payload);
                }
                return true;
            }
            return false;
        }
        // Falling out of the world.
        if mob.position[1] < f64::from(ctx.world.dimension().min_y) - VOID_DEPTH {
            return true;
        }
        let x = mob.position[0].floor() as i32;
        let z = mob.position[2].floor() as i32;
        let in_water = water_at(ctx.world, ctx.blocks, x, mob.position[1].floor() as i32, z);
        self.burn(mob, ctx, sunny, in_water, out);
        if mob.burning > 0 {
            let hurts = mob.burning.is_multiple_of(20);
            mob.burning -= 1;
            if hurts {
                self.damage_mob(mob, 1.0, DAMAGE_ON_FIRE, None, None, out);
                if mob.is_dead() {
                    return false;
                }
            }
        }
        let mut intent = self.think(mob, ctx, players, sunny, out);
        if let Some(name) = mob.farm_tick(ctx, out) {
            self.pending_loot.push(PendingLoot {
                name: name.to_string(),
                count: 1,
                position: mob.position,
            });
        }
        if mob.is_eating() && !mob.is_panicking() {
            intent.walk_to = None;
            intent.hold = true;
        } else {
            self.farm_intent(mob, ctx, players, &mut intent);
        }
        let rides = self.lead(mob, &mut intent);
        if !rides {
            Self::steer(mob, ctx, &mut intent);
            Self::stay_in_shade(mob, ctx, sunny, &mut intent);
        }
        let changed = mob.changed_entries();
        if !changed.is_empty() {
            out.broadcast.extend(mob.data_payload(changed));
        }
        if mob.is_dead() {
            return false;
        }
        let before = mob.position;
        let pushing = intent.walk_to.is_some();
        if rides {
            Self::look(mob, intent);
        } else {
            Self::physics(mob, ctx, intent);
        }
        if mob.kind == MobKind::Zombie
            && self.difficulty == Difficulty::Hard
            && mob.id.rem_euclid(10) == 0
        {
            Self::break_door(mob, ctx, pushing, out);
        } else {
            mob.door_ticks = 0;
        }
        if mob.on_ground {
            mob.step_distance += (mob.position[0] - before[0]).hypot(mob.position[2] - before[2]);
            if mob.step_distance >= STRIDE {
                mob.step_distance -= STRIDE;
                mob.play(SoundEvent::Step, out);
            }
        } else {
            mob.step_distance = 0.0;
        }
        if (mob.rng.unit() * 1000.0) as i32 <= mob.ambient_time {
            mob.ambient_time = AMBIENT_QUIET;
            mob.play(SoundEvent::Ambient, out);
        }
        mob.ambient_time += 1;
        if mob.landed_fall > 0.0 {
            let amount = (mob.landed_fall - 3.0).ceil() as f32;
            mob.landed_fall = 0.0;
            self.damage_mob(mob, amount, DAMAGE_FALL, None, None, out);
            if mob.is_dead() {
                return false;
            }
        }
        self.tick_creeper(mob, ctx, players, out);
        mob.discard
    }

    fn sky_exposed(ctx: &mut World, x: i32, y: i32, z: i32) -> bool {
        let blocks = ctx.blocks;
        !ctx.world.any_from(x, y.saturating_add(1), z, &|state| {
            state != AIR
                && blocks.render_class(state) != BlockRenderClass::Cutout
                && !is_water(blocks, state)
                && is_solid(blocks, state)
        })
    }

    /// Moves a mob, as `/tp` does. Everybody hears of it with its next movement.
    pub fn put(&mut self, id: i32, position: [f64; 3]) {
        if let Some(mob) = self.list.iter_mut().find(|mob| mob.id == id) {
            mob.position = position;
            mob.velocity = [0.0; 3];
        }
    }
}

impl Mobs {
    /// Animals that appear with a newly loaded chunk: one in ten chunks gets a herd.
    fn populate_chunks(&mut self, ctx: &mut World, players: &[PlayerRef], out: &mut MobOutput) {
        let mut budget = CHUNKS_PER_TICK;
        for player in players {
            let (pcx, pcz) = (
                (player.position[0].floor() as i32) >> 4,
                (player.position[2].floor() as i32) >> 4,
            );
            let radius = player.radius.clamp(2, 8);
            for ring in 0..=radius {
                for dx in -ring..=ring {
                    for dz in -ring..=ring {
                        if dx.abs().max(dz.abs()) != ring {
                            continue;
                        }
                        let chunk = (pcx + dx, pcz + dz);
                        if self.populated.contains(&chunk) {
                            continue;
                        }
                        if budget == 0 || !self.has_room(false) || self.kept() >= MOST_KEPT {
                            // The chunk gets its turn later.
                            return;
                        }
                        budget -= 1;
                        self.populated.insert(chunk);
                        let corner = ctx.world.biome_at(chunk.0 * 16, chunk.1 * 16);
                        let chance = self.lists.herd_chance(corner);
                        for _ in 0..HERDS_IN_A_CHUNK {
                            if self.rng().unit() >= chance {
                                break;
                            }
                            self.populate(ctx, chunk, corner, players, out);
                        }
                    }
                }
            }
        }
    }

    fn populate(
        &mut self,
        ctx: &mut World,
        chunk: (i32, i32),
        biome: u8,
        players: &[PlayerRef],
        out: &mut MobOutput,
    ) {
        let Some(herd) = self.pick(biome, false) else {
            return;
        };
        let x = f64::from(chunk.0 * 16) + 2.0 + self.rng().unit() * 12.0;
        let z = f64::from(chunk.1 * 16) + 2.0 + self.rng().unit() * 12.0;
        let Some(y) = self.surface(ctx, x, z, ctx.world.surface_y() + 64, 128) else {
            return;
        };
        self.spawn_pack(ctx, herd, [x, f64::from(y), z], players, false, out);
    }

    /// Draws a mob of the biome's list and how many of it appear together, from least to most.
    fn pick(&mut self, biome: u8, monsters: bool) -> Option<(MobKind, (u32, u32))> {
        let roll = self.rng().unit();
        let entry = spawn_lists::draw(self.lists.of(biome, monsters), roll)?;
        Some((entry.kind?, entry.pack))
    }

    /// The lowest standable cell above the ground when scanning down from `from_y`: the block
    /// below is solid, the two cells above it are free of blocks and water.
    fn surface(&mut self, ctx: &mut World, x: f64, z: f64, from_y: i32, depth: i32) -> Option<i32> {
        let (bx, bz) = (x.floor() as i32, z.floor() as i32);
        let min_y = ctx.world.dimension().min_y;
        let mut y = from_y;
        for _ in 0..depth {
            if y <= min_y + 1 {
                return None;
            }
            if solid_at(ctx.world, ctx.blocks, bx, y - 1, bz)
                && !solid_at(ctx.world, ctx.blocks, bx, y, bz)
                && !solid_at(ctx.world, ctx.blocks, bx, y + 1, bz)
                && !water_at(ctx.world, ctx.blocks, bx, y, bz)
            {
                return Some(y);
            }
            y -= 1;
        }
        None
    }

    /// Light from blocks near a cell, as far as torches and the like reach (level 14 or 15 light
    /// is over 7 within 7 or 8 blocks).
    fn lit(ctx: &mut World, x: i32, y: i32, z: i32, least: i32) -> bool {
        let reach = (15 - least).max(0);
        let blocks = ctx.blocks;
        // Most places have no lamp anywhere near; the sections' palettes say so without
        // visiting thousands of cells.
        let lamp = |state: u32| state != AIR && emission(blocks, state) >= least;
        if !ctx.world.may_hold_near([x, y, z], reach, &lamp) {
            return false;
        }
        for dx in -reach..=reach {
            let across = reach - dx.abs();
            for dy in -across..=across {
                let along = across - dy.abs();
                for dz in -along..=along {
                    let distance = dx.abs() + dy.abs() + dz.abs();
                    let Some(state) = ctx.world.block(x + dx, y + dy, z + dz) else {
                        continue;
                    };
                    if state == AIR {
                        continue;
                    }
                    if emission(blocks, state) - distance >= least {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// Sky light in a cell, 0 to 15. Open sky needs no light run.
    fn sky_light(ctx: &mut World, x: i32, y: i32, z: i32) -> i32 {
        if Self::sky_exposed(ctx, x, y - 1, z) {
            return 15;
        }
        i32::from(ctx.world.sky_light(x, y, z))
    }

    /// Light above 12 where a monster stands: open sky by day, or a strong lamp.
    fn brightly_lit(ctx: &mut World, position: [f64; 3], sunny: bool) -> bool {
        let [x, y, z] = position.map(|v| v.floor() as i32);
        sunny && Self::sky_exposed(ctx, x, y - 1, z) || Self::lit(ctx, x, y, z, 13)
    }

    /// Whether `kind` may spawn at the feet position `at`.
    fn can_spawn(
        &mut self,
        ctx: &mut World,
        kind: MobKind,
        at: [f64; 3],
        time_of_day: Option<i64>,
    ) -> bool {
        let (x, y, z) = (
            at[0].floor() as i32,
            at[1].floor() as i32,
            at[2].floor() as i32,
        );
        let Some(below) = ctx.world.block(x, y - 1, z) else {
            return false;
        };
        let (width, height) = kind.size();
        if clip(
            ctx.world,
            ctx.blocks,
            ctx.physics,
            at,
            (width, height),
            1,
            0.01,
        ) < 0.01 - EPSILON
        {
            return false;
        }
        if kind.hostile() {
            let Some(time) = time_of_day else {
                return false;
            };
            if is_water(ctx.blocks, below) {
                return false;
            }
            // Two random thresholds (behaviour notes): the raw sky light, then the sky light
            // as the hour dims it. Any block light at all forbids a monster.
            let sky = Self::sky_light(ctx, x, y, z);
            if sky > (self.rng().unit() * 32.0) as i32 || Self::lit(ctx, x, y, z, 1) {
                return false;
            }
            let dimmed = sky - spawn_lists::darkening(time, self.sky);
            dimmed <= (self.rng().unit() * 8.0) as i32
        } else {
            ctx.blocks.short_name(below) == Some("grass_block")
                && (Self::sky_light(ctx, x, y, z) >= ANIMAL_LIGHT
                    || Self::lit(ctx, x, y, z, ANIMAL_LIGHT))
        }
    }

    fn spawn_pack(
        &mut self,
        ctx: &mut World,
        (kind, (low, high)): (MobKind, (u32, u32)),
        origin: [f64; 3],
        players: &[PlayerRef],
        hostile_rules: bool,
        out: &mut MobOutput,
    ) -> usize {
        let want = low + (self.rng().unit() * f64::from(high - low + 1)) as u32;
        let want = want.min(high) as usize;
        let mut spawned = 0;
        for attempt in 0..want * 3 {
            if spawned >= want || !self.has_room(kind.hostile()) {
                break;
            }
            let spread = if attempt == 0 { 0.0 } else { 5.0 };
            let x = origin[0] + self.rng().spread(spread);
            let z = origin[2] + self.rng().spread(spread);
            let Some(y) = self.surface(ctx, x, z, origin[1] as i32 + 4, 12) else {
                continue;
            };
            let at = [x, f64::from(y), z];
            if players.iter().any(|player| {
                let dx = player.position[0] - at[0];
                let dz = player.position[2] - at[2];
                (dx * dx + dz * dz).sqrt() < SPAWN_MIN_DISTANCE && hostile_rules
            }) {
                continue;
            }
            let time = hostile_rules.then_some(self.spawn_time);
            if !self.can_spawn(ctx, kind, at, time) {
                continue;
            }
            let yaw = self.rng().unit() as f32 * 360.0;
            let colour = if kind == MobKind::Sheep {
                Husbandry::wild_colour(self.rng().unit())
            } else {
                0
            };
            let baby = match kind {
                MobKind::Zombie => Husbandry::wild_baby(self.rng().unit()),
                _ => !kind.hostile() && spawned > 0 && Husbandry::wild_baby(self.rng().unit()),
            };
            let farm = Husbandry::wild(colour, baby);
            out.broadcast
                .extend(self.spawn_with(kind, at, yaw, farm, false));
            if kind == MobKind::Zombie && baby {
                self.maybe_ride(out);
            }
            spawned += 1;
        }
        spawned
    }

    /// The periodic spawn cycle: monsters in the dark and animals on grass, within a ring around
    /// each player and under the mob caps.
    fn spawn_cycle(
        &mut self,
        ctx: &mut World,
        players: &[PlayerRef],
        time_of_day: i64,
        out: &mut MobOutput,
    ) {
        self.spawn_time = time_of_day;
        for player in players {
            let near = |mob: &Mob| {
                let dx = mob.position[0] - player.position[0];
                let dz = mob.position[2] - player.position[2];
                (dx * dx + dz * dz).sqrt() <= DESPAWN_FAR
            };
            let hostile = self
                .list
                .iter()
                .filter(|m| m.kind.hostile() && near(m))
                .count();
            let passive = self
                .list
                .iter()
                .filter(|m| !m.kind.hostile() && near(m))
                .count();
            if hostile < HOSTILE_CAP
                && self.has_room(true)
                && self.difficulty != Difficulty::Peaceful
            {
                for _ in 0..PACK_ATTEMPTS {
                    let angle = self.rng().unit() * std::f64::consts::TAU;
                    let distance = SPAWN_MIN_DISTANCE
                        + self.rng().unit() * (SPAWN_MAX_DISTANCE - SPAWN_MIN_DISTANCE);
                    let x = player.position[0] + angle.cos() * distance;
                    let z = player.position[2] + angle.sin() * distance;
                    let top = if self.rng().unit() < 0.3 {
                        player.position[1] as i32 + (self.rng().spread(10.0)) as i32
                    } else {
                        player.position[1] as i32 + 24
                    };
                    let Some(y) = self.surface(ctx, x, z, top, 48) else {
                        continue;
                    };
                    let biome = ctx.world.biome_at(x.floor() as i32, z.floor() as i32);
                    let Some(monsters) = self.pick(biome, true) else {
                        continue;
                    };
                    let at = [x, f64::from(y), z];
                    if self.spawn_pack(ctx, monsters, at, players, true, out) > 0 {
                        break;
                    }
                }
            }
            if self.ticks.is_multiple_of(SPAWN_EVERY * 20)
                && passive < PASSIVE_CAP
                && self.has_room(false)
            {
                let angle = self.rng().unit() * std::f64::consts::TAU;
                let distance = 16.0 + self.rng().unit() * 32.0;
                let x = player.position[0] + angle.cos() * distance;
                let z = player.position[2] + angle.sin() * distance;
                if let Some(y) = self.surface(ctx, x, z, player.position[1] as i32 + 24, 48) {
                    let biome = ctx.world.biome_at(x.floor() as i32, z.floor() as i32);
                    if let Some(herd) = self.pick(biome, false) {
                        let at = [x, f64::from(y), z];
                        self.spawn_pack(ctx, herd, at, players, false, out);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
