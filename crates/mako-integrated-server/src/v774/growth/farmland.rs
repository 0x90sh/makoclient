//! Farmland: water and rain wet it, without them it dries and becomes dirt.

use super::{Cell, Ground, GrowthBlocks, Traits};

/// How far away water may be, at the height of the farmland or one above it.
const WATER_REACH: i32 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Soil {
    /// No farmland.
    #[default]
    None,
    Dry,
    /// Of any moisture.
    Wet,
}

pub(super) fn farmland(
    blocks: &GrowthBlocks,
    ground: &mut dyn Ground,
    at: Cell,
    here: Traits,
) -> Option<()> {
    let above = at.up(1);
    if ground.rain_on(above) || water_near(blocks, ground, at)? {
        ground.set(at, blocks.wet_farmland);
    } else if here.soil == Soil::Wet || !blocks.of(ground.block(above)?).keeps_farmland {
        ground.set(at, here.next);
    }
    Some(())
}

/// `None` when there is none in the chunks that are loaded.
fn water_near(blocks: &GrowthBlocks, ground: &mut dyn Ground, at: Cell) -> Option<bool> {
    let mut all_loaded = true;
    for y in 0..=1 {
        for x in -WATER_REACH..=WATER_REACH {
            for z in -WATER_REACH..=WATER_REACH {
                match ground.block(at.by(x, y, z)) {
                    Some(state) if blocks.of(state).wet => return Some(true),
                    Some(_) => {}
                    None => all_loaded = false,
                }
            }
        }
    }
    all_loaded.then_some(false)
}

#[cfg(test)]
mod tests {
    use super::super::plots::{Map, compare, state};
    use super::*;

    const AT: Cell = Cell { x: 7, y: 2, z: 7 };

    fn soil(moisture: u8) -> mako_world_v774::BlockState {
        state(&format!("farmland[moisture={moisture}]"))
    }

    #[test]
    fn farmland_gets_wet_and_dry_as_in_the_real_game() {
        compare("P6", |_| true);
    }

    #[test]
    fn dry_farmland_stays_only_under_what_grows_on_it() {
        for (above, stays) in [
            ("air", false),
            ("short_grass", false),
            ("wheat", true),
            ("carrots", true),
            ("potatoes", true),
            ("beetroots", true),
            ("torchflower_crop", true),
            ("torchflower", true),
            ("pitcher_crop", true),
            ("melon_stem", true),
            ("attached_melon_stem", true),
            ("pumpkin_stem", true),
            ("attached_pumpkin_stem", true),
        ] {
            let mut map = Map::new(6);
            map.set(AT, soil(2));
            map.set(AT.up(1), state(above));
            for moisture in [1, 0] {
                map.tick(AT, &[]);
                assert_eq!(map.block(AT), Some(soil(moisture)));
            }
            map.tick(AT, &[]);
            let now = if stays { soil(0) } else { state("dirt") };
            assert_eq!(map.block(AT), Some(now), "{above}");
        }
    }

    #[test]
    fn water_wets_a_square_of_nine_blocks() {
        for y in -1..=2 {
            for (x, z) in (-6..=6).flat_map(|x| (-6..=6).map(move |z| (x, z))) {
                if (x, y, z) == (0, 0, 0) {
                    continue;
                }
                let mut map = Map::new(6);
                map.set(AT, soil(0));
                map.set(AT.by(x, y, z), state("water[level=3]"));
                map.tick(AT, &[]);
                let wet = (0..=1).contains(&y) && x.abs() <= 4 && z.abs() <= 4;
                let now = if wet { soil(7) } else { state("dirt") };
                assert_eq!(map.block(AT), Some(now), "water at {x} {y} {z}");
            }
        }
    }

    #[test]
    fn everything_that_holds_water_wets() {
        for (name, wets) in [
            ("water[level=0]", true),
            ("water[level=8]", true),
            ("kelp", true),
            ("kelp_plant", true),
            ("seagrass", true),
            ("bubble_column", true),
            ("tube_coral", true),
            ("sea_pickle", true),
            ("oak_fence[waterlogged=true]", true),
            ("ice", false),
            ("frosted_ice", false),
            ("water_cauldron", false),
            ("lava", false),
        ] {
            let mut map = Map::new(6);
            map.set(AT, soil(3));
            map.set(AT.by(2, 0, 1), state(name));
            map.tick(AT, &[]);
            assert_eq!(
                map.block(AT),
                Some(soil(if wets { 7 } else { 2 })),
                "{name}"
            );
        }
    }

    #[test]
    fn rain_wets_farmland_at_once() {
        let mut map = Map::new(6);
        map.rain = true;
        map.set(AT, soil(0));
        map.tick(AT, &[]);
        assert_eq!(map.block(AT), Some(soil(7)));
    }
}
