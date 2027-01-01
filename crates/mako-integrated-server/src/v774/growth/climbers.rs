//! Plants that grow upwards or along other blocks.

use super::{Cell, Ground, GrowthBlocks, Rule, Traits};

const CANE_RIPE: u8 = 15;
const CANE_HEIGHT: i32 = 3;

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

#[cfg(test)]
mod tests {
    use super::super::plots::{Map, compare, state};
    use super::super::random_tick;
    use super::*;

    const ROOT: Cell = Cell { x: 1, y: 1, z: 1 };

    fn tick(map: &mut Map, at: Cell) {
        let blocks = GrowthBlocks::new(super::super::plots::blocks());
        let state = map.block(at).unwrap();
        random_tick(&blocks, map, at, state);
    }

    #[test]
    fn cane_grows_as_in_the_real_game() {
        compare("B2", |_| true);
        compare("P7 climbers", |name| name.starts_with("sugar cane"));
    }

    #[test]
    fn cane_gets_older_with_every_tick_and_then_a_block_higher() {
        let mut map = Map::new(8);
        let cane = |age: u8| state(&format!("sugar_cane[age={age}]"));
        map.set(ROOT, cane(0));
        for (top, higher) in [(ROOT, true), (ROOT.up(1), true), (ROOT.up(2), false)] {
            for age in 0..16 {
                assert_eq!(map.block(top), Some(cane(if higher { age } else { 0 })));
                tick(&mut map, top);
            }
            assert_eq!(map.block(top), Some(cane(0)));
            let above = if higher { cane(0) } else { 0 };
            assert_eq!(map.block(top.up(1)), Some(above));
        }
        // Only the top one grows, and only into air.
        map.set(ROOT.up(2), state("stone"));
        for y in 0..2 {
            tick(&mut map, ROOT.up(y));
            assert_eq!(map.block(ROOT.up(y)), Some(cane(0)));
        }
    }
}
