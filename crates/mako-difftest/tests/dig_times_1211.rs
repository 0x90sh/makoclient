//! How fast the real 1.21.11 client digs every block, by hand and with pickaxes of each tier. A
//! recording (`1.21.11-dig-times`) puts the blocks in front of the player one after the other and
//! holds the attack key for three ticks. `progress.txt` is what its traces say: the block, the held
//! item and the bits of the progress after each tick (fewer where the pause after the block before
//! was not over), or `broken` for a block that is gone at once.

use std::collections::BTreeSet;
use std::error::Error;

use mako_physics_v774::dig::{DigBlock, DigState, destroy_progress, hardness};
use mako_world_v774::Tool;
use serde_json::json;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

/// Every block of the game, as it listed them itself.
const BLOCKS: &str = include_str!("../traces/1.21.11-block-place-probe/blocks.txt");
const PROGRESS: &str = include_str!("../traces/1.21.11-dig-times/progress.txt");

/// The speeds and tiers of the Minecraft Wiki, as in `digging_1211`.
fn tool(item: &str) -> Result<Option<Tool>> {
    let Some((tier, kind)) = item.split_once('_') else {
        return Ok(None);
    };
    let speed = match tier {
        "wooden" => 2.0,
        "stone" => 4.0,
        "iron" => 6.0,
        "diamond" => 8.0,
        _ => return Err(item.into()),
    };
    Ok(Some(Tool::from_component(&json!({"rules": [
        {"blocks": format!("#minecraft:incorrect_for_{tier}_tool"), "correct_for_drops": false},
        {"blocks": format!("#minecraft:mineable/{kind}"), "correct_for_drops": true, "speed": speed},
    ]}))))
}

fn ours(name: &str, item: &str) -> Result<Vec<String>> {
    let tool = tool(item)?;
    let step = destroy_progress(
        tool.as_ref(),
        &DigBlock::new(name, None),
        None,
        &DigState::default(),
    );
    if step >= 1.0 {
        return Ok(vec!["broken".into()]);
    }
    let mut list = Vec::new();
    let mut progress = 0.0f32;
    for _ in 0..3 {
        progress += step;
        if progress >= 1.0 {
            break;
        }
        list.push(format!("{:x}", progress.to_bits()));
    }
    Ok(list)
}

#[test]
fn every_block_is_dug_as_fast_as_the_real_client_digs_it() -> Result {
    let mut failures = Vec::new();
    let mut count = 0;
    for line in PROGRESS.lines() {
        let mut fields = line.split(' ');
        let (name, item) = (fields.next().ok_or(line)?, fields.next().ok_or(line)?);
        let theirs: Vec<&str> = fields.collect();
        let mut ours = ours(name, item)?;
        ours.truncate(theirs.len());
        count += 1;
        if ours != theirs {
            failures.push(format!("{name} with {item}: ours {ours:?} vs {theirs:?}"));
        }
    }
    assert!(count > 1500, "{count}");
    assert!(
        failures.is_empty(),
        "{} of {count}:\n{}",
        failures.len(),
        failures.join("\n")
    );
    Ok(())
}

/// A block without an entry is dug with a guess, and the block comes back.
#[test]
fn the_table_has_every_block_of_the_game() -> Result {
    let game: BTreeSet<&str> = BLOCKS
        .lines()
        .filter_map(|line| line.split('|').next())
        .collect();
    let missing: Vec<_> = game
        .iter()
        .filter(|name| hardness(name).is_none())
        .collect();
    assert!(missing.is_empty(), "{missing:?}");
    Ok(())
}

/// Cannot be hit, do not stay alone, or stand somewhere else in their cell (the propagule).
const LEFT_OUT: [&str; 21] = [
    "air",
    "mangrove_propagule",
    "water",
    "lava",
    "seagrass",
    "tall_seagrass",
    "piston_head",
    "moving_piston",
    "fire",
    "soul_fire",
    "nether_portal",
    "end_portal",
    "light",
    "end_gateway",
    "structure_void",
    "kelp",
    "kelp_plant",
    "void_air",
    "cave_air",
    "bubble_column",
    "test_instance_block",
];

#[test]
fn every_block_that_can_be_hit_was_dug() -> Result {
    let dug: BTreeSet<&str> = PROGRESS
        .lines()
        .filter_map(|line| line.split(' ').next())
        .collect();
    let left: Vec<&str> = BLOCKS
        .lines()
        .filter_map(|line| line.split('|').next())
        .filter(|name| !dug.contains(name))
        .collect();
    assert_eq!(left, LEFT_OUT);
    Ok(())
}
