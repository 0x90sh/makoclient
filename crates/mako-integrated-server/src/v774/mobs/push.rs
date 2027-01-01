//! Mobs and players that stand in one another push each other apart, and a mob with too many others in
//! it is crushed. Measured on the real server (`1.21.11-mobs-pushed`, runs 53168190143 and 53169368915);
//! the push is the one of `Player::push_from` in `mako-physics-v774`.

use mako_world_v774::AIR;

use super::movement::STILL;
use super::{DAMAGE_CRAMMING, Mob, MobOutput, Mobs, PLAYER_HEIGHT, PLAYER_WIDTH, PlayerRef, World};

const STRENGTH: f64 = 0.05f32 as f64;
/// Two bodies closer than this on both axes don't push each other.
const SAME_PLACE: f64 = 0.01f32 as f64;
/// The default of the game rule `max_entity_cramming`: with as many others in it a mob can be crushed.
const MAX_CRAMMING: usize = 24;
const CRUSH_DAMAGE: f32 = 6.0;
const CRUSH_CHANCE: f64 = 0.25;
/// What a tick leaves of the motion that the server keeps for a player.
const PLAYER_FRICTION: f64 = (0.6f32 * 0.91f32) as f64;
/// Farther than any player goes in a tick.
const TELEPORTED: f64 = 10.0;

const CELL: f64 = 2.0;
/// Half of the widest mob, a spider.
const WIDEST: f64 = 0.7;
/// How far a mob may have gone since the cells were filled.
const WALKED: f64 = 1.0;

/// Who is where in this tick. The buffers stay, so a tick allocates nothing.
#[derive(Debug, Default)]
pub(super) struct Crowd {
    /// Every mob that has its turn, sorted by cell.
    places: Vec<Place>,
    /// Which of the places belongs to each mob of the list, or `NOWHERE`.
    slots: Vec<u32>,
    players: Vec<Pushed>,
}

const NOWHERE: u32 = u32::MAX;

#[derive(Debug, Clone, Copy)]
struct Place {
    /// The column cell in which the tick began for it.
    cell: (i32, i32),
    /// Its place in the list, or `NOWHERE` when it is gone.
    index: u32,
    /// Where it is now, and how wide and high.
    at: [f64; 3],
    size: (f64, f64),
    climbs: Option<bool>,
}

impl Place {
    fn new(index: usize, mob: &Mob) -> Self {
        Self {
            cell: (cell(mob.position[0]), cell(mob.position[2])),
            index: index as u32,
            at: mob.position,
            size: mob.size(),
            climbs: None,
        }
    }

    /// Whoever is on a ladder or a vine is passed over.
    fn climbs(&mut self, ctx: &mut World) -> bool {
        let at = self.at;
        *self.climbs.get_or_insert_with(|| climbs(ctx, at))
    }
}

#[derive(Debug, Clone, Copy)]
struct Pushed {
    entity_id: i32,
    position: [f64; 3],
    motion: [f64; 2],
}

fn cell(v: f64) -> i32 {
    (v / CELL).floor() as i32
}

/// Everybody whose box overlaps a body of this size at `at`.
fn touching(
    places: &mut [Place],
    at: [f64; 3],
    size: (f64, f64),
    mut found: impl FnMut(&mut Place),
) {
    let far = size.0 / 2.0 + WIDEST + WALKED;
    let (first, last) = (cell(at[2] - far), cell(at[2] + far));
    for x in cell(at[0] - far)..=cell(at[0] + far) {
        let from = places.partition_point(|place| place.cell < (x, first));
        for place in &mut places[from..] {
            if place.cell > (x, last) {
                break;
            }
            if overlap(at, size, place.at, place.size) {
                found(place);
            }
        }
    }
}

impl Crowd {
    /// The mob at `index` is gone, and the last one has taken its place in the list.
    pub(super) fn removed(&mut self, index: usize) {
        let gone = self.slots.swap_remove(index);
        if let Some(place) = self.places.get_mut(gone as usize) {
            place.index = NOWHERE;
        }
        if let Some(&moved) = self.slots.get(index)
            && let Some(place) = self.places.get_mut(moved as usize)
        {
            place.index = index as u32;
        }
    }

    fn meet(&mut self, players: &[PlayerRef]) {
        self.players.retain_mut(|known| {
            let Some(player) = players
                .iter()
                .find(|player| player.pushes && player.entity_id == known.entity_id)
            else {
                return false;
            };
            let gone = (0..3).any(|i| (player.position[i] - known.position[i]).abs() > TELEPORTED);
            known.position = player.position;
            !gone
        });
        for player in players.iter().filter(|player| player.pushes) {
            if self.players.iter().all(|p| p.entity_id != player.entity_id) {
                self.players.push(Pushed {
                    entity_id: player.entity_id,
                    position: player.position,
                    motion: [0.0; 2],
                });
            }
        }
    }
}

fn overlap(a: [f64; 3], a_size: (f64, f64), b: [f64; 3], b_size: (f64, f64)) -> bool {
    let reach = (a_size.0 + b_size.0) / 2.0;
    (a[0] - b[0]).abs() < reach
        && (a[2] - b[2]).abs() < reach
        && a[1] < b[1] + b_size.1
        && b[1] < a[1] + a_size.1
}

/// What a body at `from` gives to one at `to`; it gets the opposite itself.
fn push(from: [f64; 3], to: [f64; 3]) -> Option<[f64; 2]> {
    let apart = [to[0] - from[0], to[2] - from[2]];
    let largest = apart[0].abs().max(apart[1].abs());
    if largest < SAME_PLACE {
        return None;
    }
    let root = largest.sqrt();
    let scale = (1.0 / root).min(1.0);
    Some(apart.map(|part| part / root * scale * STRENGTH))
}

fn climbs(ctx: &mut World, position: [f64; 3]) -> bool {
    let [x, y, z] = position.map(|v| v.floor() as i32);
    ctx.world
        .block(x, y, z)
        .is_some_and(|state| state != AIR && ctx.physics.get(ctx.blocks, state).kind.is_climbable())
}

impl Mob {
    /// Neither a rider nor what it rides is moved by a push, but others are moved by them.
    fn seated(&self) -> bool {
        self.jockey.steed.is_some() || self.jockey.rider.is_some()
    }

    fn shove(&mut self, [x, z]: [f64; 2]) {
        if !self.seated() {
            self.velocity[0] += x;
            self.velocity[2] += z;
        }
    }
}

impl Mobs {
    /// Notes where everybody is before the first mob moves. Mobs farther from every player than `reach` have
    /// no turn: a push would stay with them until somebody comes.
    pub(super) fn gather(&mut self, players: &[PlayerRef], reach: f64) {
        let _p = super::zz_flags::part(0);
        self.crowd.meet(players);
        let Crowd { places, slots, .. } = &mut self.crowd;
        places.clear();
        slots.clear();
        for (index, mob) in self.list.iter().enumerate() {
            slots.push(NOWHERE);
            let near = Self::nearest_player(players, mob.position);
            if near.is_some_and(|(_, distance)| distance <= reach) {
                places.push(Place::new(index, mob));
            }
        }
        places.sort_unstable_by_key(|place| (place.cell, place.index));
        for (slot, place) in places.iter().enumerate() {
            slots[place.index as usize] = slot as u32;
        }
    }

    /// The end of a mob's turn. It is out of the list, where `index` holds its stand-in.
    pub(super) fn push_others(
        &mut self,
        mob: &mut Mob,
        index: usize,
        ctx: &mut World,
        out: &mut MobOutput,
    ) {
        let _p = super::zz_flags::part(1);
        let Crowd {
            places,
            slots,
            players,
        } = &mut self.crowd;
        let mut own = Place::new(index, mob);
        let mut others = 0;
        touching(places, own.at, own.size, |place| {
            let Some(other) = self.list.get_mut(place.index as usize) else {
                return;
            };
            let pair = mob.jockey.steed == Some(other.id) || mob.jockey.rider == Some(other.id);
            if place.index == own.index || other.is_dead() || pair || place.climbs(ctx) {
                return;
            }
            others += 1;
            super::zz_flags::count(6, 1);
            if let Some([x, z]) = push(mob.position, other.position) {
                other.shove([x, z]);
                if !mob.is_dead() && !own.climbs(ctx) {
                    mob.shove([-x, -z]);
                }
            }
        });
        for player in players {
            let body = (PLAYER_WIDTH, PLAYER_HEIGHT);
            if !overlap(own.at, own.size, player.position, body) || climbs(ctx, player.position) {
                continue;
            }
            others += 1;
            if let Some([x, z]) = push(mob.position, player.position) {
                player.motion = [player.motion[0] + x, player.motion[1] + z];
                if !mob.is_dead() && !own.climbs(ctx) {
                    mob.shove([-x, -z]);
                }
            }
        }
        if let Some(place) = places.get_mut(slots[index] as usize) {
            *place = Place {
                cell: place.cell,
                ..own
            };
        }
        if others >= MAX_CRAMMING && !mob.is_dead() && mob.rng.unit() < CRUSH_CHANCE {
            self.damage_mob(mob, CRUSH_DAMAGE, DAMAGE_CRAMMING, None, None, out);
        }
    }

    /// The players' turn, after the mobs'. The client moves its own player; the server only looks from where
    /// the pushes would have brought them.
    pub(super) fn players_push(&mut self, ctx: &mut World) {
        let Crowd {
            places, players, ..
        } = &mut self.crowd;
        let body = (PLAYER_WIDTH, PLAYER_HEIGHT);
        for player in players {
            let [x, z] = player
                .motion
                .map(|part| if part.abs() < STILL { 0.0 } else { part });
            let [px, py, pz] = player.position;
            let moved = [px + x, py, pz + z];
            let mut motion = [x * PLAYER_FRICTION, z * PLAYER_FRICTION];
            touching(places, moved, body, |place| {
                let Some(mob) = self.list.get_mut(place.index as usize) else {
                    return;
                };
                if mob.is_dead() || place.climbs(ctx) {
                    return;
                }
                if let Some([x, z]) = push(moved, mob.position) {
                    mob.shove([x, z]);
                    motion = [motion[0] - x, motion[1] - z];
                }
            });
            player.motion = motion;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::MobKind;
    use super::super::collision::fits;
    use super::super::tests::{Fixture, player, quiet};
    use super::*;

    const NIGHT: i64 = 18_000;
    const STONE: u32 = 1;
    const FENCE: u32 = 30;

    fn run(fx: &mut Fixture, mobs: &mut Mobs, players: &[PlayerRef], ticks: u32) {
        for _ in 0..ticks {
            fx.tick(mobs, players, NIGHT, &mut MobOutput::default());
        }
    }

    #[test]
    fn a_full_pen_loses_nobody_and_presses_nobody_into_its_walls() {
        for (wall, heights) in [(STONE, 2), (FENCE, 1)] {
            let mut fx = Fixture::new();
            let ground = fx.surface();
            for along in 0..=5 {
                for end in [0, 5] {
                    // The fence of these tests joins only to the east and the west.
                    for y in 0..heights {
                        fx.world.set_block(along, ground as i32 + y, end, wall);
                    }
                    for y in 0..2 {
                        fx.world.set_block(end, ground as i32 + y, along, STONE);
                    }
                }
            }
            let mut mobs = quiet();
            for n in 0..36 {
                let at = |n: i32| 1.6 + f64::from(n) * 0.36;
                let kind = MobKind::ALL[n as usize % 4];
                mobs.spawn(kind, [at(n % 6), ground, at(n / 6)], 0.0);
            }
            let players = [player([12.5, ground, 2.5])];
            for tick in 0..1500 {
                run(&mut fx, &mut mobs, &players, 1);
                for mob in mobs.iter() {
                    let [x, y, z] = mob.position;
                    assert!(
                        (0.5..5.5).contains(&x) && (0.5..5.5).contains(&z) && y > ground - 0.01,
                        "tick {tick}: a {:?} is out at {:?}",
                        mob.kind,
                        mob.position
                    );
                    let ctx = fx.ctx();
                    assert!(
                        fits(ctx.world, ctx.blocks, ctx.physics, mob.position, mob.size()),
                        "tick {tick}: a {:?} is in a wall at {:?}",
                        mob.kind,
                        mob.position
                    );
                }
            }
            assert_eq!(mobs.len(), 36);
        }
    }

    #[test]
    fn who_has_no_turn_is_not_pushed() {
        let mut fx = Fixture::new();
        let ground = fx.surface();
        let mut mobs = quiet();
        // The player's radius of 8 chunks ends after 144 blocks.
        let awake = mobs.spawn(MobKind::Cow, [143.9, ground, 0.5], 0.0).0;
        let asleep = mobs.spawn(MobKind::Cow, [144.3, ground, 0.5], 0.0).0;
        run(&mut fx, &mut mobs, &[player([0.0, ground, 0.5])], 15);
        for id in [awake, asleep] {
            assert_eq!(mobs.get(id).unwrap().velocity[0], 0.0);
        }
        assert_eq!(mobs.get(asleep).unwrap().position, [144.3, ground, 0.5]);
        run(&mut fx, &mut mobs, &[player([20.0, ground, 0.5])], 15);
        assert!(mobs.get(asleep).unwrap().position[0] > 144.5);
    }

    #[test]
    fn a_player_who_cannot_be_touched_pushes_nobody() {
        for (pushes, moved) in [(true, true), (false, false)] {
            let mut fx = Fixture::new();
            let ground = fx.surface();
            let mut mobs = quiet();
            let cow = mobs.spawn(MobKind::Cow, [0.9, ground, 0.5], 0.0).0;
            let player = PlayerRef {
                pushes,
                ..player([0.5, ground, 0.5])
            };
            run(&mut fx, &mut mobs, &[player], 15);
            assert_eq!(mobs.get(cow).unwrap().position[0] > 1.0, moved);
        }
    }

    #[test]
    fn a_players_motion_ends_when_they_leave_or_are_teleported() {
        let mut crowd = Crowd::default();
        let at = |x: f64| player([x, 64.0, 0.5]);
        crowd.meet(&[at(0.5)]);
        crowd.players[0].motion = [0.3, 0.1];
        crowd.meet(&[at(4.5)]);
        assert_eq!(crowd.players[0].motion, [0.3, 0.1]);
        crowd.meet(&[at(400.5)]);
        assert_eq!(crowd.players[0].motion, [0.0; 2]);
        crowd.players[0].motion = [0.3, 0.1];
        crowd.meet(&[]);
        crowd.meet(&[at(400.5)]);
        assert_eq!(crowd.players[0].motion, [0.0; 2]);
    }

    #[test]
    fn whoever_takes_the_place_of_a_removed_mob_is_still_found() {
        let mut mobs = quiet();
        for x in [0.5, 40.5, 80.5] {
            mobs.spawn(MobKind::Cow, [x, 64.0, 0.5], 0.0);
        }
        mobs.gather(&[player([0.5, 64.0, 0.5])], 200.0);
        let found = |mobs: &mut Mobs, x: f64| {
            let mut found = Vec::new();
            touching(
                &mut mobs.crowd.places,
                [x, 64.0, 0.5],
                (0.9, 1.4),
                |place| {
                    found.push(place.index);
                },
            );
            found
        };
        assert_eq!(found(&mut mobs, 80.5), [2]);
        mobs.crowd.removed(0);
        assert_eq!(found(&mut mobs, 80.5), [0]);
        assert_eq!(found(&mut mobs, 40.5), [1]);
        assert_eq!(found(&mut mobs, 0.5), [NOWHERE]);
        mobs.crowd.removed(1);
        assert_eq!(found(&mut mobs, 40.5), [NOWHERE]);
        assert_eq!(found(&mut mobs, 80.5), [0]);
    }
}
