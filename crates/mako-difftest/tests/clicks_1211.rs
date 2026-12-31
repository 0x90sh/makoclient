//! Which clicks a block or the held item takes, against the real client's
//! (`1.21.11-block-use-probe`, every 997th state with thirty items), and what they change before
//! the server answers (the same probe with every state, `1.21.11-click-cases`,
//! `1.21.11-click-cakes`).

use std::collections::{BTreeMap, HashMap};
use std::error::Error;

use mako_physics_v774::{BlockClick, Click, click_changes, click_on};
use mako_world_v774::{BlockRegistry, BlockState};
use serde_json::Value;

mod game_blocks;
use game_blocks::game;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const RECORD: &str = include_str!("../traces/1.21.11-block-probe/clicks.txt");
/// `items|what changes|blocks`, where `*` is any item that the block takes and `-` the empty hand.
const CHANGES: &str = include_str!("../traces/1.21.11-block-probe/changes.txt");
const CASES: [(&str, &str); 2] = [
    (
        include_str!("../scenarios/1.21.11-click-cases/cases.json"),
        include_str!("../traces/1.21.11-click-cases/answers.txt"),
    ),
    (
        include_str!("../scenarios/1.21.11-click-cakes/cases.json"),
        include_str!("../traces/1.21.11-click-cakes/answers.txt"),
    ),
];
const FULL_FOOD: i64 = 20;
const AT: [i32; 3] = [0, 6, 4];

#[test]
fn taken_clicks_match_1_21_11() -> Result {
    let mut clicks = 0;
    for line in RECORD.lines() {
        let mut fields = line.split('|');
        let (name, properties, item, theirs) = (
            fields.next().ok_or("name")?,
            fields.next().ok_or("properties")?,
            fields.next().ok_or("item")?,
            fields.next().ok_or("outcome")?,
        );
        let properties: HashMap<&str, &str> = properties
            .split(',')
            .filter_map(|p| p.split_once('='))
            .collect();
        let ours = click_on(
            name,
            |key| properties.get(key).copied(),
            (item != "-").then_some(item),
        );
        let theirs = match theirs {
            "S" => Some(Click::Swing),
            "C" => Some(Click::Consume),
            "V" => Some(Click::ServerSwing),
            _ => None,
        };
        assert_eq!(ours, theirs, "{line}");
        clicks += 1;
    }
    assert!(clicks > 800, "{clicks}");
    Ok(())
}

fn state(registry: &BlockRegistry, name: &str) -> Result<BlockState> {
    let id = format!("minecraft:{name}");
    let found = if name.contains('[') {
        registry.state_by_name(&id)
    } else {
        registry.default_state(&id)
    };
    found.ok_or_else(|| name.into())
}

fn short(registry: &BlockRegistry, state: BlockState) -> String {
    let name = registry.state_name(state).unwrap_or_default();
    name.trim_start_matches("minecraft:").to_string()
}

#[test]
fn every_block_changes_at_a_click_as_in_1_21_11() -> Result {
    let registry = game()?.registry;
    let mut wrong = Vec::new();
    let mut checked = 0;
    for line in CHANGES.lines() {
        let [items, change, blocks] = line.split('|').collect::<Vec<_>>()[..] else {
            return Err(line.into());
        };
        let changed: Option<(&str, &str, &str)> = change.split_once(':').and_then(|(key, step)| {
            let (from, to) = step.split_once('>')?;
            Some((key, from, to))
        });
        for item in items.split(' ') {
            let item = match item {
                "*" | "-" => None,
                "*_axe" => Some("minecraft:iron_axe".to_string()),
                item => Some(format!("minecraft:{item}")),
            };
            for name in blocks.split(' ') {
                let block = state(&registry, name)?;
                for old in 0..u32::try_from(registry.state_count())? {
                    let given = |key: &str| registry.property(old, key);
                    if registry.block_name(old) != registry.block_name(block)
                        || changed.is_some_and(|(key, from, to)| {
                            from != "*" && given(key) != Some(from) || given(key) == Some(to)
                        })
                        // Whatever is held picks ripe berries; the table has none on its vines.
                        || given("berries") == Some("true")
                        || given("waterlogged") == Some("true") && change != ">water"
                        || given("waterlogged") == Some("false") && change == ">water"
                    {
                        continue;
                    }
                    let click = BlockClick {
                        item: item.as_deref(),
                        yaw: 0.0,
                        height: 0.5,
                        hungry: false,
                        item_only: false,
                    };
                    let ours = click_changes(&registry, |at| (at == AT).then_some(old), AT, click);
                    let ours = ours.cells.first().map(|(new, _)| *new);
                    let right = ours.is_some_and(|new| match changed {
                        Some((key, _, to)) => {
                            registry.property(new, key) == Some(to)
                                && registry.block_name(new) == registry.block_name(old)
                        }
                        None => registry.short_name(new) == change.strip_prefix('>'),
                    });
                    checked += 1;
                    if !right {
                        let ours = ours.map(|new| short(&registry, new));
                        let old = short(&registry, old);
                        wrong.push(format!("{item:?} on {old}: ours {ours:?} vs real {change}"));
                    }
                }
            }
        }
    }
    assert!(checked > 4_000, "{checked}");
    assert!(
        wrong.is_empty(),
        "{} of {checked}:\n{}",
        wrong.len(),
        wrong[..wrong.len().min(40)].join("\n")
    );
    Ok(())
}

/// Whether a comparator still puts out a signal in its new mode is left to the server.
fn either_signal(cells: &str) -> String {
    if cells.contains("comparator[") {
        cells.replace("powered=false", "powered=true")
    } else {
        cells.to_string()
    }
}

/// The cell of a key like `0 -1 0`, counted from the clicked block.
fn offset(text: &str) -> Result<[i32; 3]> {
    let numbers: Vec<i32> = text
        .split(' ')
        .map(str::parse)
        .collect::<std::result::Result<_, _>>()?;
    Ok(numbers.try_into().map_err(|_| text)?)
}

#[test]
fn doors_gates_cakes_and_wire_change_at_once_as_in_1_21_11() -> Result {
    let registry = game()?.registry;
    let mut wrong = Vec::new();
    let mut checked = 0;
    for (cases, answers) in CASES {
        let cases: Value = serde_json::from_str(cases)?;
        let cases = cases["block_place_cases"].as_array().ok_or("cases")?;
        assert_eq!(cases.len(), answers.lines().count());
        for (case, theirs) in cases.iter().zip(answers.lines()) {
            let item = case["item"].as_str().ok_or("item")?;
            let mut around = HashMap::new();
            let theirs = &either_signal(theirs);
            for (at, block) in case["blocks"].as_object().ok_or("blocks")? {
                around.insert(
                    offset(at)?,
                    state(&registry, block.as_str().ok_or("block")?)?,
                );
            }
            let real: BTreeMap<[i32; 3], &str> = theirs
                .split('|')
                .skip(1)
                .map(|cell| {
                    let split = cell.rfind(' ').ok_or("cell")?;
                    Ok((offset(&cell[..split])?, &cell[split + 1..]))
                })
                .collect::<Result<_>>()?;
            // A block that was placed: `placement_1211` and its like have those.
            let own = real.get(&[0, 0, 0]);
            let placed = !real.is_empty()
                && own.is_none_or(|new| {
                    item.ends_with("candle") && new.split('[').next() == Some(item)
                });
            let click = BlockClick {
                item: (item != "air").then_some(item),
                yaw: case["yaw"].as_f64().ok_or("yaw")? as f32,
                height: case["height"].as_f64().unwrap_or(0.5),
                hungry: case["food"].as_i64().unwrap_or(FULL_FOOD) < FULL_FOOD,
                item_only: case["sneak"] == true && item != "air",
            };
            let block_at = |at: [i32; 3]| {
                let floor = if at[1] < 0 { "stone" } else { "air" };
                let empty = registry.default_state(&format!("minecraft:{floor}"));
                around.get(&at).copied().or(empty)
            };
            let ours: BTreeMap<[i32; 3], String> =
                click_changes(&registry, block_at, [0, 0, 0], click)
                    .cells
                    .into_iter()
                    .map(|(new, at)| (at, either_signal(&short(&registry, new))))
                    .collect();
            let same = if placed {
                ours.is_empty()
            } else {
                ours.len() == real.len()
                    && ours
                        .iter()
                        .all(|(at, new)| real.get(at) == Some(&new.as_str()))
            };
            checked += 1;
            if !same {
                wrong.push(format!("{case}: ours {ours:?} vs real {theirs}"));
            }
        }
    }
    assert_eq!(checked, 1818);
    assert!(
        wrong.is_empty(),
        "{} of {checked}:\n{}",
        wrong.len(),
        wrong[..wrong.len().min(40)].join("\n")
    );
    Ok(())
}
