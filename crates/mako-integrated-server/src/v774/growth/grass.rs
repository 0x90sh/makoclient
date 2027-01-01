//! Grass and mycelium spread over dirt and die under what covers them, as nylium does.

use mako_world_v774::BlockState;

use super::super::commands::Sky;
use super::{Cell, Ground, GrowthBlocks, Random, Rule, Traits};

const LIGHT: u8 = 9;
const TRIES: u32 = 4;
/// Each try looks at one cell of 3 by 3, from three below the block to one above it.
const AROUND: f64 = 3.0 * 3.0 * 5.0;

pub(super) fn grass(
    blocks: &GrowthBlocks,
    ground: &mut dyn Ground,
    at: Cell,
    here: Traits,
    random: Random<'_>,
) -> Option<()> {
    let above = at.up(1);
    if blocks.of(ground.block(above)?).smothers_grass {
        ground.set(at, here.next);
        return Some(());
    }
    let turf = blocks.turf[usize::from(here.rule == Rule::Mycelium)];
    let mut lit = false;
    for _ in 0..TRIES {
        let cell = (random() * AROUND) as i32;
        let to = at.by(cell % 3 - 1, cell / 9 - 3, cell / 3 % 3 - 1);
        if ground.block(to) != Some(blocks.dirt) {
            continue;
        }
        let Some(cover) = ground.block(to.up(1)) else {
            continue;
        };
        let cover = blocks.of(cover);
        if cover.smothers_grass || cover.fluid {
            continue;
        }
        // Light costs the most, and only the block that spreads needs it.
        lit = lit || ground.light_now(above) >= LIGHT;
        if !lit {
            return None;
        }
        ground.set(to, turf[usize::from(cover.snow)]);
    }
    Some(())
}

pub(super) fn nylium(
    blocks: &GrowthBlocks,
    ground: &mut dyn Ground,
    at: Cell,
    here: Traits,
) -> Option<()> {
    let above = ground.block(at.up(1))?;
    blocks
        .of(above)
        .smothers_nylium
        .then(|| ground.set(at, here.next))
}

/// From which hour on a thunderstorm takes how many levels from the light of the sky, for plants.
const STORM: [(i64, u8); 13] = [
    (0, 6),
    (1_000, 5),
    (12_000, 6),
    (12_300, 7),
    (12_700, 8),
    (13_000, 9),
    (13_400, 10),
    (13_700, 11),
    (22_400, 10),
    (22_700, 9),
    (23_100, 8),
    (23_400, 7),
    (23_800, 6),
];
const DAY: i64 = 24_000;

/// How many levels the hour and the weather take from the light of the sky. In a thunderstorm
/// monsters go by another number.
pub(crate) fn darkening(time_of_day: i64, sky: Sky) -> u8 {
    if sky != Sky::Thunder {
        return super::super::mobs::darkening(time_of_day, sky) as u8;
    }
    let time = time_of_day.rem_euclid(DAY);
    let begun = STORM.partition_point(|&(from, _)| from <= time);
    STORM[begun.saturating_sub(1)].1
}

/// What the block above does to grass or nylium.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Cover {
    pub smothers_grass: bool,
    pub smothers_nylium: bool,
}

impl Cover {
    /// Grass and nylium die where no light comes into them through the block above. A single layer
    /// of snow does not harm grass, but standing and falling water and lava do.
    pub(super) fn of(
        registry: &mako_world_v774::BlockRegistry,
        grass: BlockState,
        above: BlockState,
    ) -> Self {
        let table = mako_world_v774::light::LightTable::get();
        if !table.covers(registry.state_count()) {
            return Self::default();
        }
        const UP: usize = 1;
        let dark = table.profile(above).dampening == 15 || table.seals(grass, above, UP);
        let property = |key: &str| registry.property(above, key);
        let full_of_fluid = match registry.short_name(above) {
            Some("water" | "lava") => {
                let level = property("level").and_then(|level| level.parse::<u8>().ok());
                level.is_some_and(|level| level == 0 || level >= 8)
            }
            _ => mako_physics_v774::is_wet(registry, above),
        };
        let thin_snow =
            registry.short_name(above) == Some("snow") && property("layers") == Some("1");
        Self {
            smothers_grass: dark && !thin_snow || full_of_fluid,
            smothers_nylium: dark,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::plots::{Map, blocks, compare, state};
    use super::*;

    const AT: Cell = Cell { x: 5, y: 5, z: 5 };
    const SPREADING: [&str; 2] = ["grass_block", "mycelium"];
    const NYLIUM: [&str; 2] = ["crimson_nylium", "warped_nylium"];
    /// No cell around the block is hit: the middle of the 45 is the block itself.
    const MISS: [f64; 4] = [31.5 / 45.0; 4];

    /// The number with which a try hits this cell.
    fn hit(x: i32, y: i32, z: i32) -> f64 {
        (f64::from((y + 3) * 9 + (z + 1) * 3 + x + 1) + 0.5) / AROUND
    }

    fn after(ground: &str, above: &str) -> String {
        let mut map = Map::new(10);
        map.light_everywhere(15);
        map.set(AT, state(ground));
        map.set(AT.up(1), state(above));
        let spreads = SPREADING.contains(&ground);
        map.tick_at_most(AT, if spreads { &MISS } else { &[] });
        let found = map.block(AT).unwrap();
        blocks().short_name(found).unwrap().to_owned()
    }

    #[test]
    fn grass_and_mycelium_spread_and_die_as_in_the_real_game() {
        compare("P7 grass", |_| true);
    }

    /// The covers of run 53168370884, set `ground`, and what became of the four below them.
    #[test]
    fn only_what_lets_no_light_in_kills_grass() {
        for above in [
            "stone",
            "snow_block",
            "packed_ice",
            "mud",
            "soul_sand",
            "redstone_block",
            "sea_lantern",
            "tinted_glass",
            "farmland",
            "dirt_path",
            "oak_slab[type=bottom]",
            "oak_slab[type=double]",
            "oak_stairs[half=bottom]",
            "snow[layers=2]",
            "snow[layers=8]",
            "daylight_detector",
            "lectern",
            "enchanting_table",
        ] {
            for ground in SPREADING {
                assert_eq!(after(ground, above), "dirt", "{ground} under {above}");
            }
            for ground in NYLIUM {
                assert_eq!(after(ground, above), "netherrack", "{ground} under {above}");
            }
        }
        for above in [
            "air",
            "glass",
            "ice",
            "oak_leaves",
            "oak_slab[type=top]",
            "oak_stairs[half=top]",
            "slime_block",
            "honey_block",
            "beacon",
            "white_carpet",
            "chest",
            "anvil",
            "hopper",
            "cake",
            "composter",
            "cauldron",
            "cobblestone_wall",
            "oak_fence",
            "oak_trapdoor[half=top]",
            "scaffolding",
            "bamboo",
            "cobweb",
            "short_grass",
            "lightning_rod",
            "water[level=1]",
            "water[level=7]",
        ] {
            for ground in SPREADING.into_iter().chain(NYLIUM) {
                assert_eq!(after(ground, above), ground, "under {above}");
            }
        }
        for above in [
            "water[level=0]",
            "water[level=8]",
            "lava[level=0]",
            "oak_fence[waterlogged=true]",
        ] {
            assert_eq!(after("grass_block", above), "dirt", "under {above}");
            assert_eq!(after("mycelium", above), "dirt", "under {above}");
            assert_eq!(after("crimson_nylium", above), "crimson_nylium", "{above}");
        }
        assert_eq!(after("grass_block", "snow[layers=1]"), "grass_block");
        assert_eq!(after("mycelium", "snow[layers=1]"), "mycelium");
        assert_eq!(after("warped_nylium", "snow[layers=1]"), "netherrack");
    }

    #[test]
    fn grass_reaches_three_blocks_down_and_one_up() {
        let places = (-4..=2).flat_map(|y| (0..25).map(move |i| [i % 5 - 2, y, i / 5 - 2]));
        for [x, y, z] in places.filter(|place| *place != [0, 0, 0]) {
            let mut map = Map::new(12);
            map.light_everywhere(15);
            map.set(AT, state("grass_block"));
            let to = AT.by(x, y, z);
            map.set(to, state("dirt"));
            for cell in 0..45 {
                map.tick_at_most(AT, &[(f64::from(cell) + 0.5) / AROUND; 4]);
            }
            let reached = x.abs() <= 1 && z.abs() <= 1 && (-3..=1).contains(&y);
            // Dirt on top of the block smothers it, and dirt below it is covered.
            let wanted = if reached && (x, z) != (0, 0) || reached && y < -1 {
                "grass_block"
            } else {
                "dirt"
            };
            assert_eq!(map.block(to), Some(state(wanted)), "{x} {y} {z}");
        }
    }

    #[test]
    fn one_tick_tries_four_cells() {
        let mut map = Map::new(10);
        map.light_everywhere(15);
        map.set(AT, state("mycelium"));
        let around = [(-1, -1), (0, -1), (1, -1), (1, 0), (1, 1)];
        for (x, z) in around {
            map.set(AT.by(x, 0, z), state("dirt"));
        }
        map.set(AT.by(-1, 1, -1), state("snow[layers=1]"));
        map.tick(AT, &[0, 1, 2, 3].map(|i| hit(around[i].0, 0, around[i].1)));
        let found = around.map(|(x, z)| map.block(AT.by(x, 0, z)).unwrap());
        let plain = state("mycelium");
        let snowy = state("mycelium[snowy=true]");
        assert_eq!(found, [snowy, plain, plain, plain, state("dirt")]);
    }

    #[test]
    fn grass_takes_only_dirt_that_lies_free() {
        let spreads = |ground: &str, above: &str| {
            let mut map = Map::new(10);
            map.light_everywhere(15);
            map.set(AT, state("grass_block"));
            map.set(AT.by(1, 0, 0), state(ground));
            map.set(AT.by(1, 1, 0), state(above));
            map.tick(AT, &[hit(1, 0, 0); 4]);
            map.block(AT.by(1, 0, 0)) == Some(state("grass_block"))
        };
        assert!(spreads("dirt", "air") && spreads("dirt", "oak_fence"));
        for ground in [
            "coarse_dirt",
            "rooted_dirt",
            "podzol",
            "mud",
            "moss_block",
            "dirt_path",
            "farmland",
            "netherrack",
            "mycelium",
        ] {
            assert!(!spreads(ground, "air"), "{ground}");
        }
        for above in [
            "stone",
            "water[level=0]",
            "water[level=7]",
            "water[level=8]",
            "oak_fence[waterlogged=true]",
            "lava",
        ] {
            assert!(!spreads("dirt", above), "{above}");
        }
    }

    #[test]
    fn only_the_light_above_the_grass_counts() {
        for light in 0..=15 {
            let mut map = Map::new(10);
            map.light_everywhere(0);
            map.set_light(AT.up(1), light);
            map.set(AT, state("grass_block"));
            map.set(AT.by(0, 0, 1), state("dirt"));
            map.tick_at_most(AT, &[hit(0, 0, 1); 4]);
            let now = if light >= 9 { "grass_block" } else { "dirt" };
            assert_eq!(map.block(AT.by(0, 0, 1)), Some(state(now)), "{light}");
            assert_eq!(map.block(AT), Some(state("grass_block")));
        }
    }

    #[test]
    fn the_hour_darkens_the_sky_for_grass() {
        let level = |time, sky| 15 - darkening(time, sky);
        assert_eq!(level(6_000, Sky::Clear), 15);
        assert_eq!(level(18_000, Sky::Clear), 4);
        assert_eq!(level(6_000, Sky::Rain), 12);
        for (time, light) in [
            (0, 9),
            (999, 9),
            (1_000, 10),
            (11_900, 10),
            (12_000, 9),
            (12_300, 8),
            (18_000, 4),
            (22_400, 5),
            (23_999, 9),
            (24_000 + 6_000, 10),
        ] {
            assert_eq!(level(time, Sky::Thunder), light, "{time}");
        }
    }
}
