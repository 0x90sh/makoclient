use mako_physics::{blocks_movement, has_solid_top};
use mako_world::biome::{Precipitation, precipitation};
use mako_world::{BlockState, ColumnPos, World};

use super::{BlockTicks, Pos, state_at};

pub(super) const FIRE: u16 = 51;
const TNT: u16 = 46;
const NETHERRACK: u16 = 87;
const MAX_AGE: u8 = 15;
const TICK_DELAY: u64 = 30;
const TICK_SPREAD: u32 = 10;
const SIDE_BURN_BASE: u32 = 300;
const VERTICAL_BURN_BASE: u32 = 250;
const SPREAD_BASE: u32 = 100;
const SPREAD_BASE_PER_LEVEL: u32 = 100;
const SPREAD_BONUS: u32 = 40;
const SPREAD_PER_DIFFICULTY: u32 = 7;
const AGE_DIVISOR: u32 = 30;
const BURNOUT_ODDS: u32 = 4;
const SETTLED_AGE: u8 = 3;
const FACES: [Pos; 6] = [
    [1, 0, 0],
    [-1, 0, 0],
    [0, -1, 0],
    [0, 1, 0],
    [0, 0, -1],
    [0, 0, 1],
];
const SIDES: [Pos; 4] = [[1, 0, 0], [-1, 0, 0], [0, 0, 1], [0, 0, -1]];

pub(super) fn odds(id: u16) -> (u32, u32) {
    match id {
        17 | 162 | 173 => (5, 5),
        5 | 53 | 85 | 107 | 125 | 126 | 134..=136 | 163 | 164 | 183..=192 => (5, 20),
        46 | 106 => (15, 100),
        47 => (30, 20),
        18 | 35 | 161 => (30, 60),
        170 | 171 => (60, 20),
        31 | 32 | 37 | 38 | 175 => (60, 100),
        _ => (0, 0),
    }
}

fn encouragement(id: u16) -> u32 {
    odds(id).0
}

fn flammability(id: u16) -> u32 {
    odds(id).1
}

fn offset(at: Pos, by: Pos) -> Pos {
    [at[0] + by[0], at[1] + by[1], at[2] + by[2]]
}

fn id_at(world: &World, at: Pos) -> u16 {
    state_at(world, at).map_or(0, BlockState::id)
}

fn next_to_fuel(world: &World, at: Pos) -> bool {
    FACES
        .iter()
        .any(|&face| encouragement(id_at(world, offset(at, face))) > 0)
}

fn best_fuel(world: &World, at: Pos) -> u32 {
    FACES
        .iter()
        .map(|&face| encouragement(id_at(world, offset(at, face))))
        .max()
        .unwrap_or(0)
}

fn stops_rain(id: u16) -> bool {
    blocks_movement(id) || matches!(id, 8..=11)
}

fn rained_on(world: &World, at: Pos) -> bool {
    let Some(top) = world.precipitation_height(at[0], at[2], stops_rain) else {
        return false;
    };
    at[1] >= top && precipitation(world.biome_at(at[0], at[2]), at[1]) == Precipitation::Rain
}

fn spread_degree(fuel: u32, difficulty: u8, age: u8) -> u32 {
    (fuel + SPREAD_BONUS + SPREAD_PER_DIFFICULTY * u32::from(difficulty))
        / (u32::from(age) + AGE_DIVISOR)
}

pub(super) fn fire_can_stay(world: &World, at: Pos) -> bool {
    has_solid_top(world, offset(at, [0, -1, 0])) || next_to_fuel(world, at)
}

impl BlockTicks {
    fn fire_delay(&mut self) -> u64 {
        TICK_DELAY + u64::from(self.rng.below(TICK_SPREAD))
    }

    fn rain_near(&self, world: &World, at: Pos) -> bool {
        self.raining
            && (rained_on(world, at)
                || SIDES.iter().any(|&side| rained_on(world, offset(at, side))))
    }

    pub(super) fn adopt_fires(&mut self, world: &World, column: ColumnPos) {
        let Some(data) = world.column(column) else {
            return;
        };
        for (sy, slot) in data.sections.iter().enumerate() {
            let Some(section) = slot
                .as_ref()
                .filter(|section| section.may_contain(|state| state.id() == FIRE))
            else {
                continue;
            };
            for ly in 0..16 {
                for lz in 0..16 {
                    for lx in 0..16 {
                        if section.get(lx, ly, lz).id() == FIRE {
                            let at = [
                                column.x * 16 + lx as i32,
                                sy as i32 * 16 + ly as i32,
                                column.z * 16 + lz as i32,
                            ];
                            let delay = self.fire_delay();
                            self.schedule(at, delay);
                        }
                    }
                }
            }
        }
    }

    pub(super) fn fire_changed(&mut self, world: &mut World, at: Pos) {
        if !fire_can_stay(world, at) {
            self.put(world, at, BlockState::AIR);
            return;
        }
        let delay = self.fire_delay();
        self.schedule(at, delay);
    }

    pub(super) fn fire_tick(&mut self, world: &mut World, at: Pos, state: BlockState) {
        if !fire_can_stay(world, at) {
            self.put(world, at, BlockState::AIR);
            return;
        }
        let below = id_at(world, offset(at, [0, -1, 0]));
        let eternal = below == NETHERRACK;
        if !eternal && self.rain_near(world, at) {
            self.put(world, at, BlockState::AIR);
            return;
        }
        let mut age = state.meta() & 15;
        if age < MAX_AGE {
            age = (age + (self.rng.below(3) / 2) as u8).min(MAX_AGE);
            if age != state.meta() {
                self.put(world, at, BlockState::new(FIRE, age));
            }
        }
        let delay = self.fire_delay();
        self.schedule(at, delay);
        if !eternal {
            if !next_to_fuel(world, at) {
                if !has_solid_top(world, offset(at, [0, -1, 0])) || age > SETTLED_AGE {
                    self.put(world, at, BlockState::AIR);
                }
                return;
            }
            if flammability(below) == 0 && age == MAX_AGE && self.rng.one_in(BURNOUT_ODDS) {
                self.put(world, at, BlockState::AIR);
                return;
            }
        }
        for face in FACES {
            let base = if face[1] == 0 {
                SIDE_BURN_BASE
            } else {
                VERTICAL_BURN_BASE
            };
            self.burn(world, offset(at, face), base, age);
        }
        self.spread(world, at, age);
    }

    fn burn(&mut self, world: &mut World, at: Pos, base: u32, age: u8) {
        let Some(target) = state_at(world, at) else {
            return;
        };
        let odds = flammability(target.id());
        if odds == 0 || self.rng.below(base) >= odds {
            return;
        }
        if self.rng.below(u32::from(age) + 10) < 5 && !self.rain_near(world, at) {
            let next = self.next_age(age);
            self.put(world, at, BlockState::new(FIRE, next));
        } else {
            self.put(world, at, BlockState::AIR);
        }
        if target.id() == TNT {
            self.out.lit_tnt.push(at);
        }
    }

    fn spread(&mut self, world: &mut World, at: Pos, age: u8) {
        for dy in -1..=4 {
            let base = SPREAD_BASE + SPREAD_BASE_PER_LEVEL * (dy.max(1) as u32 - 1);
            for dx in -1..=1 {
                for dz in -1..=1 {
                    if dx == 0 && dy == 0 && dz == 0 {
                        continue;
                    }
                    let target = offset(at, [dx, dy, dz]);
                    if state_at(world, target).is_none_or(|state| !state.is_air()) {
                        continue;
                    }
                    let fuel = best_fuel(world, target);
                    if fuel == 0 {
                        continue;
                    }
                    let degree = spread_degree(fuel, self.difficulty, age);
                    if degree == 0
                        || self.rng.below(base) >= degree
                        || self.rain_near(world, target)
                    {
                        continue;
                    }
                    let next = self.next_age(age);
                    self.put(world, target, BlockState::new(FIRE, next));
                }
            }
        }
    }

    fn next_age(&mut self, age: u8) -> u8 {
        (age + (self.rng.below(5) / 4) as u8).min(MAX_AGE)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{STONE, flat_world, run, ticks};
    use super::*;
    use crate::survival::rng::Rng;

    const PLANKS: BlockState = BlockState::new(5, 0);
    const LOG: BlockState = BlockState::new(17, 0);

    fn fire_count(world: &World) -> usize {
        let mut count = 0;
        for x in -16..16 {
            for z in -16..16 {
                for y in 55..75 {
                    count += usize::from(world.block(x, y, z).id() == FIRE);
                }
            }
        }
        count
    }

    #[test]
    fn the_wiki_ignite_and_burn_odds() {
        assert_eq!(odds(17), (5, 5));
        assert_eq!(odds(5), (5, 20));
        assert_eq!(odds(53), (5, 20));
        assert_eq!(odds(106), (15, 100));
        assert_eq!(odds(47), (30, 20));
        assert_eq!(odds(18), (30, 60));
        assert_eq!(odds(35), (30, 60));
        assert_eq!(odds(170), (60, 20));
        assert_eq!(odds(31), (60, 100));
        assert_eq!(odds(1), (0, 0));
        assert_eq!(odds(4), (0, 0));
    }

    #[test]
    fn fire_on_stone_burns_out_after_a_few_ticks() {
        let mut world = flat_world(60, 1);
        let mut ticks = ticks(&mut world);
        world.set_block(3, 61, 3, BlockState::new(FIRE, 0));
        run(&mut ticks, &mut world, 2);
        assert_eq!(world.block(3, 61, 3).id(), FIRE);
        run(&mut ticks, &mut world, 2000);
        assert!(world.block(3, 61, 3).is_air());
    }

    #[test]
    fn fire_stays_on_an_upper_slab_but_not_on_a_lower_one() {
        let mut world = flat_world(60, 1);
        world.set_block(0, 61, 0, BlockState::new(44, 8));
        world.set_block(4, 61, 4, BlockState::new(44, 0));
        assert!(fire_can_stay(&world, [0, 62, 0]));
        assert!(!fire_can_stay(&world, [4, 62, 4]));
    }

    #[test]
    fn fire_without_support_or_fuel_goes_out_at_once() {
        let mut world = flat_world(60, 1);
        let mut ticks = ticks(&mut world);
        world.set_block(3, 65, 3, BlockState::new(FIRE, 0));
        run(&mut ticks, &mut world, 2);
        assert!(world.block(3, 65, 3).is_air());
    }

    #[test]
    fn fires_in_a_loaded_column_are_adopted_and_burn_out() {
        let mut world = flat_world(60, 1);
        world.set_block(0, 61, 0, BlockState::new(FIRE, 0));
        let mut ticks = ticks(&mut world);
        run(&mut ticks, &mut world, 600);
        assert_eq!(world.block(0, 61, 0).id(), FIRE);
        ticks.adopt_column(&world, ColumnPos { x: 0, z: 0 });
        run(&mut ticks, &mut world, 600);
        assert!(world.block(0, 61, 0).is_air());
    }

    #[test]
    fn a_fire_in_a_column_that_streamed_out_resumes_when_it_returns() {
        let mut world = flat_world(60, 1);
        world.set_block(0, 61, 0, BlockState::new(FIRE, 0));
        let mut ticks = ticks(&mut world);
        ticks.adopt_column(&world, ColumnPos { x: 0, z: 0 });
        let column = world.remove_column(ColumnPos { x: 0, z: 0 }).unwrap();
        run(&mut ticks, &mut world, 600);
        world.insert_column(ColumnPos { x: 0, z: 0 }, column);
        run(&mut ticks, &mut world, 600);
        assert_eq!(world.block(0, 61, 0).id(), FIRE);
        ticks.adopt_column(&world, ColumnPos { x: 0, z: 0 });
        run(&mut ticks, &mut world, 600);
        assert!(world.block(0, 61, 0).is_air());
    }

    #[test]
    fn fire_on_netherrack_burns_forever() {
        let mut world = flat_world(60, 1);
        let mut ticks = ticks(&mut world);
        world.set_block(3, 61, 3, BlockState::new(NETHERRACK, 0));
        world.set_block(3, 62, 3, BlockState::new(FIRE, 0));
        run(&mut ticks, &mut world, 4000);
        assert_eq!(world.block(3, 62, 3).id(), FIRE);
        assert_eq!(world.block(3, 62, 3).meta(), MAX_AGE);
    }

    /// Runs `check` with the dice of eight different worlds and counts how often it was true.
    fn rolls(check: impl Fn(Rng) -> bool) -> usize {
        (1..=8u64)
            .filter(|roll| check(Rng::new(roll.wrapping_mul(0x9E37_79B9_7F4A_7C15))))
            .count()
    }

    #[test]
    fn fire_spreads_over_a_wooden_floor_and_burns_it_away() {
        // One fire alone goes out early in about every third world.
        let spread = rolls(|rng| {
            let mut world = flat_world(60, 1);
            for x in -6..=6 {
                for z in -6..=6 {
                    world.set_block(x, 61, z, PLANKS);
                }
            }
            let mut ticks = BlockTicks::with_rng(rng, 1);
            world.track_changes();
            ticks.set_difficulty(3);
            world.set_block(0, 62, 0, BlockState::new(FIRE, 0));
            let mut most = 0;
            for _ in 0..40 {
                run(&mut ticks, &mut world, 100);
                most = most.max(fire_count(&world));
            }
            let planks = (-6..=6)
                .flat_map(|x| (-6..=6).map(move |z| (x, z)))
                .filter(|&(x, z)| world.block(x, 61, z) == PLANKS)
                .count();
            assert!(planks < 169, "nothing burned");
            most > 3
        });
        assert!(spread >= 4, "fire spread in {spread} of 8 worlds");
    }

    #[test]
    fn fire_never_spreads_to_stone() {
        let mut world = flat_world(60, 1);
        let mut ticks = ticks(&mut world);
        world.set_block(0, 61, 0, BlockState::new(FIRE, 0));
        run(&mut ticks, &mut world, 600);
        assert_eq!(fire_count(&world), 0);
        assert_eq!(world.block(1, 60, 0), STONE);
    }

    #[test]
    fn a_log_beside_the_fire_keeps_it_alive_and_slowly_burns() {
        let mut world = flat_world(60, 1);
        world.set_block(4, 61, 4, LOG);
        world.set_block(4, 62, 4, LOG);
        let mut ticks = ticks(&mut world);
        world.set_block(5, 61, 4, BlockState::new(FIRE, 0));
        run(&mut ticks, &mut world, 200);
        assert!(fire_count(&world) >= 1);
    }

    #[test]
    fn rain_puts_out_fire_under_the_open_sky_but_not_under_a_roof() {
        let lit = |world: &World, x: i32, y: i32| world.block(x, y, 0).id() == FIRE;
        // The fire on the plank goes out by itself in about one of fourteen worlds.
        let kept = rolls(|rng| {
            let mut world = flat_world(60, 1);
            world.set_block(0, 61, 0, PLANKS);
            for x in 2..=8 {
                for z in -3..=3 {
                    world.set_block(x, 66, z, STONE);
                }
            }
            let mut ticks = BlockTicks::with_rng(rng, 1);
            world.track_changes();
            ticks.set_raining(true);
            world.set_block(0, 62, 0, BlockState::new(FIRE, 0));
            world.set_block(5, 61, 0, BlockState::new(FIRE, 0));
            run(&mut ticks, &mut world, 60);
            assert!(world.block(0, 62, 0).is_air());
            assert!(lit(&world, 5, 61));
            ticks.set_raining(false);
            world.set_block(0, 61, 0, PLANKS);
            world.set_block(0, 62, 0, BlockState::new(FIRE, 0));
            run(&mut ticks, &mut world, 45);
            lit(&world, 0, 62)
        });
        assert!(kept >= 6, "the dry fire kept burning in {kept} of 8 worlds");
    }

    #[test]
    fn the_spread_degree_grows_with_fuel_and_difficulty_and_falls_with_age() {
        assert_eq!(spread_degree(60, 2, 0), 3);
        assert_eq!(spread_degree(5, 0, 0), 1);
        assert_eq!(spread_degree(30, 0, 0), 2);
        assert_eq!(spread_degree(30, 3, 0), 3);
        assert_eq!(spread_degree(5, 0, 15), 1);
        assert_eq!(spread_degree(5, 0, 16), 0);
        assert_eq!(spread_degree(60, 3, 15), 2);
    }

    #[test]
    fn fire_lights_tnt() {
        let mut world = flat_world(60, 1);
        let mut ticks = ticks(&mut world);
        world.set_block(2, 61, 2, BlockState::new(NETHERRACK, 0));
        world.set_block(2, 62, 2, BlockState::new(FIRE, 0));
        world.set_block(3, 62, 2, BlockState::new(TNT, 0));
        run(&mut ticks, &mut world, 2000);
        assert_ne!(world.block(3, 62, 2).id(), TNT);
        assert_eq!(ticks.output().lit_tnt, [[3, 62, 2]]);
    }
}
