#![allow(clippy::expect_used)]

//! The game's own way to a vanilla world (`TerrainWorld`), with the data of the player's jar.
//! Needs `MAKO_WORLDGEN_JAR`, `MAKO_WORLDGEN_BIOME_PARAMS` and `MAKO_WORLDGEN_BLOCKS` (the
//! `blocks.json` report of the data generator).

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Instant;

use mako_integrated_server::v774::{TerrainWorld, VanillaFiles};
use mako_world_v774::{BlockRegistry, BlockState, Dimension};

const SEED: i64 = 5;

fn files() -> Option<(VanillaFiles, BlockRegistry)> {
    let path = |name| {
        let value = std::env::var_os(name).filter(|value| !value.is_empty())?;
        Some(PathBuf::from(value))
    };
    let files = VanillaFiles {
        jar: path("MAKO_WORLDGEN_JAR")?,
        biome_parameters: path("MAKO_WORLDGEN_BIOME_PARAMS")?,
    };
    let blocks = BlockRegistry::from_file(&path("MAKO_WORLDGEN_BLOCKS")?).expect("block report");
    Some((files, blocks))
}

fn open(files: &VanillaFiles, blocks: &BlockRegistry) -> TerrainWorld {
    TerrainWorld::vanilla(Dimension::OVERWORLD, files, blocks, SEED).expect("vanilla world")
}

fn chunk(world: &mut TerrainWorld, (cx, cz): (i32, i32)) -> Vec<BlockState> {
    (-64..320)
        .flat_map(|y| (0..256).map(move |i| (cx * 16 + i % 16, y, cz * 16 + i / 16)))
        .map(|(x, y, z)| world.block(x, y, z).expect("block"))
        .collect()
}

#[test]
fn a_vanilla_world_has_the_same_ores_in_any_order_of_visiting() {
    let Some((files, blocks)) = files() else {
        eprintln!("the game files are not set; skipping");
        return;
    };
    let wanted: Vec<(i32, i32)> = (-3..3)
        .flat_map(|z| (20..26).map(move |x| (x, z)))
        .collect();
    let started = Instant::now();
    let mut first = open(&files, &blocks);
    println!("opened in {} ms", started.elapsed().as_millis());
    let started = Instant::now();
    let seen: Vec<_> = wanted.iter().map(|&at| chunk(&mut first, at)).collect();
    println!(
        "{} chunks in {} ms",
        wanted.len(),
        started.elapsed().as_millis()
    );

    let mut count: BTreeMap<&str, usize> = BTreeMap::new();
    for state in seen.iter().flatten() {
        *count
            .entry(blocks.block_name(*state).expect("name"))
            .or_default() += 1;
    }
    println!("{count:?}");
    for ore in [
        "coal", "iron", "copper", "gold", "redstone", "lapis", "diamond",
    ] {
        let ore = format!("minecraft:{ore}_ore");
        assert!(count.contains_key(ore.as_str()), "no {ore}");
    }

    let mut second = open(&files, &blocks);
    for (&at, seen) in wanted.iter().zip(&seen).rev() {
        assert!(chunk(&mut second, at) == *seen, "{at:?} is different");
    }
    let mut third = open(&files, &blocks);
    chunk(&mut third, (400, -300));
    assert!(chunk(&mut third, wanted[17]) == seen[17], "alone");
}

#[test]
fn the_chunks_around_a_new_player() {
    let Some((files, blocks)) = files() else {
        eprintln!("the game files are not set; skipping");
        return;
    };
    let mut world = open(&files, &blocks);
    let started = Instant::now();
    for z in -8..=8 {
        for x in -8..=8 {
            assert!(world.block(x * 16, 0, z * 16).is_some());
        }
    }
    println!("17x17 chunks in {} ms", started.elapsed().as_millis());
    let started = Instant::now();
    for z in -8..=8 {
        world.block(9 * 16, 0, z * 16);
    }
    println!("17 more in {} ms", started.elapsed().as_millis());
}

#[test]
fn an_edit_is_the_only_difference_of_a_chunk() {
    let Some((files, blocks)) = files() else {
        eprintln!("the game files are not set; skipping");
        return;
    };
    let mut world = open(&files, &blocks);
    let gold = blocks.default_state("minecraft:gold_block").expect("gold");
    let (x, y, z) = (330, -40, 5);
    assert!(world.set_block(x, y, z, gold));
    chunk(&mut world, (21, 0));
    let changed = world.chunk_diff(x >> 4, z >> 4).expect("changed chunk");
    assert_eq!(changed.len(), 1);

    let mut again = open(&files, &blocks);
    assert!(again.apply_chunk(x >> 4, z >> 4, &changed));
    assert!(chunk(&mut again, (x >> 4, z >> 4)) == chunk(&mut world, (x >> 4, z >> 4)));
}

#[test]
fn the_player_starts_on_solid_ground() {
    let Some((files, blocks)) = files() else {
        eprintln!("the game files are not set; skipping");
        return;
    };
    let mut world = open(&files, &blocks);
    let (x, y, z) = world.spawn_block();
    let name = |world: &mut TerrainWorld, y| {
        let state = world.block(x, y, z).expect("block");
        blocks.block_name(state).expect("name").to_owned()
    };
    let below = name(&mut world, y - 1);
    assert!(!["minecraft:air", "minecraft:water", "minecraft:lava"].contains(&below.as_str()));
    assert!(blocks.is_air(world.block(x, y, z).expect("block")));
    assert!(blocks.is_air(world.block(x, y + 1, z).expect("block")));
}
