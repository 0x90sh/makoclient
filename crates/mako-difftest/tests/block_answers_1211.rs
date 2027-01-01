//! Blocks that answer a click by themselves in an own world, against the real 1.21.11 server
//! (`traces/1.21.11-block-answers`, asked by `tools/server-probe/hands.py`).

use std::collections::BTreeMap;

use serde_json::json;

mod game_blocks;
pub mod own_clicks;
use own_clicks::{OwnWorld, Result, Thrown, differences, report};

const CLICKS: &str = include_str!("../traces/1.21.11-block-answers/clicks.jsonl");
/// The blocks on whose upper face no stone can be put, because they or nothing at all take the
/// click.
const TAKE_STONE: &str = include_str!("../traces/1.21.11-block-answers/stone.txt");
const PICKS: usize = 300;

#[test]
fn blocks_answer_a_click_as_on_a_real_server() -> Result {
    let (clicks, wrong) = differences(&mut OwnWorld::new()?, CLICKS)?;
    assert!(clicks > 1_300, "{clicks}");
    assert!(wrong.is_empty(), "{}", report(clicks, &wrong));
    Ok(())
}

#[test]
pub fn no_stone_goes_onto_a_block_that_takes_the_click() -> Result {
    let mut own = OwnWorld::new()?;
    let mut wrong = Vec::new();
    let mut clicks = 0;
    for block in TAKE_STONE.split_whitespace() {
        clicks += 1;
        let found = own.click(&json!({ "blocks": { "0 0 0": block }, "item": "stone 3" }))?;
        let placed = found.changes.values().any(|state| state == "stone");
        if placed || found.hands[0] != json!(["stone", 3, 0]) {
            wrong.push(block.to_string());
        }
    }
    assert!(clicks > 200, "{clicks}");
    assert!(wrong.is_empty(), "{}", report(clicks, &wrong));
    Ok(())
}

/// What is picked: 200 clicks on a bush of age 2, 300 of age 3, 200 on glow berries and 120 with
/// shears on a full hive.
#[test]
pub fn berries_and_combs_drop_as_on_a_real_server() -> Result {
    let mut own = OwnWorld::new()?;
    for (block, item, thrown, stacks, counts) in [
        ("sweet_berry_bush[age=2]", None, "sweet_berries", 1, 1..=2),
        ("sweet_berry_bush[age=3]", None, "sweet_berries", 2, 2..=3),
        ("cave_vines[berries=true]", None, "glow_berries", 1, 1..=1),
        (
            "beehive[honey_level=5]",
            Some("shears"),
            "honeycomb",
            1,
            3..=3,
        ),
    ] {
        let case = json!({ "blocks": { "0 0 0": block }, "item": item, "face": 2 });
        let mut seen = BTreeMap::new();
        for _ in 0..PICKS {
            let drops = own.click(&case)?.drops;
            assert_eq!(drops.len(), stacks, "{block}");
            assert!(drops.iter().all(|drop| pops_out(drop, thrown)), "{drops:?}");
            let count: i32 = drops.iter().map(|drop| drop.count).sum();
            *seen.entry(count).or_insert(0) += 1;
        }
        // Each number comes as often as the others (110 to 90, 150 to 150). Six times the spread of
        // 300 throws of a coin is 52.
        let each = PICKS / counts.clone().count();
        assert!(
            seen.keys().eq(counts.collect::<Vec<_>>().iter()),
            "{block}: {seen:?}"
        );
        assert!(
            seen.values().all(|n| each.abs_diff(*n) <= 52),
            "{block}: {seen:?}"
        );
    }
    Ok(())
}

/// Out of the middle of the block, like the drops of a broken one.
fn pops_out(drop: &Thrown, item: &str) -> bool {
    let within = |v: f64, low: f64, high: f64| v >= low - 1e-3 && v <= high + 1e-3;
    let ([x, y, z], [vx, vy, vz]) = (drop.place, drop.speed);
    drop.item == item
        && drop.delay == 10
        && within(x, 0.25, 0.75)
        && within(y, 0.125, 0.625)
        && within(z, 0.25, 0.75)
        && within(vx, -0.1, 0.1)
        && within(vy, 0.2, 0.2)
        && within(vz, -0.1, 0.1)
}
