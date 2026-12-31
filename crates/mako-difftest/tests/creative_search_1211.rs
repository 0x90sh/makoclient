//! Replays what was typed, clicked, scrolled and dragged on the real 1.21.11 client's creative
//! screen (`1.21.11-creative-search`, oracle runs 52117508306 and 52118267570) through ours and
//! compares the 45 cells of its list after every action.

use std::collections::HashMap;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};

use mako_client_v774::v774_creative::Creative;
use mako_client_v774::v774_edit::Mods;
use mako_protocol::Packet;
use mako_protocol::v774::configuration::{Registry, RegistryEntry, clientbound::UpdateTags};
use mako_world_v774::{InventoryState, ItemRegistry, RegistryLookups};
use serde_json::Value;
use winit::keyboard::KeyCode;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const SET: &str = "1.21.11-creative-search";
const SIZE: (f32, f32) = (427.0, 240.0);
const ORIGIN: (f32, f32) = (116.0, 52.0);
const CELLS: usize = 45;
/// The words that are only in tooltips or in names that differ from their id: without the
/// language file our list is not complete.
const NEED_THE_LANGUAGE_FILE: [&str; 8] = [
    "d s",
    "minecraft:silk touch",
    "sharpness",
    "silk touch",
    "No Effects",
    "bl",
    "ax",
    "light",
];

fn folder(kind: &str, set: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(kind).join(set)
}

fn json(path: &Path) -> Result<Value> {
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}

/// The item tags a real server sent, recorded with the player list.
fn item_tags() -> Result<UpdateTags> {
    let trace = json(&folder("traces", "1.21.11-tab-state").join("player_list.json"))?;
    let traffic = trace["traffic"].as_array().ok_or("traffic")?;
    let packet = traffic
        .iter()
        .find(|packet| packet["name"] == "minecraft:update_tags")
        .ok_or("no tags")?;
    let wire = packet["wire"].as_str().ok_or("wire")?;
    let mut bytes = vec![u8::try_from(UpdateTags::ID)?];
    for at in (0..wire.len()).step_by(2) {
        bytes.push(u8::from_str_radix(&wire[at..at + 2], 16)?);
    }
    Ok(UpdateTags::decode(&bytes)?)
}

fn title_case(name: &str) -> String {
    let words = name.trim_start_matches("minecraft:").split('_');
    let words = words.map(|word| word[..1].to_uppercase() + &word[1..]);
    words.collect::<Vec<String>>().join(" ")
}

fn act(screen: &mut Creative, inventory: &mut InventoryState, items: &ItemRegistry, ui: &Value) {
    let ctrl = ui["ctrl"] == true;
    let mods = Mods { ctrl, shift: false };
    if let Some(text) = ui["text"].as_str() {
        for c in text.chars() {
            screen.key(KeyCode::KeyA, Some(&c.to_string()), Mods::default());
        }
    }
    if ui["hold_keys"][0] == "t" && !screen.open_search() {
        screen.key(KeyCode::KeyT, Some("t"), mods);
    }
    let point = (
        ORIGIN.0 + ui["x"].as_f64().unwrap_or(0.0) as f32,
        ORIGIN.1 + ui["y"].as_f64().unwrap_or(0.0) as f32,
    );
    let button = ui["button"].as_i64().unwrap_or(0) as i8;
    if let Some(notches) = ui["scroll"].as_f64() {
        screen.scroll(notches as f32);
    }
    match ui["key"].as_i64() {
        Some(65) => screen.key(KeyCode::KeyA, None, mods),
        Some(257) => screen.key(KeyCode::Enter, None, mods),
        Some(259) => screen.key(KeyCode::Backspace, None, mods),
        Some(335) => screen.key(KeyCode::NumpadEnter, None, mods),
        _ => {}
    }
    match ui["mouse"].as_str() {
        Some("press") => {
            screen.press(point, SIZE, button, false, false, inventory, items);
        }
        Some("drag") => screen.drag(point, SIZE, inventory, items),
        Some("release") => {
            screen.release(point, SIZE, button, false, inventory, items);
        }
        _ => {}
    }
}

#[test]
fn the_list_shows_what_the_real_client_lists() -> Result {
    let listing = json(&folder("traces", "1.21.11-creative-clicks").join("items.json"))?;
    let names: Vec<String> = listing
        .as_array()
        .ok_or("items.json")?
        .iter()
        .filter_map(|item| item["name"].as_str().map(str::to_owned))
        .collect();
    let items = names
        .iter()
        .map(|name| (name.clone(), 64, serde_json::Map::new()));
    let items = ItemRegistry::from_listing(items);
    let registry = Registry {
        id: "minecraft:item".into(),
        entries: names
            .iter()
            .map(|id| RegistryEntry {
                id: id.clone(),
                data: None,
            })
            .collect(),
    };
    let lookups = RegistryLookups::from_registries(&[registry], &item_tags()?.registries)?;
    let mut compared = 0;
    let mut failures = Vec::new();
    let mut files: Vec<PathBuf> = fs::read_dir(folder("traces", SET))?
        .filter_map(|entry| Some(entry.ok()?.path()))
        .collect();
    files.sort();
    for path in files {
        let name = path
            .file_stem()
            .and_then(|name| name.to_str())
            .ok_or("name")?;
        let scenario = json(&folder("scenarios", SET).join(format!("{name}.json")))?;
        let trace = json(&path)?;
        let cells: HashMap<i64, Vec<&str>> = trace["ticks"]
            .as_array()
            .ok_or("ticks")?
            .iter()
            .filter(|tick| {
                tick["ui"]["slots"]
                    .as_array()
                    .is_some_and(|slots| slots.len() == 54)
            })
            .filter_map(|tick| {
                let slots = tick["ui"]["slots"].as_array()?.iter().take(CELLS);
                let slots = slots.map(|slot| {
                    let slot = slot.as_str().unwrap_or("");
                    slot.split('*').next().unwrap_or("")
                });
                Some((tick["tick"].as_i64()?, slots.collect()))
            })
            .collect();
        let mut screen = Creative::new(&items, &HashMap::new());
        screen.set_operator(name == "073_search_operator");
        screen.resolve_variants(&lookups, &|slot| {
            title_case(lookups.item_name(slot.item_id).unwrap_or_default())
        });
        // The tab the scenario before it left open.
        screen.remember(match name {
            "011_search_rules" | "072_search_more" => (Some(0), true, false),
            "021_wheel_rows" => (None, false, false),
            "031_t_search" => (Some(4), false, false),
            _ => (Some(0), false, false),
        });
        let mut inventory = InventoryState::default();
        let events = scenario["events"].as_array().ok_or("events")?;
        let ui: Vec<(i64, &Value)> = events
            .iter()
            .filter(|event| event["ui"].is_object())
            .filter_map(|event| Some((event["tick"].as_i64()?, &event["ui"])))
            .collect();
        let mut typed = "";
        let mut key_used = false;
        for (index, &(tick, action)) in ui.iter().enumerate() {
            // The recorder types letters without their key press, and the real client drops the letter
            // of a hotbar key that did something.
            if !(key_used && action["text"].is_string()) {
                act(&mut screen, &mut inventory, &items, action);
            }
            key_used = action["key"] == 52;
            typed = action["text"].as_str().unwrap_or(typed);
            let next = ui.get(index + 1).map_or(tick + 3, |next| next.0);
            if next - tick < 2 || NEED_THE_LANGUAGE_FILE.contains(&typed) {
                continue;
            }
            // The saved hotbars and the survival tab are no lists.
            let Some(real) = cells.get(&(next - 1)).filter(|_| screen.lists_items()) else {
                continue;
            };
            let ours: Vec<&str> = screen
                .cells()
                .map(|stack| match stack.is_empty() {
                    true => "",
                    false => names[stack.item_id as usize].as_str(),
                })
                .collect();
            compared += 1;
            if ours != *real {
                let at = (0..CELLS).find(|&at| ours[at] != real[at]).unwrap_or(0);
                failures.push(format!(
                    "{name} tick {tick} {action}: cell {at} is {:?}, real {:?}",
                    ours[at], real[at]
                ));
            }
        }
    }
    println!("{compared} lists compared");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert!(compared > 300, "{compared}");
    Ok(())
}
