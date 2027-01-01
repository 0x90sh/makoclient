//! Which cells get a random tick: in every tick of the game each section of the chunks around the
//! players gets as many picks as the game rule says, any of its cells each time.

use std::time::{Duration, Instant};

use mako_physics_v774::BlockPhysicsTable;
use mako_world_v774::{AIR, BlockState, RegistryLookups};

use super::super::items::Rng;
use super::super::session::ServerConfig;
use super::super::world::ServerWorld;
use super::farmland::Soil;
use super::{Cell, Ground, GrowthBlocks, random_tick};

const SECTION_BLOCKS: f64 = 4096.0;
/// The game rule can ask for two thousand million picks. After this time the rest of the sections
/// waits for the next tick.
const TIME: Duration = Duration::from_millis(40);
const PICKS_PER_LOOK_AT_THE_CLOCK: u32 = 32;

pub struct Growth {
    blocks: GrowthBlocks,
    rng: Rng,
    /// The chunks the players are in.
    centres: Vec<(i32, i32)>,
    /// Where to begin: after the section in which the time of the last tick was over.
    begin: usize,
    pub raining: bool,
    /// How many levels the hour and the weather take from the light of the sky.
    pub darkening: u8,
    /// The cells that changed in the last tick, some of them more than once.
    pub changed: Vec<Cell>,
    /// Farmland that became a whole block in it: who stands there is inside the block now.
    pub raised: Vec<Cell>,
    /// What broke in it.
    pub broken: Vec<(Cell, BlockState)>,
}

struct Loaded<'a> {
    world: &'a mut ServerWorld,
    blocks: &'a GrowthBlocks,
    raining: bool,
    darkening: u8,
    changed: &'a mut Vec<Cell>,
    raised: &'a mut Vec<Cell>,
    broken: &'a mut Vec<(Cell, BlockState)>,
}

impl Ground for Loaded<'_> {
    fn block(&mut self, at: Cell) -> Option<BlockState> {
        let low = self.world.dimension().min_y;
        let column = self.world.loaded(at.x >> 4, at.z >> 4)?;
        let section = usize::try_from((at.y - low) >> 4).ok();
        let section = section.and_then(|section| column.get(section));
        Some(section.map_or(AIR, |section| {
            let [x, y, z] = [at.x, at.y - low, at.z].map(|v| (v & 15) as usize);
            section.get(x, y, z)
        }))
    }

    /// Only the sky's so far: the server does not know the light of its lamps yet.
    fn light(&mut self, at: Cell) -> u8 {
        self.world.sky_light(at.x, at.y, at.z)
    }

    fn light_now(&mut self, at: Cell) -> u8 {
        self.light(at).saturating_sub(self.darkening)
    }

    fn rain_on(&mut self, Cell { x, y, z }: Cell) -> bool {
        let blocks = self.blocks;
        self.raining
            && self.world.rains_at(x, z)
            && !self
                .world
                .any_from(x, y, z, &|state| blocks.of(state).stops_rain)
    }

    /// Every block that grows or withers goes through here. None of them holds anything and none is
    /// half a chest, so this is all there is to do.
    fn set(&mut self, at: Cell, state: BlockState) {
        let before = self.block(at);
        if before.is_some_and(|before| before != state)
            && self.world.set_block(at.x, at.y, at.z, state)
        {
            self.changed.push(at);
            let is_farmland = |state| self.blocks.of(state).soil != Soil::None;
            if before.is_some_and(is_farmland) && !is_farmland(state) {
                self.raised.push(at);
            }
        }
    }

    fn break_naturally(&mut self, at: Cell) {
        if let Some(state) = self.block(at) {
            self.broken.push((at, state));
            self.set(at, AIR);
        }
    }
}

impl Growth {
    pub fn new(config: &ServerConfig, physics: &BlockPhysicsTable, seed: u64) -> Self {
        let tags = config.data.as_ref().map(|data| {
            let mut lookups = RegistryLookups::default();
            for sets in &data.tags {
                for set in &sets.tags {
                    lookups.set_tag(&sets.registry, &set.name, &set.entries);
                }
            }
            lookups
        });
        Self {
            blocks: GrowthBlocks::new(&config.blocks, physics, tags.as_ref()),
            rng: Rng::new(seed),
            centres: Vec::new(),
            begin: 0,
            raining: false,
            darkening: 0,
            changed: Vec::new(),
            raised: Vec::new(),
            broken: Vec::new(),
        }
    }

    /// Around whom the blocks get random ticks from now on.
    pub fn surround(&mut self, players: impl Iterator<Item = [f64; 3]>) {
        self.centres.clear();
        let chunk = |v: f64| v.floor() as i32 >> 4;
        self.centres
            .extend(players.map(|[x, _, z]| (chunk(x), chunk(z))));
    }

    /// One tick for the chunks up to `radius` chunks away from the players. Only looks at those
    /// that are loaded.
    pub fn tick(&mut self, world: &mut ServerWorld, speed: u32, radius: i32) {
        self.changed.clear();
        self.raised.clear();
        self.broken.clear();
        let begun = Instant::now();
        let radius = radius.max(0);
        let side = radius as usize * 2 + 1;
        let sections = world.dimension().sections();
        let chunks = self.centres.len() * side * side;
        if speed == 0 || chunks == 0 {
            return;
        }
        let begin = std::mem::take(&mut self.begin);
        let (first, mut section) = (begin / sections % chunks, begin % sections);
        for index in (first..chunks).chain(0..first) {
            let (player, place) = (index / (side * side), index % (side * side));
            let (x, z) = self.centres[player];
            let chunk = (
                x - radius + (place % side) as i32,
                z - radius + (place / side) as i32,
            );
            let had_by = |&(x, z): &(i32, i32)| {
                (chunk.0 - x).abs() <= radius && (chunk.1 - z).abs() <= radius
            };
            if self.centres[..player].iter().any(had_by) {
                continue;
            }
            while let Some(found) = self.next_section(world, chunk, section) {
                section = found + 1;
                if !self.tick_section(world, chunk, found, speed, begun) {
                    self.begin = index * sections + section;
                    return;
                }
            }
            section = 0;
        }
    }

    /// The first section of a chunk, from the one at `from` on, in which something can happen.
    fn next_section(
        &self,
        world: &ServerWorld,
        (cx, cz): (i32, i32),
        from: usize,
    ) -> Option<usize> {
        let column = world.loaded(cx, cz)?;
        (from..column.len()).find(|&index| self.blocks.may_react(&column[index]))
    }

    /// Whether there is time left.
    fn tick_section(
        &mut self,
        world: &mut ServerWorld,
        (cx, cz): (i32, i32),
        section: usize,
        speed: u32,
        begun: Instant,
    ) -> bool {
        let low = world.dimension().min_y + section as i32 * 16;
        let mut ground = Loaded {
            world,
            blocks: &self.blocks,
            raining: self.raining,
            darkening: self.darkening,
            changed: &mut self.changed,
            raised: &mut self.raised,
            broken: &mut self.broken,
        };
        for pick in 1..=speed {
            let cell = (self.rng.unit() * SECTION_BLOCKS) as i32;
            let at = Cell {
                x: cx * 16 + (cell & 15),
                y: low + (cell >> 8),
                z: cz * 16 + (cell >> 4 & 15),
            };
            if let Some(state) = ground.block(at)
                && self.blocks.reacts(state)
            {
                let rng = &mut self.rng;
                random_tick(&self.blocks, &mut ground, at, state, &mut || rng.unit());
            }
            if pick.is_multiple_of(PICKS_PER_LOOK_AT_THE_CLOCK) && begun.elapsed() > TIME {
                return false;
            }
        }
        begun.elapsed() <= TIME
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use mako_world_v774::Dimension;

    use super::super::plots::{blocks, state};
    use super::*;
    use crate::v774::world::FlatBlocks;

    /// A flat world in which `chunks` are loaded, with cane on the whole ground.
    fn field(chunks: impl Iterator<Item = (i32, i32)>) -> ServerWorld {
        let ground = FlatBlocks::from_registry(blocks());
        let mut world = ServerWorld::flat(Dimension::OVERWORLD, ground);
        let (cane, y) = (state("sugar_cane"), world.surface_y());
        for (cx, cz) in chunks {
            for cell in 0..256 {
                world.set_block(cx * 16 + (cell & 15), y, cz * 16 + (cell >> 4), cane);
            }
        }
        world
    }

    fn growth(seed: u64) -> Growth {
        let config = ServerConfig {
            blocks: Arc::new(blocks().clone()),
            ..ServerConfig::default()
        };
        Growth::new(&config, &BlockPhysicsTable::new(blocks()), seed)
    }

    fn square(radius: i32) -> impl Iterator<Item = (i32, i32)> {
        (-radius..=radius).flat_map(move |x| (-radius..=radius).map(move |z| (x, z)))
    }

    /// How many random ticks the cane of a chunk has had.
    fn ticks_in(world: &mut ServerWorld, (cx, cz): (i32, i32)) -> u32 {
        let y = world.surface_y();
        let cells = (0..256).map(|cell| (cx * 16 + (cell & 15), cz * 16 + (cell >> 4)));
        let ages = cells.map(|(x, z)| world.block(x, y, z).unwrap() - state("sugar_cane"));
        ages.sum()
    }

    #[test]
    fn each_section_gets_as_many_picks_as_the_rule_says() {
        let mut world = field(square(1));
        let mut growth = growth(5);
        // Two players in one chunk do not make it grow twice as fast.
        growth.surround([[3.0, 80.0, 3.0], [9.5, 0.0, 1.0]].into_iter());
        growth.tick(&mut world, 0, 1);
        assert_eq!(square(1).map(|at| ticks_in(&mut world, at)).sum::<u32>(), 0);
        let (ticks, speed) = (400, 20);
        for _ in 0..ticks {
            growth.tick(&mut world, speed, 1);
        }
        for chunk in square(1) {
            let wanted = f64::from(ticks * speed) * 256.0 / SECTION_BLOCKS;
            let found = f64::from(ticks_in(&mut world, chunk));
            assert!(
                (found - wanted).abs() < 5.0 * wanted.sqrt(),
                "{found} instead of {wanted}"
            );
        }
    }

    #[test]
    fn only_loaded_chunks_around_the_players_get_random_ticks() {
        // Chunk 2, 2 is beyond the distance, 1, 1 is not loaded.
        let mut world = field([(0, 0), (1, 0), (2, 2)].into_iter());
        let mut growth = growth(6);
        growth.surround([[0.0; 3]].into_iter());
        for _ in 0..100 {
            growth.tick(&mut world, 100, 1);
        }
        let mut ticks = |chunk| ticks_in(&mut world, chunk);
        assert!(ticks((0, 0)) > 0 && ticks((1, 0)) > 0);
        assert_eq!(ticks((2, 2)), 0);
        assert_eq!(world.loaded_chunks(), 3);
    }

    #[test]
    fn rain_wets_only_what_lies_under_the_open_sky() {
        let mut world = field([].into_iter());
        let y = world.surface_y();
        for x in [2, 8, 12] {
            world.set_block(x, y - 1, 5, state("farmland[moisture=0]"));
            world.set_block(x, y, 5, state("wheat[age=7]"));
        }
        world.set_block(8, y + 3, 5, state("glass"));
        world.set_block(12, y + 3, 5, state("cobweb"));
        let mut growth = growth(8);
        growth.surround([[0.0; 3]].into_iter());
        for (raining, moisture) in [(false, 0), (true, 7)] {
            growth.raining = raining;
            (0..10).for_each(|_| growth.tick(&mut world, 10_000, 0));
            let wet = state(&format!("farmland[moisture={moisture}]"));
            assert_eq!(world.block(2, y - 1, 5), Some(wet));
            assert_eq!(world.block(12, y - 1, 5), Some(wet));
            assert_eq!(
                world.block(8, y - 1, 5),
                Some(state("farmland[moisture=0]"))
            );
        }
    }

    #[test]
    fn grass_spreads_under_the_open_sky_by_day_but_not_at_night() {
        let mut world = field([].into_iter());
        let y = world.surface_y();
        world.set_block(5, y - 1, 5, state("dirt"));
        let mut growth = growth(9);
        growth.surround([[0.0; 3]].into_iter());
        for (darkening, now) in [(7, "dirt"), (6, "grass_block")] {
            growth.darkening = darkening;
            (0..10).for_each(|_| growth.tick(&mut world, 10_000, 0));
            assert_eq!(world.block(5, y - 1, 5), Some(state(now)));
        }
    }

    #[test]
    fn a_huge_speed_holds_no_tick_up_and_every_section_gets_its_turn() {
        let mut world = field(square(1));
        let mut growth = growth(7);
        growth.surround([[0.0; 3]].into_iter());
        // A section gets little done while other tests take the processor, but it gets its turn.
        let mut still = square(1).collect::<Vec<_>>();
        for _ in 0..100 {
            let begun = Instant::now();
            growth.tick(&mut world, i32::MAX as u32, 1);
            assert!(begun.elapsed() < Duration::from_secs(2));
            let grew = |cell: &Cell, (cx, cz)| (cell.x >> 4, cell.z >> 4) == (cx, cz);
            still.retain(|&chunk| !growth.changed.iter().any(|cell| grew(cell, chunk)));
        }
        assert_eq!(still, []);
    }
}

#[cfg(test)]
mod cost {
    use super::super::plots::{blocks, state};
    use super::*;
    use mako_world_v774::Dimension;
    fn fresh() -> Growth {
        let config = ServerConfig {
            blocks: std::sync::Arc::new(blocks().clone()),
            ..ServerConfig::default()
        };
        Growth::new(&config, &BlockPhysicsTable::new(blocks()), 5)
    }
    fn measure(what: &str, world: &mut ServerWorld, speed: u32, radius: i32, ticks: u32) {
        let mut growth = fresh();
        growth.surround([[0.0; 3]].into_iter());
        let mut times = Vec::new();
        let mut changed = 0;
        for _ in 0..ticks {
            let begun = Instant::now();
            growth.tick(world, speed, radius);
            times.push(begun.elapsed());
            changed += growth.changed.len();
            world.take_changed();
        }
        let mean = times.iter().sum::<Duration>() / ticks;
        times.sort();
        println!(
            "{what} speed {speed} radius {radius}: mean {mean:?}, median {:?}, 99 % {:?}, worst {:?}, {changed} changes in {ticks} ticks",
            times[times.len() / 2],
            times[times.len() * 99 / 100],
            times[times.len() - 1]
        );
    }
    #[test]
    fn cost() {
        for forget in [true, false, true, false] {
            crate::v774::world::FORGET.store(forget, std::sync::atomic::Ordering::Relaxed);
            for speed in [3, 100] {
                let ground = crate::v774::world::FlatBlocks::from_registry(blocks());
                let mut world = ServerWorld::flat(Dimension::OVERWORLD, ground);
                world.set_light_opacity(crate::v774::world::light_opacity(blocks()));
                let y = world.surface_y();
                let (wet, wheat) = (state("farmland[moisture=7]"), state("wheat"));
                for (x, z) in (-48i32..48).flat_map(|x| (-48i32..48).map(move |z| (x, z))) {
                    if x.rem_euclid(9) == 4 && z.rem_euclid(9) == 4 {
                        world.set_block(x, y - 1, z, state("water"));
                    } else {
                        world.set_block(x, y - 1, z, wet);
                        world.set_block(x, y, z, wheat);
                    }
                }
                for (x, z) in (-10i32..=10).flat_map(|x| (-10..=10).map(move |z| (x, z))) {
                    world.block(x * 16, 0, z * 16);
                }
                measure(
                    &format!("field, forgets all {forget}"),
                    &mut world,
                    speed,
                    10,
                    if speed == 3 { 1000 } else { 100 },
                );
            }
        }
        for radius in [10, 32] {
            let mut world = ServerWorld::generated_current(Dimension::OVERWORLD, blocks(), 5);
            world.set_light_opacity(crate::v774::world::light_opacity(blocks()));
            for (x, z) in (-radius..=radius).flat_map(|x| (-radius..=radius).map(move |z| (x, z))) {
                world.block(x * 16, 0, z * 16);
            }
            measure("land, first", &mut world, 3, radius, 1000);
            measure("land, later", &mut world, 3, radius, 1000);
        }
        panic!("shows the numbers");
    }
}
