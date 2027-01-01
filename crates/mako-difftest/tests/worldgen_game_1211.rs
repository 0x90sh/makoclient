#![allow(clippy::expect_used)]

//! The game's own way to a vanilla world (`TerrainWorld`), with the data of the player's jar.
//! Needs `MAKO_WORLDGEN_JAR`, `MAKO_WORLDGEN_BIOME_PARAMS` and `MAKO_WORLDGEN_BLOCKS` (the
//! `blocks.json` report of the data generator). `v774_old_worlds` has the same without the jar.

use std::path::PathBuf;

use mako_integrated_server::v774::{GENERATORS, Generator, TerrainWorld, VanillaFiles};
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

fn open(files: &VanillaFiles, blocks: &BlockRegistry, number: u32) -> TerrainWorld {
    let wanted = |known: &&Generator| known.number == number;
    let makes = GENERATORS.iter().find(wanted).expect("generator").makes;
    TerrainWorld::made_by(makes, Dimension::OVERWORLD, blocks, Some(files), SEED).expect("world")
}

fn chunk(world: &mut TerrainWorld, (cx, cz): (i32, i32)) -> Vec<BlockState> {
    (-64..320)
        .flat_map(|y| (0..256).map(move |i| (cx * 16 + i % 16, y, cz * 16 + i / 16)))
        .map(|(x, y, z)| world.block(x, y, z).expect("block"))
        .collect()
}

#[test]
fn a_vanilla_world_has_the_same_features_in_any_order_of_visiting() {
    let Some((files, blocks)) = files() else {
        eprintln!("the game files are not set; skipping");
        return;
    };
    let wanted: Vec<(i32, i32)> = (-3..3)
        .flat_map(|z| (20..26).map(move |x| (x, z)))
        .collect();
    let mut bare = open(&files, &blocks, 3);
    let mut first = open(&files, &blocks, 4);
    let seen: Vec<_> = wanted.iter().map(|&at| chunk(&mut first, at)).collect();
    let placed: usize = wanted
        .iter()
        .zip(&seen)
        .map(|(&at, seen)| {
            let bare = chunk(&mut bare, at);
            bare.iter().zip(seen).filter(|(a, b)| a != b).count()
        })
        .sum();
    println!("{placed} blocks of features in {} chunks", wanted.len());
    assert!(placed > 0);

    let mut second = open(&files, &blocks, 4);
    for (&at, seen) in wanted.iter().zip(&seen).rev() {
        assert!(chunk(&mut second, at) == *seen, "{at:?} is different");
    }
    let mut third = open(&files, &blocks, 4);
    chunk(&mut third, (400, -300));
    assert!(chunk(&mut third, wanted[17]) == seen[17], "alone");
}

#[test]
fn the_player_starts_on_solid_ground() {
    let Some((files, blocks)) = files() else {
        eprintln!("the game files are not set; skipping");
        return;
    };
    let mut world = open(&files, &blocks, 4);
    let (x, y, z) = world.spawn_block();
    let [below, feet, head] = [y - 1, y, y + 1].map(|y| world.block(x, y, z).expect("block"));
    let ground = blocks.block_name(below).expect("name");
    assert!(!blocks.is_air(below) && !["minecraft:water", "minecraft:lava"].contains(&ground));
    assert!(blocks.is_air(feet) && blocks.is_air(head));
}
