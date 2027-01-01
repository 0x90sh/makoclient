//! Flint and steel and fire charges on blocks in an own world, against the real 1.21.11 server
//! (`traces/1.21.11-lighting`, asked by `tools/server-probe/hands.py`).

use std::collections::BTreeSet;

use mako_physics_v774::click;
use mako_world_v774::AIR;
use serde_json::{Value, json};

mod game_blocks;
mod own_clicks;
use own_clicks::{OwnWorld, Result, differences, report};

const CLICKS: &str = include_str!("../traces/1.21.11-lighting/clicks.jsonl");
/// The probe had these stand where they cannot, so they broke under the fire.
const BROKE: [&str; 14] = [
    "glow_lichen",
    "hanging_roots",
    "large_fern",
    "lilac",
    "moving_piston",
    "peony",
    "pitcher_plant",
    "rose_bush",
    "small_dripleaf",
    "spore_blossom",
    "sunflower",
    "tall_grass",
    "vault",
    "vine",
];

#[test]
fn fire_is_lit_as_on_a_real_server() -> Result {
    let (clicks, wrong) = differences(&mut OwnWorld::new()?, CLICKS)?;
    assert!(clicks > 1_500, "{clicks}");
    assert!(wrong.is_empty(), "{}", report(clicks, &wrong));
    Ok(())
}

/// The probe clicked with both on every block: where the record has no fire, nothing happens.
#[test]
fn no_fire_burns_on_other_blocks() -> Result {
    let mut own = OwnWorld::new()?;
    let mut lit = BTreeSet::new();
    for line in CLICKS.lines() {
        let record: Value = serde_json::from_str(line)?;
        for pair in record["pairs"].as_array().into_iter().flatten() {
            let pair = pair.as_str().ok_or("pair")?;
            lit.extend(pair.split(['>', '[']).next().map(str::to_string));
        }
    }
    let mut wrong = Vec::new();
    let mut clicks = 0;
    for state in 0..u32::try_from(own.blocks.state_count())? {
        let Some(block) = own.blocks.short_name(state).map(str::to_string) else {
            continue;
        };
        if own.blocks.default_state(&format!("minecraft:{block}")) != Some(state)
            || state == AIR
            || lit.contains(&block)
            || BROKE.contains(&block.as_str())
            || click(&own.blocks, state, Some("stick")).is_some()
            || block == "tnt"
        {
            continue;
        }
        for item in ["flint_and_steel", "fire_charge"] {
            clicks += 1;
            let found = own.click(&json!({ "blocks": { "0 0 0": block }, "item": item }))?;
            let kept = json!([item, 1, 0]);
            let fire = found.changes.values().any(|state| state.contains("fire["));
            if fire || found.hands[0] != kept {
                wrong.push(format!("{item} on {block}: {found:?}"));
            }
        }
    }
    assert!(clicks > 500, "{clicks}");
    assert!(wrong.is_empty(), "{}", report(clicks, &wrong));
    Ok(())
}
