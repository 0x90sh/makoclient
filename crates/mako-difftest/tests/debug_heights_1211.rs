//! Which blocks the height lines of the debug screen count, against the real 1.21.11 client.
//!
//! `1.21.11-shots-debug-lines/l02_heights` and `l06_heights_more` (oracle runs 52340086864 and
//! 52355970273) put one block after the other over the player and take a picture of the lines
//! `CH S: 9 M: 8 ML: 8` and `SH S: 9 O: 8 M: 8 ML: 8`. The lists below are read from those pictures.

#![allow(clippy::unwrap_used)]

use std::path::Path;

use mako_client_v774::v774_debug_counts::Counted;
use mako_physics_v774::BlockPhysicsTable;
use mako_world_v774::{BlockRegistry, BlockState};

/// Counted by the surface alone.
const SURFACE: &str = "snow snow[layers=2] snow[layers=5] snow[layers=8] powder_snow \
    scaffolding[distance=0] sweet_berry_bush ladder vine stone_button[face=floor] moss_carpet candle \
    big_dripleaf small_dripleaf flower_pot skeleton_skull end_rod cocoa[age=2] redstone_wire \
    repeater tripwire_hook structure_void end_portal azalea pink_petals dead_bush brown_mushroom \
    nether_portal white_carpet torch cobweb light short_grass";
/// Counted by all four.
const FLOOR: &str = "snow_block oak_sign oak_sign[waterlogged=true] pointed_dripstone iron_bars \
    oak_fence_gate[open=true] oak_fence_gate oak_trapdoor[open=true] oak_trapdoor \
    oak_door[half=lower] chest stone_pressure_plate cake turtle_egg amethyst_cluster lantern \
    iron_chain campfire bell white_banner white_bed conduit[waterlogged=false] lightning_rod \
    decorated_pot oak_slab[type=bottom] dirt_path honey_block oak_fence barrier";
/// Counted by all but the floor: what counts is the water or lava.
const FLUID: &str = "water lava rail[waterlogged=true] seagrass kelp sea_pickle[waterlogged=true]";
/// As [`FLOOR`], but not counted by the line's `ML`.
const LEAVES: &str = "oak_leaves[persistent=true] oak_leaves[persistent=true,waterlogged=true]";

/// The state with the properties that `text` names and the default ones besides.
fn state_of(blocks: &BlockRegistry, text: &str) -> BlockState {
    let (name, given) = text.split_once('[').unwrap_or((text, "]"));
    let default = blocks.default_state(name).expect(name);
    let given: Vec<_> = given
        .trim_end_matches(']')
        .split(',')
        .filter_map(|pair| pair.split_once('='))
        .collect();
    let same = |state: &BlockState| {
        blocks.block_name(*state) == blocks.block_name(default)
            && blocks
                .state(default)
                .unwrap()
                .properties
                .iter()
                .all(|(key, value)| {
                    let given = given.iter().find(|(name, _)| *name == &**key);
                    let wanted = given.map_or(&**value, |(_, value)| *value);
                    blocks.property(*state, key) == Some(wanted)
                })
    };
    (0..blocks.state_count() as u32).find(same).expect(text)
}

#[test]
fn the_heights_count_the_blocks_the_real_client_counts() {
    // Every block, and every state of many (oracle run 52119094109).
    let report = Path::new(env!("CARGO_MANIFEST_DIR")).join("traces/1.21.11-adventure/blocks.json");
    let blocks = BlockRegistry::from_file(&report).unwrap();
    let table = BlockPhysicsTable::new(&blocks);
    let mut wrong = Vec::new();
    for (list, [floor, motion, leaves]) in [
        (SURFACE, [false, false, false]),
        (FLOOR, [true, true, false]),
        (FLUID, [false, true, false]),
        (LEAVES, [true, true, true]),
    ] {
        for text in list.split_whitespace() {
            let ours = Counted::of(&blocks, &table, state_of(&blocks, text));
            let real = Counted {
                surface: true,
                floor,
                motion,
                leaves,
            };
            if ours != real {
                wrong.push(format!("{text}: ours {ours:?}, real {real:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
