//! Crops, stems with their fruit, berry bushes, cocoa and nether wart.

use mako_world_v774::BlockState;

use super::farmland::Soil;
use super::{Cell, Ground, GrowthBlocks, Random, Traits, WALLS};

/// What stands on farmland and grows there. Two states are the same plant when this is the same.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Crop {
    Wheat,
    Carrots,
    Potatoes,
    Beetroots,
    Torchflower,
    Pitcher,
    Melon,
    Pumpkin,
}

/// What a ripe stem makes.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Fruit {
    pub fruit: BlockState,
    /// The stem that looks to each of [`WALLS`].
    pub attached: [BlockState; 4],
}

const LIGHT: u8 = 9;
const PITCHER_LIGHT: u8 = 8;
const BERRIES: f64 = 1.0 / 5.0;
const COCOA: f64 = 1.0 / 5.0;
const WART: f64 = 1.0 / 10.0;
/// The ages at which a pitcher plant is two blocks high.
pub(super) const TALL_PITCHER: [u8; 2] = [3, 4];

impl Crop {
    pub(super) fn named(name: &str) -> Option<Self> {
        Some(match name {
            "wheat" => Self::Wheat,
            "carrots" => Self::Carrots,
            "potatoes" => Self::Potatoes,
            "beetroots" => Self::Beetroots,
            "torchflower_crop" => Self::Torchflower,
            "pitcher_crop" => Self::Pitcher,
            "melon_stem" => Self::Melon,
            "pumpkin_stem" => Self::Pumpkin,
            _ => return None,
        })
    }

    /// How often it takes the step that its soil allows.
    fn share(self) -> f64 {
        match self {
            Self::Beetroots | Self::Torchflower => 2.0 / 3.0,
            _ => 1.0,
        }
    }

    fn light(self) -> u8 {
        match self {
            Self::Pitcher => PITCHER_LIGHT,
            _ => LIGHT,
        }
    }
}

/// How good a place is: the soil below and around it, halved where the same plant crowds it. The
/// function was fitted to 30 measured fields (`growth.py`, `wheat` and `crops`).
fn speed(blocks: &GrowthBlocks, ground: &mut dyn Ground, at: Cell, crop: Crop) -> Option<f32> {
    let mut speed = 1.0;
    let (mut along_x, mut along_z, mut corner) = (false, false, false);
    for (x, z) in (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z))) {
        let soil = match blocks.of(ground.block(at.by(x, -1, z))?).soil {
            Soil::None => 0.0,
            Soil::Dry => 1.0,
            Soil::Wet => 3.0,
        };
        if (x, z) == (0, 0) {
            speed += soil;
            continue;
        }
        speed += soil / 4.0;
        if blocks.of(ground.block(at.by(x, 0, z))?).crop == Some(crop) {
            match (x, z) {
                (_, 0) => along_x = true,
                (0, _) => along_z = true,
                _ => corner = true,
            }
        }
    }
    if corner || along_x && along_z {
        speed /= 2.0;
    }
    Some(speed)
}

fn grows(
    blocks: &GrowthBlocks,
    ground: &mut dyn Ground,
    at: Cell,
    crop: Crop,
    random: Random<'_>,
) -> Option<()> {
    let chance = crop.share() / f64::from((25.0 / speed(blocks, ground, at, crop)?).floor() + 1.0);
    (random() < chance && ground.light(at) >= crop.light()).then_some(())
}

pub(super) fn crop(
    blocks: &GrowthBlocks,
    ground: &mut dyn Ground,
    at: Cell,
    here: Traits,
    random: Random<'_>,
) -> Option<()> {
    let crop = here.crop?;
    grows(blocks, ground, at, crop, random)?;
    let tall = TALL_PITCHER.iter().position(|&age| age == here.age + 1);
    if let Some(tall) = tall.filter(|_| crop == Crop::Pitcher) {
        let above = at.up(1);
        let there = blocks.of(ground.block(above)?);
        if !there.air && there.crop != Some(crop) {
            return None;
        }
        ground.set(above, blocks.pitcher_tops[tall]);
    }
    ground.set(at, here.next);
    Some(())
}

/// A ripe stem puts its fruit on one side. It tries no second one.
pub(super) fn fruit(
    blocks: &GrowthBlocks,
    ground: &mut dyn Ground,
    at: Cell,
    here: Traits,
    random: Random<'_>,
) -> Option<()> {
    let crop = here.crop?;
    grows(blocks, ground, at, crop, random)?;
    let side = (random() * 4.0) as usize & 3;
    let (x, z) = WALLS[side];
    let (to, below) = (at.by(x, 0, z), at.by(x, -1, z));
    let soil = blocks.of(ground.block(below)?);
    if !blocks.of(ground.block(to)?).air || !(soil.dirt || soil.soil != Soil::None) {
        return None;
    }
    let made = blocks.fruits[usize::from(crop == Crop::Pumpkin)];
    ground.set(to, made.fruit);
    ground.set(at, made.attached[side]);
    if soil.soil != Soil::None {
        // Farmland under a whole block is dirt.
        ground.set(below, blocks.dirt);
    }
    Some(())
}

pub(super) fn berries(
    ground: &mut dyn Ground,
    at: Cell,
    here: Traits,
    random: Random<'_>,
) -> Option<()> {
    (random() < BERRIES && ground.light(at.up(1)) >= LIGHT).then(|| ground.set(at, here.next))
}

pub(super) fn cocoa(
    ground: &mut dyn Ground,
    at: Cell,
    here: Traits,
    random: Random<'_>,
) -> Option<()> {
    (random() < COCOA).then(|| ground.set(at, here.next))
}

pub(super) fn wart(
    ground: &mut dyn Ground,
    at: Cell,
    here: Traits,
    random: Random<'_>,
) -> Option<()> {
    (random() < WART).then(|| ground.set(at, here.next))
}

#[cfg(test)]
mod tests {
    use super::super::WALL_NAMES;
    use super::super::plots::{Map, compare, state};
    use super::*;

    const AT: Cell = Cell { x: 5, y: 2, z: 5 };

    /// One wheat plant; `soil` and `plants` are the 3 by 3 cells below and around it, north first.
    fn field(soil: [&str; 3], plants: [&str; 3]) -> Map {
        let mut map = Map::new(6);
        for (z, x) in (0..3).flat_map(|z| (0..3).map(move |x| (z, x))) {
            let cell = AT.by(x - 1, 0, z - 1);
            let letter = |rows: [&str; 3]| rows[z as usize].as_bytes()[x as usize];
            let soil = match letter(soil) {
                b'w' => "farmland[moisture=7]",
                b'm' => "farmland[moisture=1]",
                b'd' => "farmland[moisture=0]",
                _ => "stone",
            };
            map.set(cell.up(-1), state(soil));
            match letter(plants) {
                b'w' => map.set(cell, state("wheat[age=3]")),
                b'r' => map.set(cell, state("wheat[age=7]")),
                b'c' => map.set(cell, state("carrots[age=2]")),
                _ => {}
            }
        }
        map.light_everywhere(15);
        map
    }

    /// The wheat in the middle grows when the number is below the chance and not when it is not.
    #[track_caller]
    fn one_in(wanted: f64, soil: [&str; 3], plants: [&str; 3]) {
        for (number, grown) in [(0.999 / wanted, true), (1.001 / wanted, false)] {
            let mut map = field(soil, plants);
            map.tick(AT, &[number]);
            let age = if grown { 4 } else { 3 };
            let found = map.block(AT).unwrap();
            assert_eq!(found, state(&format!("wheat[age={age}]")), "1/{wanted}");
        }
    }

    /// The table in the spec: what was measured is beside each row.
    #[test]
    fn the_soil_decides_how_fast_wheat_grows() {
        let alone = ["   ", " w ", "   "];
        for (chance, soil) in [
            (7.0, ["   ", " w ", "   "]),  // 7.0
            (7.0, ["   ", " m ", "   "]),  // 7, until it is dry
            (6.0, ["   ", "ww ", "   "]),  // 6.0
            (6.0, ["w  ", " w ", "   "]),  // 6.1
            (5.0, ["   ", "www", "   "]),  // 5.0
            (5.0, [" w ", "www", "   "]),  // 5.0
            (4.0, [" w ", "www", " w "]),  // 4.0
            (4.0, ["w w", " w ", "w w"]),  // 4.0
            (4.0, ["ww ", "www", " w "]),  // 4.0
            (3.0, ["www", "www", " w "]),  // 3.0
            (3.0, ["www", "www", "ww "]),  // 3.0
            (3.0, ["www", "www", "www"]),  // 3.0
            (5.0, ["ddd", "dwd", "ddd"]),  // 5.0
            (6.0, [" d ", "dwd", " d "]),  // 5.9
            (4.0, ["www", "wdw", "www"]),  // 4.0
            (6.0, [" w ", "wdw", " w "]),  // 5.8
            (13.0, ["   ", " d ", "   "]), // 12.8
            (12.0, ["   ", "dd ", "   "]), // 12.1
            (11.0, ["   ", "ddd", "   "]), // 10.6
            (9.0, [" d ", "ddd", " d "]),  // 9.4
            (9.0, ["d d", " d ", "d d"]),  // 8.9
            (7.0, ["ddd", "ddd", "ddd"]),  // 7.0
        ] {
            one_in(chance, soil, alone);
        }
    }

    #[test]
    fn the_same_plant_around_it_slows_it_down() {
        let wet = ["www"; 3];
        for (chance, plants) in [
            (3.0, ["   ", "www", "   "]), // 3.0
            (3.0, [" w ", " w ", " w "]), // 3.0
            (3.0, ["   ", "ww ", "   "]), // 3.0
            (6.0, [" w ", "ww ", "   "]), // 5.9
            (6.0, ["w  ", " w ", "   "]), // 6.0
            (6.0, ["w w", " w ", "w w"]), // 6.1
            (6.0, ["   ", "ww ", "  w"]), // 6.1
            (6.0, ["www", "www", "www"]), // 6.0
            (6.0, ["rrr", "rwr", "rrr"]),
            (3.0, ["ccc", "cwc", "ccc"]), // 3.0
            (3.0, [" w ", "cwc", " w "]), // 3.0
        ] {
            one_in(chance, wet, plants);
        }
        one_in(13.0, ["ddd"; 3], ["www"; 3]); // 13.2
        one_in(17.0, [" d ", "ddd", " d "], [" w ", "www", " w "]); // 17.2
    }

    #[test]
    fn beetroots_and_torchflowers_take_two_of_three_steps() {
        for (young, old) in [
            ("beetroots[age=2]", "beetroots[age=3]"),
            ("torchflower_crop[age=0]", "torchflower_crop[age=1]"),
            ("torchflower_crop[age=1]", "torchflower"),
        ] {
            for (number, now) in [(0.222, old), (0.223, young)] {
                let mut map = field(["www"; 3], ["   "; 3]);
                map.set(AT, state(young));
                map.tick(AT, &[number]);
                assert_eq!(map.block(AT), Some(state(now)));
            }
        }
    }

    #[test]
    fn crops_need_light() {
        for (plant, above, least) in [
            ("wheat[age=0]", 0, 9),
            ("melon_stem[age=0]", 0, 9),
            ("pitcher_crop[age=0,half=lower]", 0, 8),
            ("sweet_berry_bush[age=0]", 1, 9),
            ("cocoa[age=0,facing=north]", 0, 0),
            ("nether_wart[age=0]", 0, 0),
        ] {
            for light in 0..=15 {
                let mut map = field(["www"; 3], ["   "; 3]);
                map.light_everywhere(0);
                map.set_light(AT.up(above), light);
                map.set(AT, state(plant));
                map.tick(AT, &[0.0]);
                let grew = map.block(AT) != Some(state(plant));
                assert_eq!(grew, light >= least, "{plant} at {light}");
            }
        }
    }

    #[test]
    fn a_pitcher_plant_needs_room_for_its_second_half() {
        let half = |age: u8, half: &str| state(&format!("pitcher_crop[age={age},half={half}]"));
        let mut map = field(["www"; 3], ["   "; 3]);
        map.set(AT, half(0, "lower"));
        map.set(AT.up(1), state("stone"));
        for age in [1, 2, 2, 2] {
            map.tick(AT, &[0.0]);
            assert_eq!(map.block(AT), Some(half(age, "lower")));
        }
        assert_eq!(map.block(AT.up(1)), Some(state("stone")));
        map.set(AT.up(1), 0);
        for age in [3, 4] {
            map.tick(AT, &[0.0]);
            assert_eq!(map.block(AT), Some(half(age, "lower")));
            assert_eq!(map.block(AT.up(1)), Some(half(age, "upper")));
        }
        // Grown up: neither half asks for a number any more.
        map.tick(AT, &[]);
        map.tick(AT.up(1), &[]);
    }

    #[test]
    fn a_stem_puts_its_fruit_where_it_fits() {
        let ripe = state("pumpkin_stem[age=7]");
        for (ground, fits) in [
            ("farmland[moisture=7]", true),
            ("dirt", true),
            ("grass_block", true),
            ("moss_block", true),
            ("sand", false),
            ("dirt_path", false),
            ("gravel", false),
        ] {
            for (side, (x, z)) in WALLS.into_iter().enumerate() {
                let mut map = field(["www"; 3], ["   "; 3]);
                let to = AT.by(x, 0, z);
                map.set(to.up(-1), state(ground));
                map.set(AT, ripe);
                map.tick(AT, &[0.0, side as f64 / 4.0 + 0.1]);
                let side = WALL_NAMES[side];
                let attached = state(&format!("attached_pumpkin_stem[facing={side}]"));
                assert_eq!(
                    map.block(AT),
                    Some(if fits { attached } else { ripe }),
                    "{ground}"
                );
                assert_eq!(map.block(to), Some(if fits { state("pumpkin") } else { 0 }));
                let farmland = ground.starts_with("farmland");
                let now = if farmland { "dirt" } else { ground };
                assert_eq!(map.block(to.up(-1)), Some(state(now)));
            }
        }
        let mut map = field(["www"; 3], ["   "; 3]);
        map.set(AT, ripe);
        map.set(AT.by(0, 0, -1), state("short_grass"));
        map.tick(AT, &[0.0, 0.0]);
        assert_eq!(map.block(AT), Some(ripe));
    }

    #[test]
    fn the_other_chances_are_neither_higher_nor_lower() {
        // One in five, five and ten, and one in three for the stem in a field of wet soil.
        for (chance, plant, older) in [
            (0.2, "sweet_berry_bush[age=1]", "sweet_berry_bush[age=2]"),
            (0.2, "cocoa[age=1]", "cocoa[age=2]"),
            (0.1, "nether_wart[age=2]", "nether_wart[age=3]"),
        ] {
            for (number, grows) in [(chance * 0.999, true), (chance * 1.001, false)] {
                let mut map = field(["www"; 3], ["   "; 3]);
                map.set(AT, state(plant));
                map.tick(AT, &[number]);
                let now = if grows { older } else { plant };
                assert_eq!(map.block(AT), Some(state(now)), "{number}");
            }
        }
        let ripe = state("melon_stem[age=7]");
        let mut map = field(["www"; 3], ["   "; 3]);
        map.set(AT, ripe);
        map.tick(AT, &[0.3334]);
        assert_eq!(map.block(AT), Some(ripe));
        map.tick(AT, &[0.3333, 0.1]);
        assert_eq!(map.block(AT.by(0, 0, -1)), Some(state("melon")));
    }

    #[test]
    fn crops_stems_and_bushes_grow_as_in_the_real_game() {
        compare("P2", |_| true);
    }
}
