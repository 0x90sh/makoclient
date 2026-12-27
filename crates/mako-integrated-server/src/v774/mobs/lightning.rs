//! Lightning in a thunderstorm. How often it strikes, where, and whom it hurts is the Wiki's
//! Lightning page.

use mako_protocol::packet::Packet;
use mako_protocol::v774::entities::LpVec3;
use mako_protocol::v774::entities::clientbound::{RemoveEntities, SpawnEntity};
use mako_world_v774::AIR;

use super::{MobOutput, Mobs, PlayerHit, PlayerRef, World};
use crate::v774::registries::LIGHTNING_KIND;

/// The chance of a chunk per tick.
const STRIKE_CHANCE: f64 = 1.0 / 100_000.0;
const DAMAGE: f32 = 5.0;
/// 25th in the alphabetical registry of the game's data files.
pub(crate) const DAMAGE_LIGHTNING: i32 = 25;
/// Half the hurt square, and how far it reaches under and over the struck place.
const REACH: f64 = 3.0;
const REACH_UP: f64 = 9.0;
/// Someone under the open sky this close to the place draws the bolt.
const DRAWN: f64 = 1.5;
/// A recorded bolt was there for five ticks (`1.21.11-entity-state/more_types2`).
const TICKS: u32 = 5;

#[derive(Debug)]
pub(super) struct Bolt {
    id: i32,
    left: u32,
}

impl Mobs {
    /// One tick of the bolts, and in a `storm` maybe a new one.
    pub fn tick_lightning(
        &mut self,
        ctx: &mut World,
        players: &[PlayerRef],
        storm: bool,
        out: &mut MobOutput,
    ) {
        for bolt in &mut self.bolts {
            bolt.left = bolt.left.saturating_sub(1);
        }
        let gone: Vec<i32> = self
            .bolts
            .iter()
            .filter(|b| b.left == 0)
            .map(|b| b.id)
            .collect();
        if !gone.is_empty() {
            self.bolts.retain(|bolt| bolt.left > 0);
            let remove = RemoveEntities { entity_ids: gone };
            out.broadcast.extend(remove.encode().ok());
        }
        if !storm {
            return;
        }
        for player in players {
            let side = 2 * player.radius.clamp(0, 32) + 1;
            // One roll for the whole area instead of one for each of its chunks.
            if self.rng().unit() >= f64::from(side * side) * STRIKE_CHANCE {
                continue;
            }
            let mut place = |centre: f64| {
                let corner = ((centre.floor() as i32 >> 4) - player.radius) * 16;
                corner + (self.rng().unit() * f64::from(side * 16)) as i32
            };
            let (x, z) = (place(player.position[0]), place(player.position[2]));
            if let Some(at) = self.struck_place(ctx, players, x, z) {
                self.strike(at, players, out);
            }
        }
    }

    /// The top of the column, or someone standing beside it; nothing where no rain falls.
    fn struck_place(
        &self,
        ctx: &mut World,
        players: &[PlayerRef],
        x: i32,
        z: i32,
    ) -> Option<[f64; 3]> {
        let at = top_of(ctx, x, z)?;
        let near = |p: &[f64; 3]| {
            (p[0] - at[0]).abs() <= DRAWN && (p[2] - at[2]).abs() <= DRAWN && p[1] >= at[1] - REACH
        };
        let living = self.list.iter().filter(|mob| !mob.is_dead());
        let drawn = players
            .iter()
            .filter(|player| player.targetable)
            .map(|player| player.position)
            .chain(living.map(|mob| mob.position))
            .find(|position| near(position) && under_the_sky(ctx, position));
        let at = drawn.map_or(at, |p| [p[0].floor() + 0.5, p[1], p[2].floor() + 0.5]);
        ctx.world
            .rains_at(at[0].floor() as i32, at[2].floor() as i32)
            .then_some(at)
    }

    /// A bolt at `at`: the packet that shows it, and what it does to those around it.
    pub(super) fn strike(&mut self, at: [f64; 3], players: &[PlayerRef], out: &mut MobOutput) {
        let id = self.allocate();
        let spawn = SpawnEntity {
            entity_id: id,
            uuid: 0x4d61_6b6f_0000_4000_8000_0000_0000_0000 | u128::from(id.unsigned_abs()),
            kind: LIGHTNING_KIND,
            position: at,
            velocity: LpVec3([0.0; 3]),
            pitch: 0,
            yaw: 0,
            head_yaw: 0,
            data: 0,
        };
        out.broadcast.extend(spawn.encode().ok());
        self.bolts.push(Bolt { id, left: TICKS });
        let hurt = |p: [f64; 3]| {
            (p[0] - at[0]).abs() <= REACH
                && (p[2] - at[2]).abs() <= REACH
                && (at[1] - REACH..=at[1] + REACH_UP).contains(&p[1])
        };
        for player in players.iter().filter(|p| p.targetable && hurt(p.position)) {
            out.hits.push(PlayerHit {
                entity_id: player.entity_id,
                amount: DAMAGE,
                from: at,
                attacker: None,
                damage_type: DAMAGE_LIGHTNING,
                knockback: 0.0,
            });
        }
        for index in 0..self.list.len() {
            if hurt(self.list[index].position) {
                let mut mob = self.list[index].clone();
                self.damage_mob(&mut mob, DAMAGE, DAMAGE_LIGHTNING, None, None, out);
                self.list[index] = mob;
            }
        }
    }
}

fn top_of(ctx: &mut World, x: i32, z: i32) -> Option<[f64; 3]> {
    let dimension = ctx.world.dimension();
    let top = dimension.min_y + dimension.height as i32;
    let y = (dimension.min_y..top)
        .rev()
        .find(|&y| ctx.world.block(x, y, z).is_some_and(|state| state != AIR))?;
    Some([f64::from(x) + 0.5, f64::from(y + 1), f64::from(z) + 0.5])
}

fn under_the_sky(ctx: &mut World, at: &[f64; 3]) -> bool {
    top_of(ctx, at[0].floor() as i32, at[2].floor() as i32).is_none_or(|top| at[1] >= top[1])
}

#[cfg(test)]
mod tests {
    use mako_protocol::packet::packet_id;

    use super::super::MobKind;
    use super::super::tests::{Fixture, player, quiet};
    use super::*;

    #[test]
    fn a_storm_strikes_about_as_often_as_the_wiki_says() {
        let mut fx = Fixture::new();
        let mut mobs = quiet();
        let players = [player([0.5, fx.surface(), 0.5])];
        let mut strikes = 0;
        let mut removed = 0;
        for tick in 0..40_000 {
            let mut out = MobOutput::default();
            fx.lightning(&mut mobs, &players, tick < 39_990, &mut out);
            let ids = out.broadcast.iter().filter_map(|p| packet_id(p).ok());
            for id in ids {
                strikes += i32::from(id == SpawnEntity::ID);
                removed += i32::from(id == RemoveEntities::ID);
            }
        }
        // 289 chunks over 40000 ticks: 115 on average.
        assert!((80..150).contains(&strikes), "{strikes}");
        assert_eq!(strikes, removed);
        let mut out = MobOutput::default();
        for _ in 0..10_000 {
            fx.lightning(&mut mobs, &players, false, &mut out);
        }
        assert!(out.broadcast.is_empty(), "no storm, no bolt");
    }

    /// The data files' tag `bypasses_armor` does not have `lightning_bolt`.
    #[test]
    fn armour_softens_a_bolt() {
        assert!(super::super::armour_applies(DAMAGE_LIGHTNING));
    }

    #[test]
    fn a_bolt_hurts_those_beside_it_only() {
        let mut mobs = quiet();
        let (near, _) = mobs.spawn(MobKind::Cow, [2.5, 70.0, 0.5], 0.0);
        let (far, _) = mobs.spawn(MobKind::Cow, [8.5, 70.0, 0.5], 0.0);
        let mut away = player([0.5, 70.0, 9.5]);
        away.entity_id = 2;
        let mut out = MobOutput::default();
        mobs.strike(
            [0.5, 70.0, 0.5],
            &[player([1.5, 70.0, 0.5]), away],
            &mut out,
        );
        assert_eq!(out.hits.len(), 1);
        assert_eq!((out.hits[0].entity_id, out.hits[0].amount), (1, 5.0));
        assert_eq!(mobs.get(near).unwrap().health, 5.0);
        assert_eq!(mobs.get(far).unwrap().health, 10.0);
    }
}
