//! The light of single cells as the rules of our own server ask for it (`ServerWorld::sky_light` and
//! `block_light`), against the light the real 1.21.11 client held: `traces/1.21.11-relight` (oracle
//! run 50966932079) and `traces/1.21.11-hand-light` (53166245395).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use mako_integrated_server::v774::{FlatBlocks, ServerWorld, light_opacity};
use mako_world_v774::Dimension;
use serde_json::Value;

mod game_blocks;
mod real_light;

use real_light::{NETHER, OVERWORLD, recorded, runs, steps};

/// Compares both kinds of light in one cell.
fn compare(
    wrong: &mut Vec<String>,
    server: &mut ServerWorld,
    step: &str,
    [x, y, z]: [i32; 3],
    real: (Option<u32>, u32),
) {
    let ours = (
        server.sky_light(x, y, z).map(u32::from),
        server.block_light(x, y, z).map(u32::from),
    );
    if real.0.is_some() && ours.0 != real.0 || ours.1 != Some(real.1) {
        wrong.push(format!("{step}, {x} {y} {z}: real {real:?}, ours {ours:?}"));
    }
}

fn assert_same(wrong: &[String], of: usize) {
    let first = &wrong[..wrong.len().min(8)];
    assert!(
        wrong.is_empty(),
        "{} of {of} cells: {first:#?}",
        wrong.len()
    );
}

/// The world has answered for every cell before a step changes blocks, so an answer that is kept
/// too long is wrong here. Sky light crosses the borders of chunks in the steps with an open roof.
#[test]
fn every_cell_of_the_recorded_steps_has_the_real_light() {
    let blocks = game_blocks::game().unwrap().registry;
    let (_, mut server) = recorded(OVERWORLD, Dimension::OVERWORLD, &blocks);
    let (mut wrong, mut count) = (Vec::new(), 0);
    for (name, boxes) in steps() {
        for real in &boxes {
            for ([x, y, z], &state) in real.cells().zip(&real.states) {
                if server.block(x, y, z) != Some(state) {
                    assert!(server.set_block(x, y, z, state));
                }
            }
        }
        for real in &boxes {
            for (at, (&sky, &block)) in real.cells().zip(real.sky.iter().zip(&real.block)) {
                count += 1;
                compare(&mut wrong, &mut server, name, at, (Some(sky), block));
            }
        }
    }
    assert_same(&wrong, count);
}

/// Natural ground full of lava, fire and glowstone: the four chunks with all neighbours recorded.
#[test]
fn the_nether_has_the_real_block_light_cell_by_cell() {
    let blocks = game_blocks::game().unwrap().registry;
    let dimension = Dimension::NETHER;
    let (real, mut server) = recorded(NETHER, dimension, &blocks);
    let (mut wrong, mut count) = (Vec::new(), 0);
    for (cx, cz) in [(249, -1), (250, -1), (249, 0), (250, 0)] {
        for y in -16..dimension.height as i32 + 16 {
            for i in 0..256 {
                let at = [cx * 16 + (i & 15), y, cz * 16 + (i >> 4)];
                let light = real.block_light(at[0], at[1], at[2]).unwrap();
                count += 1;
                compare(
                    &mut wrong,
                    &mut server,
                    "nether",
                    at,
                    (None, u32::from(light)),
                );
            }
        }
    }
    assert_same(&wrong, count);
    assert_eq!(server.block_light(251 * 16, 40, 0), None, "no neighbours");
}

/// Blocks placed and broken by hand, and a furnace that turns on and off. Our floor lies 64 blocks
/// lower.
#[test]
fn light_after_blocks_change_by_hand() {
    const LOWER: i32 = 64;
    /// Dug into a section that the real server had sent without sky light (`hand_light_1211.rs`).
    const HOLE: [i32; 3] = [6, 3, 8];
    const TORCH: [i32; 3] = [8, 4, 10];
    const STONE: [i32; 3] = [8, 4, 6];
    const FURNACE: [i32; 3] = [12, 4, 12];
    let blocks = game_blocks::game().unwrap().registry;
    let named = |name: &str| blocks.default_state(name).unwrap();
    let burning = blocks
        .with_property(named("minecraft:furnace"), "lit", "true")
        .unwrap();
    let mut server = ServerWorld::flat(Dimension::OVERWORLD, FlatBlocks::from_registry(&blocks));
    server.set_light_opacity(light_opacity(&blocks));
    for chunk in 0..25 {
        server.block((chunk % 5 - 2) * 16, 0, (chunk / 5 - 2) * 16);
    }
    for at in [[12, 4, 8], [-3, 4, 8]] {
        assert!(server.set_block(at[0], at[1] - LOWER, at[2], named("minecraft:torch")));
    }
    let root = env!("CARGO_MANIFEST_DIR");
    let trace = std::fs::read(format!("{root}/traces/1.21.11-hand-light/hand_light.json"));
    let trace: Value = serde_json::from_slice(&trace.unwrap()).unwrap();
    let [x0, y0, z0, x1, y1, z1]: [i32; 6] = serde_json::from_value(trace["box"].clone()).unwrap();
    let changes = [
        ("before", FURNACE, named("minecraft:furnace")),
        ("torch_by_hand", TORCH, named("minecraft:torch")),
        ("floor_dug", HOLE, named("minecraft:air")),
        ("stone_by_hand", STONE, named("minecraft:stone")),
        ("stone_dug", STONE, named("minecraft:air")),
        ("torch_dug", TORCH, named("minecraft:air")),
        ("furnace_on", FURNACE, burning),
        ("furnace_off", FURNACE, named("minecraft:furnace")),
    ];
    let (mut wrong, mut count) = (Vec::new(), 0);
    let recorded = trace["steps"].as_array().unwrap();
    assert_eq!(recorded.len(), changes.len());
    for (real, (name, [x, y, z], state)) in recorded.iter().zip(changes) {
        assert_eq!(real["name"], name);
        assert!(server.set_block(x, y - LOWER, z, state));
        let layer = |kind: &str| runs(real[kind].as_str().unwrap(), "");
        let mut light = layer("sky").into_iter().zip(layer("block"));
        for y in y0..=y1 {
            for z in z0..=z1 {
                for x in x0..=x1 {
                    let (sky, block) = light.next().unwrap();
                    let sky = ([x, y, z] != HOLE).then_some(sky);
                    count += 1;
                    compare(
                        &mut wrong,
                        &mut server,
                        name,
                        [x, y - LOWER, z],
                        (sky, block),
                    );
                }
            }
        }
        assert!(light.next().is_none());
    }
    assert_same(&wrong, count);
}
