//! Plants that grow upwards, downwards or along other blocks.

use mako_world_v774::BlockState;

use super::{Cell, Ground, GrowthBlocks, Random, Rule, Traits, WALLS};

const CANE_RIPE: u8 = 15;
const CANE_HEIGHT: i32 = 3;
const CACTUS_RIPE: u8 = 15;
const CACTUS_HEIGHT: i32 = 3;
/// The age at which a flower may appear, and how often it does on a low and on a full column.
const CACTUS_BLOOMS: u8 = 8;
const FLOWER: f64 = 0.1;
const FLOWER_ON_TOP: f64 = 0.25;
const BAMBOO: f64 = 1.0 / 3.0;
const BAMBOO_LIGHT: u8 = 9;
const BAMBOO_HEIGHT: i32 = 16;
/// From this height on each new block can be the last one.
const BAMBOO_MAY_END: i32 = 12;
const BAMBOO_ENDS: f64 = 1.0 / 4.0;
const KELP: f64 = 0.14;
const HANGING_VINES: f64 = 0.1;
const GLOW_BERRIES: f64 = 0.11;
const VINE: f64 = 1.0 / 4.0;
const VINE_TO_CEILING: f64 = 0.05;
/// A vine with so many others near it spreads only down.
const CROWD: u32 = 4;

/// How many blocks with this rule stand on each other, from `at` down; no more than `most` are
/// counted.
fn height(
    blocks: &GrowthBlocks,
    ground: &mut dyn Ground,
    at: Cell,
    rule: Rule,
    most: i32,
) -> Option<i32> {
    for below in 1..most {
        if blocks.of(ground.block(at.up(-below))?).rule != rule {
            return Some(below);
        }
    }
    Some(most)
}

pub(super) fn cane(
    blocks: &GrowthBlocks,
    ground: &mut dyn Ground,
    at: Cell,
    here: Traits,
) -> Option<()> {
    let above = at.up(1);
    if !blocks.of(ground.block(above)?).air
        || height(blocks, ground, at, here.rule, CANE_HEIGHT)? >= CANE_HEIGHT
    {
        return None;
    }
    if here.age == CANE_RIPE {
        ground.set(above, here.next);
    }
    ground.set(at, here.next);
    Some(())
}

pub(super) fn cactus(
    blocks: &GrowthBlocks,
    ground: &mut dyn Ground,
    at: Cell,
    here: Traits,
    random: Random<'_>,
) -> Option<()> {
    let above = at.up(1);
    if !blocks.of(ground.block(above)?).air {
        return None;
    }
    let full = height(blocks, ground, at, here.rule, CACTUS_HEIGHT)? >= CACTUS_HEIGHT;
    let mut stands_free = true;
    for (x, z) in WALLS {
        stands_free &= !blocks.of(ground.block(above.by(x, 0, z))?).hurts_cactus;
    }
    if here.age == CACTUS_RIPE {
        if full {
            return None;
        }
        ground.set(above, here.next);
        if !stands_free {
            ground.break_naturally(above);
        }
    } else if here.age == CACTUS_BLOOMS
        && stands_free
        && random() < if full { FLOWER_ON_TOP } else { FLOWER }
    {
        ground.set(above, blocks.cactus_flower);
    }
    ground.set(at, here.next);
    Some(())
}

/// Bamboo of one look: its `age`, `leaves` (none, small, large) and `stage`.
pub(super) type BambooLooks = [[[BlockState; 2]; 3]; 2];

/// The leaves of a block in a column of this height, counted from the top.
fn bamboo_leaves(height: i32, from_top: i32) -> usize {
    const NONE: usize = 0;
    const SMALL: usize = 1;
    const LARGE: usize = 2;
    match (height, from_top) {
        (2, 0) | (3, 0 | 1) | (4, 1 | 2) => SMALL,
        (4, 0) => LARGE,
        (5.., 0 | 1) => LARGE,
        (5.., 2) => SMALL,
        _ => NONE,
    }
}

pub(super) fn bamboo(
    blocks: &GrowthBlocks,
    ground: &mut dyn Ground,
    at: Cell,
    random: Random<'_>,
) -> Option<()> {
    let above = at.up(1);
    if !blocks.of(ground.block(above)?).air
        || random() >= BAMBOO
        || ground.light(above) < BAMBOO_LIGHT
    {
        return None;
    }
    let old = height(blocks, ground, at, Rule::Bamboo, BAMBOO_HEIGHT)?;
    let new = old + 1;
    if new > BAMBOO_HEIGHT {
        return None;
    }
    let ends = new == BAMBOO_HEIGHT || new >= BAMBOO_MAY_END && random() < BAMBOO_ENDS;
    let thick = &blocks.bamboo[usize::from(new >= 4)];
    for from_top in 0..new {
        let stage = usize::from(ends && from_top == 0);
        let state = thick[bamboo_leaves(new, from_top)][stage];
        ground.set(above.up(-from_top), state);
    }
    Some(())
}

/// Kelp, twisting, weeping and cave vines: the end moves on by a block and leaves a stem behind.
pub(super) fn tip(
    blocks: &GrowthBlocks,
    ground: &mut dyn Ground,
    at: Cell,
    here: Traits,
    random: Random<'_>,
) -> Option<()> {
    let (up, chance) = match here.rule {
        Rule::Kelp => (1, KELP),
        Rule::TwistingVines => (1, HANGING_VINES),
        _ => (-1, HANGING_VINES),
    };
    let to = at.up(up);
    let there = blocks.of(ground.block(to)?);
    let free = if here.rule == Rule::Kelp {
        there.water
    } else {
        there.air
    };
    if !free || random() >= chance {
        return None;
    }
    let bears = here.rule == Rule::CaveVines && random() < GLOW_BERRIES;
    ground.set(to, if bears { here.berried } else { here.next });
    ground.set(at, here.stem);
    Some(())
}

/// The faces of a vine as bits: one for each of [`WALLS`], and the ceiling.
pub(super) const CEILING: usize = 4;

/// The vine with these faces, by their bits.
pub(super) type Vines = [BlockState; 32];

/// Whether the block at `at` carries a vine beside it that holds on to this side.
fn holds(blocks: &GrowthBlocks, ground: &mut dyn Ground, at: Cell, side: usize) -> Option<bool> {
    Some(blocks.of(ground.block(at)?).holds_vines >> side & 1 == 1)
}

fn beside(at: Cell, side: usize) -> Cell {
    let (x, z) = WALLS[side];
    at.by(x, 0, z)
}

fn is_crowded(blocks: &GrowthBlocks, ground: &mut dyn Ground, at: Cell) -> Option<bool> {
    // The vine itself is one of them.
    let mut others = CROWD + 1;
    for y in -1..=1 {
        for (x, z) in (-4..=4).flat_map(|x| (-4..=4).map(move |z| (x, z))) {
            if blocks.of(ground.block(at.by(x, y, z))?).rule == Rule::Vine {
                others -= 1;
                if others == 0 {
                    return Some(true);
                }
            }
        }
    }
    Some(false)
}

/// Each face on a wall is copied with an even chance.
fn half_of(faces: u8, random: Random<'_>) -> u8 {
    let walls = (0..WALLS.len()).filter(|side| faces >> side & 1 == 1);
    walls.fold(0, |copied, side| copied | u8::from(random() < 0.5) << side)
}

pub(super) fn vine(
    blocks: &GrowthBlocks,
    ground: &mut dyn Ground,
    at: Cell,
    here: Traits,
    random: Random<'_>,
) -> Option<()> {
    if random() >= VINE {
        return None;
    }
    // The walls, the ceiling, and down.
    let way = (random() * 6.0) as usize;
    let vine = |faces: u8| blocks.vines[usize::from(faces & 31)];
    if way < CEILING && here.faces >> way & 1 == 0 {
        return vine_sideways(blocks, ground, at, here, way, random);
    }
    if way == CEILING {
        let above = at.up(1);
        if holds(blocks, ground, above, CEILING)? {
            ground.set(at, vine(here.faces | 1 << CEILING));
            return Some(());
        }
        if blocks.of(ground.block(above)?).air {
            if is_crowded(blocks, ground, at)? {
                return None;
            }
            let mut faces = half_of(here.faces, random);
            for side in 0..WALLS.len() {
                if !holds(blocks, ground, beside(above, side), side)? {
                    faces &= !(1 << side);
                }
            }
            if faces != 0 {
                ground.set(above, vine(faces));
            }
            return Some(());
        }
    }
    let below = at.up(-1);
    let there = blocks.of(ground.block(below)?);
    if there.air || there.rule == Rule::Vine {
        let faces = there.faces | half_of(here.faces, random);
        if faces != there.faces {
            ground.set(below, vine(faces));
        }
    }
    Some(())
}

/// Into the cell on a side the vine has no face to, or around the corner there.
fn vine_sideways(
    blocks: &GrowthBlocks,
    ground: &mut dyn Ground,
    at: Cell,
    here: Traits,
    way: usize,
    random: Random<'_>,
) -> Option<()> {
    if is_crowded(blocks, ground, at)? {
        return None;
    }
    let vine = |side: usize| blocks.vines[1 << side];
    let to = beside(at, way);
    if !blocks.of(ground.block(to)?).air {
        if holds(blocks, ground, to, way)? {
            ground.set(at, blocks.vines[usize::from(here.faces & 31) | 1 << way]);
        }
        return Some(());
    }
    // To the right first, then to the left.
    let turns = [(way + 1) % 4, (way + 3) % 4];
    let turns = turns.map(|side| (here.faces >> side & 1 == 1).then_some(side));
    for side in turns.into_iter().flatten() {
        if holds(blocks, ground, beside(to, side), side)? {
            ground.set(to, vine(side));
            return Some(());
        }
    }
    let back = (way + 2) % 4;
    for side in turns.into_iter().flatten() {
        let corner = beside(to, side);
        if blocks.of(ground.block(corner)?).air && holds(blocks, ground, beside(at, side), back)? {
            ground.set(corner, vine(back));
            return Some(());
        }
    }
    if random() < VINE_TO_CEILING && holds(blocks, ground, to.up(1), CEILING)? {
        ground.set(to, vine(CEILING));
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::super::plots::{Map, blocks, compare, state};
    use super::*;

    const AT: Cell = Cell { x: 7, y: 5, z: 7 };
    const ROOT: Cell = Cell { x: 1, y: 1, z: 1 };

    #[test]
    fn cane_cactus_bamboo_kelp_and_vines_grow_as_in_the_real_game() {
        compare("B2", |_| true);
        compare("P7 climbers", |_| true);
    }

    #[test]
    fn cane_gets_older_with_every_tick_and_then_a_block_higher() {
        let mut map = Map::new(8);
        let cane = |age: u8| state(&format!("sugar_cane[age={age}]"));
        map.set(ROOT, cane(0));
        for (top, higher) in [(ROOT, true), (ROOT.up(1), true), (ROOT.up(2), false)] {
            for age in 0..16 {
                assert_eq!(map.block(top), Some(cane(if higher { age } else { 0 })));
                map.tick(top, &[]);
            }
            assert_eq!(map.block(top), Some(cane(0)));
            let above = if higher { cane(0) } else { 0 };
            assert_eq!(map.block(top.up(1)), Some(above));
        }
        // Only the top one grows, and only into air.
        map.set(ROOT.up(2), state("stone"));
        for y in 0..2 {
            map.tick(ROOT.up(y), &[]);
            assert_eq!(map.block(ROOT.up(y)), Some(cane(0)));
        }
    }

    fn cactus_of(height: i32, age: u8) -> (Map, Cell) {
        let mut map = Map::new(12);
        (0..height - 1).for_each(|y| map.set(ROOT.up(y), state("cactus")));
        let top = ROOT.up(height - 1);
        map.set(top, state(&format!("cactus[age={age}]")));
        (map, top)
    }

    #[test]
    fn a_cactus_blooms_or_gets_higher() {
        let cactus = |age: u8| Some(state(&format!("cactus[age={age}]")));
        for height in 1..=4 {
            let chance = if height < 3 { 0.1 } else { 0.25 };
            for (number, blooms) in [(chance - 0.001, true), (chance, false)] {
                let (mut map, top) = cactus_of(height, 7);
                map.tick(top, &[]);
                map.tick(top, &[number]);
                assert_eq!(map.block(top), cactus(9));
                let flower = if blooms { state("cactus_flower") } else { 0 };
                assert_eq!(map.block(top.up(1)), Some(flower), "{height}");
                map.tick(top, &[]);
                assert_eq!(map.block(top), cactus(if blooms { 9 } else { 10 }));
            }
            let (mut map, top) = cactus_of(height, 14);
            map.tick(top, &[]);
            map.tick(top, &[]);
            let grows = height < 3;
            assert_eq!(map.block(top), cactus(if grows { 0 } else { 15 }));
            let above = map.block(top.up(1));
            assert_eq!(above, if grows { cactus(0) } else { Some(0) });
        }
    }

    #[test]
    fn a_block_beside_it_breaks_the_new_cactus_and_lets_none_bloom() {
        for (name, harms) in [
            ("stone", true),
            ("glass", true),
            ("oak_fence", true),
            ("short_grass", false),
        ] {
            let (mut map, top) = cactus_of(1, 8);
            map.set(top.by(0, 1, -1), state(name));
            map.tick_at_most(top, &[0.0]);
            let bloomed = map.block(top.up(1)) == Some(state("cactus_flower"));
            assert_eq!(bloomed, !harms, "{name}");

            let (mut map, top) = cactus_of(1, 15);
            map.set(top.by(0, 1, -1), state(name));
            map.tick(top, &[]);
            assert_eq!(map.block(top), Some(state("cactus[age=0]")));
            let above = if harms { 0 } else { state("cactus") };
            assert_eq!(map.block(top.up(1)), Some(above), "{name}");
            let broken: &[_] = if harms { &[state("cactus")] } else { &[] };
            assert_eq!(map.broken, broken);
        }
    }

    #[test]
    fn a_bamboo_column_looks_as_its_height_wants() {
        let mut map = Map::new(20);
        map.light_everywhere(15);
        map.set(ROOT, state("bamboo_sapling"));
        map.tick(ROOT, &[0.334]);
        assert_eq!(map.block(ROOT), Some(state("bamboo_sapling")));
        for height in 2..=16 {
            let grows: &[f64] = match height {
                12..=15 => &[0.333, 0.25],
                _ => &[0.333],
            };
            map.tick(ROOT.up(height - 2), grows);
            let looks = match height {
                2 => "ns",
                3 => "nss",
                4 => "nssl",
                _ => "nnnnnnnnnnnnnsll",
            };
            let looks = &looks[looks.len() - height as usize..];
            for (y, leaves) in (0..).zip(looks.chars()) {
                let leaves = match leaves {
                    'n' => "none",
                    's' => "small",
                    _ => "large",
                };
                let age = u8::from(height >= 4);
                let stage = u8::from(height == 16 && y == 15);
                let wanted = format!("bamboo[age={age},leaves={leaves},stage={stage}]");
                assert_eq!(map.block(ROOT.up(y)), Some(state(&wanted)), "{height} {y}");
            }
        }
        map.tick(ROOT.up(15), &[]);
        assert_eq!(map.block(ROOT.up(16)), Some(0));
    }

    #[test]
    fn bamboo_needs_light_above_it_and_may_end_early() {
        for light in 0..=15 {
            let mut map = Map::new(20);
            map.set_light(ROOT.up(1), light);
            map.set(ROOT, state("bamboo_sapling"));
            map.tick(ROOT, &[0.0]);
            let grew = map.block(ROOT.up(1)) != Some(0);
            assert_eq!(grew, light >= 9, "{light}");
        }
        let mut map = Map::new(20);
        map.light_everywhere(15);
        (0..11).for_each(|y| map.set(ROOT.up(y), state("bamboo[age=1]")));
        map.tick(ROOT.up(10), &[0.0, 0.249]);
        let last = state("bamboo[age=1,leaves=large,stage=1]");
        assert_eq!(map.block(ROOT.up(11)), Some(last));
        map.tick(ROOT.up(11), &[]);
    }

    #[test]
    fn kelp_and_hanging_vines_move_on_by_a_block() {
        for (tip, stem, up, free, chance) in [
            ("kelp", "kelp_plant", 1, "water[level=3]", 0.14),
            ("twisting_vines", "twisting_vines_plant", 1, "air", 0.1),
            ("weeping_vines", "weeping_vines_plant", -1, "air", 0.1),
        ] {
            let grown = |age: u8, number: &[f64], into: &str| {
                let mut map = Map::new(10);
                map.set(AT, state(&format!("{tip}[age={age}]")));
                map.set(AT.up(up), state(into));
                map.tick(AT, number);
                let after = [AT, AT.up(up)].map(|at| map.block(at).unwrap());
                if after[0] == state(stem) {
                    assert_eq!(after[1], state(&format!("{tip}[age={}]", age + 1)));
                    return true;
                }
                assert_eq!(after[1], state(into));
                false
            };
            assert!(grown(24, &[chance - 0.001], free), "{tip}");
            assert!(!grown(24, &[chance], free), "{tip}");
            assert!(!grown(25, &[], free), "{tip}");
            let others = ["stone", "short_grass", "seagrass", "light", "snow"];
            let wrong = if free == "air" { "water" } else { "air" };
            for into in others.into_iter().chain([wrong]) {
                assert!(!grown(3, &[], into), "{tip} into {into}");
            }
        }
    }

    #[test]
    fn glow_berries_hang_on_some_of_the_new_ends() {
        for had in [false, true] {
            for (number, bears) in [(0.109, true), (0.11, false)] {
                let mut map = Map::new(10);
                map.set(AT, state(&format!("cave_vines[age=4,berries={had}]")));
                map.tick(AT, &[0.099, number]);
                let stem = state(&format!("cave_vines_plant[berries={had}]"));
                assert_eq!(map.block(AT), Some(stem));
                let end = state(&format!("cave_vines[age=5,berries={bears}]"));
                assert_eq!(map.block(AT.up(-1)), Some(end));
            }
        }
    }

    #[test]
    fn a_hanging_propagule_ripens() {
        let propagule = |age: u8| state(&format!("mangrove_propagule[age={age},hanging=true]"));
        let mut map = Map::new(8);
        map.set(AT, propagule(0));
        for age in [1, 2, 3, 4, 4] {
            map.tick(AT, &[]);
            assert_eq!(map.block(AT), Some(propagule(age)));
        }
        let planted = state("mangrove_propagule[age=0,hanging=false]");
        map.set(AT, planted);
        map.tick(AT, &[]);
        assert_eq!(map.block(AT), Some(planted));
    }

    const GO: f64 = 0.249;
    const NORTH: f64 = 0.5 / 6.0;
    const EAST: f64 = 1.5 / 6.0;
    const SOUTH: f64 = 2.5 / 6.0;
    const WEST: f64 = 3.5 / 6.0;
    const UP: f64 = 4.5 / 6.0;
    const DOWN: f64 = 5.5 / 6.0;
    const YES: f64 = 0.499;
    const NO: f64 = 0.5;

    fn vine(faces: &str) -> BlockState {
        let faces: Vec<String> = faces
            .split(' ')
            .map(|face| format!("{face}=true"))
            .collect();
        state(&format!("vine[{}]", faces.join(",")))
    }

    /// A vine on the west side of its cell, with stone at these places around it.
    fn wall(stones: &[[i32; 3]]) -> Map {
        let mut map = Map::new(12);
        map.set(AT, vine("west"));
        for &[x, y, z] in stones {
            map.set(AT.by(x, y, z), state("stone"));
        }
        map
    }

    #[test]
    fn a_vine_moves_in_one_of_four_ticks() {
        let mut map = wall(&[[-1, 0, 0]]);
        map.tick(AT, &[0.25]);
        map.tick(AT, &[GO, DOWN, NO]);
        assert_eq!(map.block(AT.up(-1)), Some(0));
        map.tick(AT, &[GO, DOWN, YES]);
        assert_eq!(map.block(AT.up(-1)), Some(vine("west")));
        // Towards a side it has already it goes down as well, and adds to a vine there.
        map.set(AT, vine("west south"));
        map.tick(AT, &[GO, SOUTH, YES, NO]);
        assert_eq!(map.block(AT.up(-1)), Some(vine("west south")));
    }

    #[test]
    fn a_vine_follows_walls_and_corners() {
        // Along the wall, to the north.
        let mut map = wall(&[[-1, 0, 0], [-1, 0, -1]]);
        map.tick(AT, &[GO, NORTH]);
        assert_eq!(map.block(AT.by(0, 0, -1)), Some(vine("west")));
        // Around its end.
        let mut map = wall(&[[-1, 0, 0]]);
        map.tick(AT, &[GO, NORTH]);
        assert_eq!(map.block(AT.by(-1, 0, -1)), Some(vine("south")));
        // Into a corner it gets another face.
        let mut map = wall(&[[-1, 0, 0], [0, 0, -1]]);
        map.tick(AT, &[GO, NORTH]);
        assert_eq!(map.block(AT), Some(vine("west north")));
        // Away from everything, below a ceiling.
        for (number, reached) in [(0.049, true), (0.05, false)] {
            let mut map = wall(&[[-1, 0, 0], [1, 1, 0]]);
            map.tick(AT, &[GO, EAST, number]);
            let found = map.block(AT.by(1, 0, 0));
            assert_eq!(found, Some(if reached { vine("up") } else { 0 }));
        }
        // A fence carries none.
        let mut map = wall(&[[-1, 0, 0]]);
        map.set(AT.by(0, 0, -1), state("oak_fence"));
        map.tick(AT, &[GO, NORTH]);
        assert_eq!(map.block(AT), Some(vine("west")));
    }

    #[test]
    fn a_vine_climbs_where_something_holds_it() {
        let mut map = wall(&[[-1, 0, 0], [-1, 1, 0]]);
        map.tick(AT, &[GO, UP, NO]);
        assert_eq!(map.block(AT.up(1)), Some(0));
        map.tick(AT, &[GO, UP, YES]);
        assert_eq!(map.block(AT.up(1)), Some(vine("west")));
        let mut map = wall(&[[-1, 0, 0]]);
        map.tick(AT, &[GO, UP, YES]);
        assert_eq!(map.block(AT.up(1)), Some(0));
        let mut map = wall(&[[-1, 0, 0], [0, 1, 0]]);
        map.tick(AT, &[GO, UP]);
        assert_eq!(map.block(AT), Some(vine("west up")));
        // With a fence above it goes down instead.
        let mut map = wall(&[[-1, 0, 0]]);
        map.set(AT.up(1), state("oak_fence"));
        map.tick(AT, &[GO, UP, YES]);
        assert_eq!(map.block(AT.up(-1)), Some(vine("west")));
    }

    #[test]
    fn four_other_vines_near_it_only_let_it_go_down() {
        let spreads = |others: [[i32; 3]; 4]| {
            let mut map = wall(&[[-1, 0, 0], [-1, 0, -1]]);
            for [x, y, z] in others {
                map.set(AT.by(x, y, z), vine("east"));
            }
            map.tick_at_most(AT, &[GO, NORTH]);
            map.block(AT.by(0, 0, -1)) == Some(vine("west"))
        };
        assert!(!spreads([[4, 0, 0], [4, 1, 0], [4, -1, 4], [-4, 0, 4]]));
        assert!(spreads([[5, 0, 0], [4, 1, 0], [4, -1, 4], [-4, 0, 4]]));
        assert!(spreads([[4, 2, 0], [4, 1, 0], [4, -1, 4], [-4, 0, 4]]));
        let mut map = wall(&[[-1, 0, 0]]);
        for z in 0..4 {
            map.set(AT.by(3, 0, z), vine("east"));
        }
        map.tick(AT, &[GO, UP]);
        map.tick(AT, &[GO, DOWN, YES]);
        assert_eq!(map.block(AT.up(-1)), Some(vine("west")));
    }

    /// Every way a random tick can go for the vine at `at`: how likely it is, and what it leads to.
    fn each_way(map: &Map, at: Cell, mut found: impl FnMut(f64, &Map)) {
        // A number for each side of every limit that `vine` has, with its share.
        const FIRST: &[(f64, f64)] = &[(GO, 0.25), (0.25, 0.75)];
        const WAY: &[(f64, f64)] = &[
            (NORTH, 1.0 / 6.0),
            (EAST, 1.0 / 6.0),
            (SOUTH, 1.0 / 6.0),
            (WEST, 1.0 / 6.0),
            (UP, 1.0 / 6.0),
            (DOWN, 1.0 / 6.0),
        ];
        const LATER: &[(f64, f64)] = &[(0.049, 0.05), (YES, 0.45), (NO, 0.5)];
        let mut open = vec![(1.0, Vec::new())];
        while let Some((share, numbers)) = open.pop() {
            let mut after = map.clone();
            let asked = after.tick_with(at, &numbers);
            if asked == numbers.len() {
                found(share, &after);
                continue;
            }
            let next = match numbers.len() {
                0 => FIRST,
                1 => WAY,
                _ => LATER,
            };
            for &(number, part) in next {
                let numbers = numbers.iter().copied().chain([number]).collect();
                open.push((share * part, numbers));
            }
        }
    }

    /// The cells around `at` that changed, named as in the trace.
    fn changes(before: &mut Map, after: &mut Map, at: Cell) -> Vec<String> {
        let mut changes = Vec::new();
        for i in 0..125 {
            let [x, y, z] = [i % 5 - 2, i / 25 - 2, i / 5 % 5 - 2];
            let now = after.block(at.by(x, y, z));
            if now == before.block(at.by(x, y, z)) {
                continue;
            }
            let mut faces = ["east", "north", "south", "up", "west"].to_vec();
            faces.retain(|face| blocks().property(now.unwrap(), face) == Some("true"));
            changes.push(format!("{x} {y} {z} {}", faces.join("+")));
        }
        changes
    }

    /// The vines of `details` in `tools/server-probe/growth_more.py`, rebuilt here: after one
    /// random tick each, the real ones had gone nowhere else, and everywhere as often.
    #[test]
    fn a_vine_chooses_as_the_real_one_does() {
        let trace =
            include_str!("../../../../mako-difftest/traces/1.21.11-growth/vine_choices.json");
        let trace: serde_json::Value = serde_json::from_str(trace).unwrap();
        for (name, case) in trace["cases"].as_object().unwrap() {
            let mut map = match name.split_once(' ').unwrap() {
                ("above", above) => {
                    let mut map = wall(&[[-1, -1, 0], [-1, 0, 0], [-1, 1, 0]]);
                    map.set(AT.up(1), state(above));
                    map
                }
                ("second", rest) => {
                    let mut map = wall(&[[-1, 0, 0], [0, 0, 1]]);
                    for z in -2..if rest.ends_with('4') { 2 } else { -2 } {
                        map.set(AT.by(3, 0, z), vine("up"));
                        map.set(AT.by(3, 1, z), state("stone"));
                    }
                    map
                }
                (sides, rest) => {
                    let along_x = sides == "ns";
                    let mut map = Map::new(12);
                    let faces = if along_x { "north south" } else { "east west" };
                    map.set(AT, vine(faces));
                    for side in [-1, 1] {
                        let wall = rest == "both walls" || rest.starts_with("wall") && side == -1;
                        for along in if wall { -1..=1 } else { 0..=0 } {
                            let (x, z) = if along_x {
                                (along, side)
                            } else {
                                (side, along)
                            };
                            map.set(AT.by(x, 0, z), state("stone"));
                        }
                    }
                    map
                }
            };
            let mut ours = std::collections::BTreeMap::<String, f64>::new();
            let all = (0..125).map(|i| AT.by(i % 5 - 2, i / 25 - 2, i / 5 % 5 - 2));
            for at in all.collect::<Vec<_>>() {
                let here = map.block(at).unwrap();
                if blocks().short_name(here) != Some("vine") {
                    continue;
                }
                let mut before = map.clone();
                each_way(&map, at, |share, after| {
                    for change in changes(&mut before, &mut after.clone(), AT) {
                        *ours.entry(change).or_default() += share;
                    }
                });
            }
            let vines = case["vines"].as_f64().unwrap();
            let real = case["after_one_random_tick"].as_object().unwrap();
            assert!(
                ours.keys()
                    .eq(real.keys().collect::<std::collections::BTreeSet<_>>()),
                "{name}: {ours:?}, real {real:?}"
            );
            for (change, share) in &ours {
                let real = real[change].as_f64().unwrap() / vines;
                let chance = (share / vines).sqrt();
                assert!(
                    (share - real).abs() < 5.0 * chance + 0.01,
                    "{name}, {change}: {share:.3}, real {real:.3}"
                );
            }
        }
    }
}
