//! Buckets, glass bottles and lily pads in an own world, against the real 1.21.11 server
//! (`traces/1.21.11-buckets`, asked by `tools/server-probe/hands.py`).

use std::collections::BTreeSet;

use mako_integrated_server::v774::Output;
use mako_physics_v774::{breaks_in_liquid, holds_water};
use mako_world_v774::AIR;
use serde_json::{Value, json};

mod game_blocks;
mod own_clicks;
use own_clicks::{OwnWorld, Result, differences, report};

const CLICKS: &str = include_str!("../traces/1.21.11-buckets/clicks.jsonl");
/// Longer than a meal takes.
const MEAL_TICKS: usize = 40;

#[test]
fn buckets_and_bottles_work_as_on_a_real_server() -> Result {
    let (clicks, wrong) = differences(&mut OwnWorld::new()?, CLICKS)?;
    assert!(clicks > 2_000, "{clicks}");
    assert!(wrong.is_empty(), "{}", report(clicks, &wrong));
    Ok(())
}

/// The probe held both to every block: what is not in the record has nothing to fill them with.
#[test]
fn nothing_fills_a_bucket_where_no_source_is() -> Result {
    let mut own = OwnWorld::new()?;
    let mut fills = BTreeSet::new();
    for line in CLICKS.lines() {
        let record: Value = serde_json::from_str(line)?;
        let item = record["case"]["item"].as_str().unwrap_or_default();
        for pair in record["pairs"].as_array().into_iter().flatten() {
            let block = pair.as_str().and_then(|pair| pair.split(['>', '[']).next());
            fills.insert((item.to_string(), block.ok_or("pair")?.to_string()));
        }
    }
    let mut wrong = Vec::new();
    let mut clicks = 0;
    for state in 0..u32::try_from(own.blocks.state_count())? {
        let Some(block) = own.blocks.short_name(state).map(str::to_string) else {
            continue;
        };
        if own.blocks.default_state(&format!("minecraft:{block}")) != Some(state) || state == AIR {
            continue;
        }
        for (item, kept) in [
            ("bucket 3", json!(["bucket", 3, 0])),
            ("glass_bottle 3", json!(["glass_bottle", 3, 0])),
            ("powder_snow_bucket", json!(["powder_snow_bucket", 1, 0])),
        ] {
            // The water wall fans hold runs off when they break: the probe put them nowhere.
            if fills.contains(&(item.to_string(), block.clone())) || block.ends_with("wall_fan") {
                continue;
            }
            clicks += 1;
            let case = json!({ "blocks": { "0 0 0": block }, "item": item, "how": "item" });
            let found = own.click(&case)?;
            if !found.changes.is_empty() || !found.others.is_empty() || found.hands[0] != kept {
                wrong.push(format!("{item} on {block}: {found:?}"));
            }
        }
    }
    assert!(clicks > 3_000, "{clicks}");
    assert!(wrong.is_empty(), "{}", report(clicks, &wrong));
    Ok(())
}

/// A bucket with a fish has food values but is no meal: looking at the sky, nothing begins.
#[test]
fn a_bucket_with_a_fish_is_not_eaten() -> Result {
    let mut own = OwnWorld::new()?;
    for bucket in [
        "cod_bucket",
        "salmon_bucket",
        "pufferfish_bucket",
        "tropical_fish_bucket",
    ] {
        let case = json!({
            "blocks": {}, "item": bucket, "how": "item", "pitch": -80.0, "mode": "creative",
        });
        let out = own.answer(&case)?;
        assert!(out.broadcast.is_empty(), "{bucket}: a meal begins");
        for _ in 0..MEAL_TICKS {
            own.session.tick(&mut Output::default())?;
        }
        assert_eq!(own.held_item(), bucket);
    }
    Ok(())
}

/// Recorded like the others, but a campfire's fire goes out first (run 53168905284).
#[test]
fn water_puts_a_campfire_out() -> Result {
    let mut own = OwnWorld::new()?;
    for block in ["campfire", "soul_campfire"] {
        let case = json!({ "blocks": { "0 0 0": block }, "item": "water_bucket", "how": "item" });
        let found = own.click(&case)?;
        let left = found.changes.get(&[0, 0, 0]).ok_or("no change")?;
        assert_eq!(
            *left,
            format!("{block}[facing=north,lit=false,signal_fire=false,waterlogged=true]")
        );
        let out = json!([
            "sound",
            "entity.generic.extinguish_fire",
            4,
            [0.5, 0.5, 0.5],
            1.0,
            1.0
        ]);
        let empty = json!(["sound", "item.bucket.empty", 4, [0.5, 0.5, 0.5], 1.0, 1.0]);
        assert_eq!(found.own, std::slice::from_ref(&out));
        assert_eq!(found.others, [out, empty]);
        assert_eq!(found.hands[0], json!(["bucket", 1, 0]));
    }
    Ok(())
}

/// 168 pours in the Nether had pitches from 1.857 to 3.297 (run 53168905284).
#[test]
fn water_dries_up_where_the_world_says_so() -> Result {
    let mut own = OwnWorld::new()?;
    own.world.set_dries_up(true);
    for (block, at) in [("stone", [0.5, 0.5, -0.5]), ("oak_slab", [0.5, 0.5, 0.5])] {
        let case = json!({ "blocks": { "0 0 0": block }, "item": "water_bucket", "how": "item" });
        let found = own.click(&case)?;
        assert!(found.changes.is_empty(), "{found:?}");
        let [sound] = &found.others[..] else {
            return Err(format!("{found:?}").into());
        };
        assert_eq!(sound[1], "block.fire.extinguish");
        assert_eq!(sound[3], json!(at));
        assert_eq!(sound[4], 0.5);
        let pitch = sound[5].as_f64().ok_or("pitch")?;
        assert!((1.8..=3.4).contains(&pitch), "{pitch}");
        assert_eq!(found.hands[0], json!(["bucket", 1, 0]));
    }
    let lava = json!({ "blocks": { "0 0 0": "stone" }, "item": "lava_bucket", "how": "item" });
    assert_eq!(own.click(&lava)?.changes.len(), 1);
    Ok(())
}

/// The blocks the bucket was poured into because the crosshair went past them (run 53168905284).
#[test]
fn liquids_break_the_blocks_they_broke_on_a_real_server() -> Result {
    let own = OwnWorld::new()?;
    let check = |names: &str, breaks: bool, holds: bool| -> Result {
        for name in names.split(' ') {
            let state = own.state(name)?;
            assert_eq!(breaks_in_liquid(&own.blocks, state), breaks, "{name}");
            assert_eq!(holds_water(&own.blocks, state), holds, "{name}");
        }
        Ok(())
    };
    check(
        "oak_button stone_button lever wall_torch soul_wall_torch redstone_wall_torch tripwire_hook \
         cocoa zombie_wall_head skeleton_wall_skull chorus_plant spore_blossom weeping_vines",
        true,
        false,
    )?;
    check(
        "ladder scaffolding big_dripleaf hanging_roots tube_coral_wall_fan light",
        true,
        true,
    )?;
    check(
        "oak_door iron_door copper_door white_wall_banner end_portal moving_piston stone",
        false,
        false,
    )?;
    check(
        "oak_wall_sign oak_shelf conduit dead_tube_coral_wall_fan oak_slab",
        false,
        true,
    )
}
