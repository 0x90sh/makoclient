use mako_physics::has_solid_top;
use mako_world::{BlockState, ItemStack, SectionPos, World};

use super::rng::Rng;
use super::tiles::{CHEST_SLOTS, LocalTiles};

const CHEST: u16 = 54;
const CHEST_NORTH: u8 = 2;
const TORCH: u16 = 50;
const TORCH_STANDING: u8 = 5;
const LEAVES: [u16; 2] = [18, 161];
const GLASS: u16 = 20;
const TALL_GRASS: u16 = 31;
const DEAD_BUSH: u16 = 32;
const SNOW_LAYER: u16 = 78;
const STAINED_GLASS: u16 = 95;
const SEARCH: i32 = 8;
const ROLLS: usize = 10;
const SIDES: [[i32; 2]; 4] = [[1, 0], [-1, 0], [0, 1], [0, -1]];

struct Loot {
    item: u16,
    damage: i16,
    min: u32,
    max: u32,
    weight: u32,
}

const fn loot(item: u16, damage: i16, min: u32, max: u32, weight: u32) -> Loot {
    Loot {
        item,
        damage,
        min,
        max,
        weight,
    }
}

const LOOT: [Loot; 10] = [
    loot(297, 0, 2, 3, 3),
    loot(260, 0, 2, 3, 5),
    loot(280, 0, 1, 3, 10),
    loot(5, 0, 1, 3, 10),
    loot(17, 0, 1, 3, 10),
    loot(162, 0, 1, 3, 10),
    loot(275, 0, 1, 1, 3),
    loot(271, 0, 1, 1, 5),
    loot(274, 0, 1, 1, 3),
    loot(270, 0, 1, 1, 5),
];

fn is_free(block: BlockState) -> bool {
    block == BlockState::AIR
        || matches!(block.id(), TALL_GRASS | DEAD_BUSH)
        || (block.id() == SNOW_LAYER && block.meta() & 7 == 0)
}

fn floor(world: &World, x: i32, z: i32) -> Option<i32> {
    let top = (0..256).rev().find(|&y| !is_free(world.block(x, y, z)))?;
    let id = world.block(x, top, z).id();
    let supports = has_solid_top(world, [x, top, z]) || matches!(id, GLASS | STAINED_GLASS);
    (supports && !LEAVES.contains(&id) && top < 254).then_some(top)
}

fn spot(world: &World, spawn: [f64; 3]) -> Option<[i32; 3]> {
    let (sx, sz) = (spawn[0].floor() as i32, spawn[2].floor() as i32);
    for radius in 1..=SEARCH {
        for dz in -radius..=radius {
            for dx in -radius..=radius {
                if dx.abs().max(dz.abs()) != radius {
                    continue;
                }
                let (x, z) = (sx + dx, sz + dz);
                if let Some(top) = floor(world, x, z) {
                    return Some([x, top + 1, z]);
                }
            }
        }
    }
    None
}

pub fn contents(rng: &mut Rng) -> Vec<Option<ItemStack>> {
    let total: u32 = LOOT.iter().map(|entry| entry.weight).sum();
    let mut slots = vec![None; CHEST_SLOTS];
    for _ in 0..ROLLS {
        let mut pick = rng.below(total);
        let Some(entry) = LOOT.iter().find(|entry| {
            if pick < entry.weight {
                true
            } else {
                pick -= entry.weight;
                false
            }
        }) else {
            continue;
        };
        let count = rng.between(entry.min, entry.max) as u8;
        let slot = rng.below(CHEST_SLOTS as u32) as usize;
        slots[slot] = Some(ItemStack::new(entry.item, count, entry.damage));
    }
    slots
}

pub fn place(
    world: &mut World,
    tiles: &mut LocalTiles,
    spawn: [f64; 3],
    rng: &mut Rng,
    dirty: &mut Vec<SectionPos>,
) -> Option<[i32; 3]> {
    let at = spot(world, spawn)?;
    world.set_block_lit(
        at[0],
        at[1],
        at[2],
        BlockState::new(CHEST, CHEST_NORTH),
        dirty,
    );
    tiles.set_chest(at, &contents(rng));
    for [dx, dz] in SIDES {
        let (x, z) = (at[0] + dx, at[2] + dz);
        if is_free(world.block(x, at[1], z)) && floor(world, x, z) == Some(at[1] - 1) {
            world.set_block_lit(x, at[1], z, BlockState::new(TORCH, TORCH_STANDING), dirty);
        }
    }
    Some(at)
}

#[cfg(test)]
mod tests {
    use mako_world::{Column, ColumnPos};

    use super::*;

    fn ground(height: i32) -> World {
        let mut world = World::new();
        for cx in -1..=1 {
            for cz in -1..=1 {
                world.insert_column(ColumnPos { x: cx, z: cz }, Column::empty());
            }
        }
        for x in -16..32 {
            for z in -16..32 {
                for y in 0..=height {
                    world.set_block(x, y, z, BlockState::new(if y == height { 2 } else { 3 }, 0));
                }
            }
        }
        world
    }

    #[test]
    fn glass_holds_the_chest_and_torches() {
        for glass in [GLASS, STAINED_GLASS] {
            let mut world = ground(4);
            for x in -16..32 {
                for z in -16..32 {
                    world.set_block(x, 4, z, BlockState::new(glass, 0));
                }
            }
            let mut tiles = LocalTiles::default();
            let at = place(
                &mut world,
                &mut tiles,
                [0.5, 5.0, 0.5],
                &mut Rng::new(3),
                &mut Vec::new(),
            )
            .expect("a place for the chest");
            assert_eq!(world.block(at[0], 5, at[2]).id(), CHEST);
            assert_eq!(world.block(at[0] + 1, 5, at[2]).id(), TORCH);
        }
    }

    #[test]
    fn a_snow_layer_makes_room_for_the_chest_and_torches() {
        let mut world = ground(4);
        for x in -16..32 {
            for z in -16..32 {
                world.set_block(x, 5, z, BlockState::new(SNOW_LAYER, 0));
            }
        }
        let mut tiles = LocalTiles::default();
        let at = place(
            &mut world,
            &mut tiles,
            [0.5, 5.0, 0.5],
            &mut Rng::new(3),
            &mut Vec::new(),
        )
        .expect("a place for the chest");
        assert_eq!(at[1], 5);
        assert_eq!(world.block(at[0], 5, at[2]).id(), CHEST);
        for [dx, dz] in SIDES {
            assert_eq!(world.block(at[0] + dx, 5, at[2] + dz).id(), TORCH);
        }
    }

    #[test]
    fn the_chest_stands_next_to_spawn_with_torches_around_it() {
        let mut world = ground(4);
        let mut tiles = LocalTiles::default();
        let mut dirty = Vec::new();
        let at = place(
            &mut world,
            &mut tiles,
            [0.5, 5.0, 0.5],
            &mut Rng::new(1),
            &mut dirty,
        )
        .expect("placed");
        assert_eq!(at[1], 5);
        assert_eq!(at[0].abs().max(at[2].abs()), 1);
        assert_eq!(world.block(at[0], at[1], at[2]).id(), CHEST);
        let torches = SIDES
            .iter()
            .filter(|[dx, dz]| world.block(at[0] + dx, at[1], at[2] + dz).id() == TORCH)
            .count();
        assert_eq!(torches, 4);
        assert!(tiles.chest(at).iter().any(Option::is_some));
        assert!(!dirty.is_empty());
    }

    #[test]
    fn no_chest_without_solid_ground_nearby() {
        let mut world = ground(4);
        for x in -16..32 {
            for z in -16..32 {
                for y in 0..=4 {
                    world.set_block(x, y, z, BlockState::new(9, 0));
                }
            }
        }
        let placed = place(
            &mut world,
            &mut LocalTiles::default(),
            [0.5, 5.0, 0.5],
            &mut Rng::new(1),
            &mut Vec::new(),
        );
        assert_eq!(placed, None);
    }

    #[test]
    fn ten_rolls_use_the_starter_table() {
        let allowed: Vec<u16> = LOOT.iter().map(|entry| entry.item).collect();
        for seed in 0..50 {
            let slots = contents(&mut Rng::new(seed));
            let filled: Vec<_> = slots.iter().flatten().collect();
            assert!((1..=ROLLS).contains(&filled.len()));
            for stack in filled {
                let entry = LOOT.iter().find(|e| e.item == stack.item).expect("item");
                assert!(allowed.contains(&stack.item));
                assert!((entry.min..=entry.max).contains(&u32::from(stack.count)));
            }
        }
    }
}
