//! What a click on every block with every item sounds like, against the answers of the real
//! 1.21.11 client (`1.21.11-click-sounds`, oracle run 52212873990). `states` holds 30 items on
//! every state of every block, `usual` every item on the state a block usually has, silent clicks
//! included. Sounds of placed blocks are left out: `sound_1211` has those.

use std::collections::HashMap;
use std::path::PathBuf;

use mako_client_v774::v774_click_sounds::{Event, on_block};
use mako_physics_v774::{Click, click_on};
use serde_json::Value;

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

fn ours(block: &str, properties: &HashMap<&str, &str>, item: Option<&str>) -> String {
    let property = |key: &str| properties.get(key).copied();
    let click = click_on(block, property, item);
    // The probe's blocks had free ground beside them, so a fire always found its place.
    let lights = click.is_none() && item == Some("flint_and_steel");
    if click != Some(Click::Swing) && !lights {
        return String::new();
    }
    let reacts = click_on(block, property, Some("stick")).is_some();
    match on_block(block, property, item, reacts).map(|sound| Event::Named(sound.event)) {
        Some(Event::Named(name)) => name.into_owned(),
        _ => String::new(),
    }
}

/// The item numbers of `0-4,7`.
fn numbers(ranges: &str) -> Result<Vec<usize>> {
    let mut all = Vec::new();
    for range in ranges.split(',') {
        let (first, last) = range.split_once('-').unwrap_or((range, range));
        all.extend(first.parse::<usize>()?..=last.parse()?);
    }
    Ok(all)
}

#[test]
fn a_click_sounds_like_it_does_in_the_real_client() -> Result {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("traces/1.21.11-click-sounds/table.json");
    let table: Value = serde_json::from_slice(&std::fs::read(path)?)?;
    let mut wrong = Vec::new();
    let mut compared = 0;
    for (rows, items) in [("states", "few"), ("usual", "items")] {
        let items: Vec<&str> = table[items].as_str().ok_or("items")?.split(' ').collect();
        for row in table[rows].as_array().ok_or("rows")? {
            let mut want = vec![""; items.len()];
            for (event, ranges) in row["sounds"].as_object().ok_or("sounds")? {
                for item in numbers(ranges.as_str().ok_or("ranges")?)? {
                    *want.get_mut(item).ok_or("item")? = event;
                }
            }
            for state in row["blocks"].as_str().ok_or("blocks")?.split(' ') {
                let (block, properties) = state.split_once('[').unwrap_or((state, ""));
                let properties = properties
                    .trim_end_matches(']')
                    .split(',')
                    .filter_map(|property| property.split_once('='))
                    .collect();
                for (item, want) in items.iter().zip(&want) {
                    compared += 1;
                    let ours = ours(block, &properties, (*item != "-").then_some(*item));
                    if ours != *want {
                        wrong.push(format!("{state} {item}: {ours:?} for {want:?}"));
                    }
                }
            }
        }
    }
    assert!(compared > 1_000_000, "{compared}");
    assert!(
        wrong.is_empty(),
        "{} of {compared}: {:#?}",
        wrong.len(),
        &wrong[..wrong.len().min(40)]
    );
    Ok(())
}
