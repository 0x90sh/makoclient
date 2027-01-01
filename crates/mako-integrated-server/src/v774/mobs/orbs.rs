//! Experience orbs.

use mako_physics_v774::dropped::ORB_SIZE;
use mako_physics_v774::{Aabb, Collector, LooseState};
use mako_protocol::packet::Packet;
use mako_protocol::v774::entities::LpVec3;
use mako_protocol::v774::entities::clientbound::{RemoveEntities, SpawnEntity};
use mako_protocol::v774::hud::clientbound::TakeItemEntity;
use mako_protocol::v774::metadata::clientbound::SetEntityData;
use mako_protocol::v774::metadata::{EntityDataEntry, EntityDataValue};

use super::{MobOutput, Mobs, PlayerRef, UUID_PREFIX, VOID_DEPTH, World};
use crate::v774::experience::{SIZES, split};
use crate::v774::game_data::EntityIds;
use crate::v774::item_world::ItemWorld;
use crate::v774::said::{LOOK_EVERY, Said};
use crate::v774::save::{MAX_SAVED_ORBS, SavedOrbV774};

const ORB_VALUE_INDEX: u8 = 8;
/// One orb of each size still has room in the file when the world is full.
const MAX_ORBS: usize = MAX_SAVED_ORBS - SIZES.len();
/// New orbs of an amount begin in this many groups, and only those of one group become one.
const GROUPS: i32 = 40;
/// How far from its place a new orb looks for one to join, to each side.
const JOIN_REACH: f64 = 0.5;
/// More pieces of an orb are not saved.
const MAX_COUNT: u32 = 1_000_000;

/// An experience orb on the ground that flies to a nearby player.
#[derive(Debug, Clone)]
pub(super) struct Orb {
    pub(super) id: i32,
    body: mako_physics_v774::Orb,
    /// What each of its `count` pieces is worth. Without pieces it is gone at the end of the tick.
    pub(super) value: i32,
    pub(super) count: u32,
    pub(super) age: u32,
    /// Nothing hurts an orb yet, but the file has room for it.
    health: i32,
    /// Ticks it moved since it was made or loaded.
    ticks: u32,
    said: Said,
}

pub(in crate::v774) const ORB_LIFETIME: u32 = 6000;
pub(in crate::v774) const ORB_HEALTH: i32 = 5;
const ORB_WIDTH: f64 = ORB_SIZE as f64;
/// In the 1st, 21st, 41st ... tick of its life an orb looks for others (run 53174494883).
const JOIN_EVERY: u32 = 20;
/// Those nearer than this on every axis become a part of it: 0.95 did, 1.00 did not.
const LATER_REACH: f64 = ORB_WIDTH + 0.5;
/// A player takes what touches the own box, larger by this to the sides and up and down: right for
/// 150 orbs from all sides (run 53168766877).
const REACH_ASIDE: f64 = 1.0;
const REACH_UP: f64 = 0.5;
/// 16 orbs at the feet of a player were taken in ticks 0, 2, 4 ... 30.
const TAKE_EVERY: u64 = 2;

/// Lists that are kept from tick to tick, so that no tick has to make them.
#[derive(Debug, Default)]
pub(super) struct Scratch {
    boxes: Vec<Aabb>,
    collectors: Vec<Collector>,
    gone: Vec<i32>,
    groups: Vec<Vec<usize>>,
}

impl Scratch {
    /// Sorts the orbs by their group, so that none has to look at all others.
    fn group(&mut self, orbs: &[Orb]) {
        self.groups.resize_with(GROUPS as usize, Vec::new);
        self.groups.iter_mut().for_each(Vec::clear);
        for (at, orb) in orbs.iter().enumerate() {
            self.groups[orb.group()].push(at);
        }
    }
}

impl Orb {
    fn new(id: i32, saved: SavedOrbV774) -> Self {
        let SavedOrbV774 {
            position, velocity, ..
        } = saved;
        let body = mako_physics_v774::Orb::new(LooseState {
            position,
            velocity,
            places: 0,
            motions: 0,
            on_ground: false,
            no_gravity: false,
        });
        Self {
            id,
            body,
            value: saved.value,
            count: saved.count.min(MAX_COUNT),
            age: saved.age,
            health: saved.health,
            ticks: 0,
            said: Said::new(position, velocity),
        }
    }

    fn group(&self) -> usize {
        self.id.rem_euclid(GROUPS) as usize
    }

    /// Whether a new orb at `place` becomes a part of this one (run 53170707857: up to 0.75 aside,
    /// 0.5 above and 1 below).
    fn reaches(&self, place: [f64; 3]) -> bool {
        let [x, y, z] = [0, 1, 2].map(|axis| self.body.position()[axis] - place[axis]);
        let aside = JOIN_REACH + ORB_WIDTH / 2.0;
        x.abs() < aside && z.abs() < aside && y < JOIN_REACH && y + ORB_WIDTH > -JOIN_REACH
    }

    fn uuid(&self) -> u128 {
        UUID_PREFIX | (1u128 << 40) | self.id as u128
    }

    pub(super) fn spawn_payloads(&self, ids: &EntityIds) -> Vec<Vec<u8>> {
        let spawn = (SpawnEntity {
            entity_id: self.id,
            uuid: self.uuid(),
            kind: ids.experience_orb,
            position: self.said.position,
            velocity: LpVec3(self.said.motion),
            pitch: 0,
            yaw: 0,
            head_yaw: 0,
            data: 0,
        })
        .encode()
        .ok();
        let data = (SetEntityData {
            entity_id: self.id,
            entries: vec![EntityDataEntry {
                index: ORB_VALUE_INDEX,
                value: EntityDataValue::Int(self.value),
            }],
        })
        .encode()
        .ok();
        spawn.into_iter().chain(data).collect()
    }
}

impl Mobs {
    /// Drops experience in orbs and returns their packets. An orb that joins another has none.
    pub fn drop_experience(&mut self, position: [f64; 3], amount: i32) -> Vec<Vec<u8>> {
        let mut payloads = Vec::new();
        for value in split(amount) {
            let group = (self.rng().unit() * f64::from(GROUPS)) as usize;
            // They lie in the order of their birth, and the oldest takes it.
            let joined = self.orbs.iter().position(|orb| {
                let same = orb.value == value && orb.group() == group;
                same && orb.reaches(position)
            });
            let joined = joined.or_else(|| self.nearest_when_full(position, value));
            if let Some(orb) = joined.and_then(|at| self.orbs.get_mut(at)) {
                orb.count = orb.count.saturating_add(1);
                orb.age = 0;
                continue;
            }
            let rng = self.rng();
            let velocity = [rng.spread(0.2), rng.unit() * 0.4, rng.spread(0.2)];
            let orb = SavedOrbV774 {
                position,
                velocity,
                value,
                count: 1,
                age: 0,
                health: ORB_HEALTH,
            };
            let orb = Orb::new(self.allocate(), orb);
            payloads.extend(orb.spawn_payloads(&self.entity_ids));
            self.orbs.push(orb);
        }
        payloads
    }

    /// Points are never lost: in a full world they go to an orb that is there.
    fn nearest_when_full(&self, place: [f64; 3], value: i32) -> Option<usize> {
        if self.orbs.len() < MAX_ORBS {
            return None;
        }
        let away = |orb: &Orb| -> f64 {
            let off = (0..3).map(|axis| (orb.body.position()[axis] - place[axis]).powi(2));
            off.sum()
        };
        let all = self.orbs.iter().enumerate();
        let same = all.filter(|(_, orb)| orb.value == value);
        let nearest = same.min_by(|(_, a), (_, b)| away(a).total_cmp(&away(b)));
        nearest.map(|(at, _)| at)
    }

    /// The orbs that the next tick would keep, the oldest first. When there are too many, those are
    /// left out.
    pub(super) fn saved_orbs(&self) -> Vec<SavedOrbV774> {
        let all = self.orbs.iter().map(|orb| SavedOrbV774 {
            position: orb.body.position(),
            velocity: orb.body.velocity(),
            value: orb.value,
            count: orb.count.min(MAX_COUNT),
            age: orb.age,
            health: orb.health,
        });
        let mut orbs: Vec<_> = all.filter(SavedOrbV774::is_valid).collect();
        if orbs.len() > MAX_SAVED_ORBS {
            orbs.sort_by_key(|orb| orb.age);
            orbs.truncate(MAX_SAVED_ORBS);
            orbs.reverse();
        }
        orbs
    }

    pub(super) fn restore_orbs(&mut self, saved: &[SavedOrbV774]) {
        for orb in saved {
            let orb = Orb::new(self.allocate(), *orb);
            self.orbs.push(orb);
        }
    }

    /// One tick of all orbs in the order of their birth, and then what the players take.
    pub(super) fn tick_orbs(
        &mut self,
        ctx: &mut World,
        players: &[PlayerRef],
        out: &mut MobOutput,
    ) {
        if self.orbs.is_empty() {
            return;
        }
        let void = f64::from(ctx.world.dimension().min_y) - VOID_DEPTH;
        let world = ItemWorld::new(ctx.world, ctx.blocks, ctx.physics);
        let mut scratch = std::mem::take(&mut self.orb_scratch);
        scratch.gone.clear();
        scratch.collectors.clear();
        scratch
            .collectors
            .extend(players.iter().filter_map(|player| {
                Some(Collector {
                    id: player.entity_id,
                    feet: player.position,
                    eye_height: player.collects?.eye_height,
                })
            }));
        let mut grouped = false;
        for at in 0..self.orbs.len() {
            let orb = &mut self.orbs[at];
            // It became a part of an older one in this tick.
            if orb.count == 0 {
                continue;
            }
            let position = orb.body.position();
            // As far as items move (`State::tick_items`).
            let active = players.iter().any(|player| {
                let reach = f64::from(player.radius.max(2) + 1) * 16.0;
                [0, 2]
                    .iter()
                    .all(|&axis| (player.position[axis] - position[axis]).abs() <= reach)
            });
            if !active {
                continue;
            }
            if orb.ticks > 0 && orb.ticks.is_multiple_of(LOOK_EVERY) {
                let now = Said {
                    position,
                    motion: orb.body.velocity(),
                    on_ground: orb.body.on_ground(),
                };
                orb.said.look(orb.id, now, orb.ticks, &mut out.broadcast);
            }
            orb.body
                .server_tick(&world, &scratch.collectors, &mut scratch.boxes);
            orb.ticks = orb.ticks.wrapping_add(1);
            if orb.ticks % JOIN_EVERY == 1 {
                if !std::mem::replace(&mut grouped, true) {
                    scratch.group(&self.orbs);
                }
                self.join_others(at, &mut scratch);
            }
            let orb = &mut self.orbs[at];
            orb.age += 1;
            if orb.age >= ORB_LIFETIME || orb.body.position()[1] < void {
                orb.count = 0;
                scratch.gone.push(orb.id);
            }
        }
        if !scratch.gone.is_empty() {
            let entity_ids = scratch.gone.clone();
            out.broadcast
                .extend((RemoveEntities { entity_ids }).encode().ok());
        }
        self.orb_scratch = scratch;
        self.take_orbs(players, out);
        self.orbs.retain(|orb| orb.count > 0);
    }

    /// The orb takes in all others of its value and group that are near. Its place and motion stay.
    fn join_others(&mut self, at: usize, scratch: &mut Scratch) {
        let orb = &self.orbs[at];
        let (value, place) = (orb.value, orb.body.position());
        let (mut count, mut age) = (orb.count, orb.age);
        let Scratch { groups, gone, .. } = scratch;
        for &other in &groups[orb.group()] {
            let orb = &mut self.orbs[other];
            let from = orb.body.position();
            let near = (0..3).all(|axis| (from[axis] - place[axis]).abs() < LATER_REACH);
            if other == at || orb.count == 0 || orb.value != value || !near {
                continue;
            }
            count = count.saturating_add(std::mem::take(&mut orb.count));
            age = age.min(orb.age);
            gone.push(orb.id);
        }
        let orb = &mut self.orbs[at];
        (orb.count, orb.age) = (count, age);
    }

    /// A player takes one piece of one orb in every second tick, whichever it is.
    fn take_orbs(&mut self, players: &[PlayerRef], out: &mut MobOutput) {
        let now = self.ticks;
        self.orb_takers.retain(|(_, tick)| tick + TAKE_EVERY > now);
        for player in players {
            let waits = |(peer, _): &(u64, u64)| *peer == player.peer;
            let Some(body) = player.collects else {
                continue;
            };
            if self.orb_takers.iter().any(waits) {
                continue;
            }
            let size = [body.width, body.height].map(f64::from);
            let in_reach = |orb: &Orb| {
                let [x, y, z] = [0, 1, 2].map(|i| orb.body.position()[i] - player.position[i]);
                let aside = (size[0] + ORB_WIDTH) / 2.0 + REACH_ASIDE;
                orb.count > 0
                    && x.abs() < aside
                    && z.abs() < aside
                    && y < size[1] + REACH_UP
                    && y + ORB_WIDTH > -REACH_UP
            };
            let found = self.orbs.iter().filter(|orb| in_reach(orb)).count();
            if found == 0 {
                continue;
            }
            let which = (self.rng().unit() * found as f64) as usize;
            let Some(orb) = self.orbs.iter_mut().filter(|orb| in_reach(orb)).nth(which) else {
                continue;
            };
            orb.count -= 1;
            let take = TakeItemEntity {
                item_entity_id: orb.id,
                collector_id: player.entity_id,
                amount: 1,
            };
            out.broadcast.extend(take.encode().ok());
            if orb.count == 0 {
                let entity_ids = vec![orb.id];
                out.broadcast
                    .extend((RemoveEntities { entity_ids }).encode().ok());
            }
            out.experience.push((player.peer, orb.value));
            self.orb_takers.push((player.peer, now));
        }
    }
}
