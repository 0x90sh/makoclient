//! Types the command lines of `1.21.11-chat-line` (oracle runs 52117085203 and 52119385422) into
//! our chat and compares, line by line, what it offers and which lines it asks the server about.
//! The real client's questions are packets, so they must be the same ones in the same order.

use std::collections::HashMap;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use mako_client_v774::v774_chat::{ChatOverlay, Send};
use mako_protocol::Packet;
use mako_protocol::v774::configuration::clientbound::UpdateTags;
use mako_protocol::v774::configuration::{Registry, RegistryEntry};
use mako_protocol::v774::play::clientbound::Commands;
use mako_world_v774::{BlockRegistry, RegistryLookups};
use serde_json::{Map, Value, json};
use winit::keyboard::KeyCode;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const SET: &str = "1.21.11-chat-line";

fn folder(kind: &str, set: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(kind).join(set)
}

fn read(path: &Path) -> Result<Value> {
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}

fn packet<P: Packet>(trace: &Value, name: &str) -> Result<P> {
    let traffic = trace["traffic"].as_array().ok_or("traffic")?;
    let packet = traffic.iter().rev().find(|packet| packet["name"] == name);
    let wire = packet.ok_or(name.to_owned())?["wire"].as_str();
    let mut bytes = vec![u8::try_from(P::ID)?];
    bytes.extend(from_hex(wire.ok_or("wire")?)?);
    Ok(P::decode(&bytes)?)
}

fn from_hex(wire: &str) -> Result<Vec<u8>> {
    let pairs = (0..wire.len()).step_by(2);
    let bytes = pairs.map(|at| u8::from_str_radix(&wire[at..at + 2], 16));
    Ok(bytes.collect::<std::result::Result<_, _>>()?)
}

fn strings(list: &Value) -> Vec<String> {
    let list = list.as_array().into_iter().flatten();
    list.filter_map(|name| name.as_str().map(str::to_owned))
        .collect()
}

/// The names the recording's client had, and the tags of a real server.
fn lookups(names: &Value) -> Result<RegistryLookups> {
    let mut registries: Vec<Registry> = names
        .as_object()
        .ok_or("names")?
        .iter()
        .filter(|(key, _)| *key != "block_properties")
        .map(|(key, list)| registry(&format!("minecraft:{key}"), strings(list)))
        .collect();
    let sent = ["custom_options", "quick_actions", "server_links"];
    let sent = sent.map(|name| format!("minecraft:{name}"));
    registries.push(registry("minecraft:dialog", sent.to_vec()));
    let test = vec!["minecraft:always_pass".to_owned()];
    registries.push(registry("minecraft:test_instance", test));
    let players = read(&folder("traces", "1.21.11-tab-state").join("player_list.json"))?;
    let tags: UpdateTags = packet(&players, "minecraft:update_tags")?;
    Ok(RegistryLookups::from_registries(
        &registries,
        &tags.registries,
    )?)
}

fn registry(id: &str, names: Vec<String>) -> Registry {
    Registry {
        id: id.into(),
        entries: names
            .into_iter()
            .map(|id| RegistryEntry { id, data: None })
            .collect(),
    }
}

/// A block report with one state for every value of a property.
fn blocks(names: &Value) -> Result<BlockRegistry> {
    let mut report = Map::new();
    let mut id = 0;
    for name in strings(&names["block"]) {
        let mut states = Vec::new();
        let properties = names["block_properties"][&name].as_object();
        let most = properties
            .into_iter()
            .flatten()
            .filter_map(|(_, values)| values.as_array().map(Vec::len))
            .max();
        for at in 0..most.unwrap_or(1) {
            let mut state = Map::new();
            for (key, values) in properties.into_iter().flatten() {
                let values = values.as_array().ok_or("values")?;
                state.insert(key.clone(), values[at.min(values.len() - 1)].clone());
            }
            states.push(json!({ "id": id, "default": at == 0, "properties": state }));
            id += 1;
        }
        report.insert(name, json!({ "states": states }));
    }
    Ok(BlockRegistry::from_blocks_report(&serde_json::to_vec(
        &report,
    )?)?)
}

fn key_of(code: i64) -> Result<KeyCode> {
    Ok(match code {
        65 => KeyCode::KeyA,
        256 => KeyCode::Escape,
        257 => KeyCode::Enter,
        258 => KeyCode::Tab,
        259 => KeyCode::Backspace,
        262 => KeyCode::ArrowRight,
        263 => KeyCode::ArrowLeft,
        264 => KeyCode::ArrowDown,
        265 => KeyCode::ArrowUp,
        268 => KeyCode::Home,
        269 => KeyCode::End,
        other => return Err(format!("key {other}").into()),
    })
}

/// The lines the real client asked the server about, by tick.
fn questions(trace: &Value) -> Result<HashMap<i64, Vec<String>>> {
    let mut out: HashMap<i64, Vec<String>> = HashMap::new();
    for packet in trace["traffic"].as_array().ok_or("traffic")? {
        if packet["name"] != "minecraft:command_suggestion" {
            continue;
        }
        let bytes = from_hex(packet["wire"].as_str().ok_or("wire")?)?;
        // The transaction id and the length of the text, both VarInts.
        let ends = bytes.iter().enumerate().filter(|(_, byte)| **byte < 128);
        let (text, _) = ends.map(|(at, _)| (at + 1, ())).nth(1).ok_or("length")?;
        let tick = packet["tick"].as_i64().ok_or("tick")?;
        let text = String::from_utf8(bytes[text..].to_vec())?;
        out.entry(tick).or_default().push(text);
    }
    Ok(out)
}

#[test]
fn the_chat_offers_and_asks_what_the_real_client_does() -> Result {
    let names = read(&folder("traces", SET).join("command-names.json"))?;
    let lookups = lookups(&names)?;
    let blocks = blocks(&names)?;
    let (mut offered, mut asked) = (0, 0);
    let mut failures = Vec::new();
    let mut files: Vec<PathBuf> = fs::read_dir(folder("scenarios", SET))?
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| {
            let name = path.file_name().unwrap_or_default();
            folder("traces", SET).join(name).exists()
        })
        .collect();
    files.sort();
    let first = read(&folder("traces", SET).join("01_players.json"))?;
    for path in files {
        let name = path.file_stem().and_then(|n| n.to_str()).ok_or("name")?;
        let scenario = read(&path)?;
        let trace = read(&folder("traces", SET).join(format!("{name}.json")))?;
        let mut chat = ChatOverlay::new(HashMap::new());
        let tree: Commands = packet(&first, "minecraft:commands")?;
        chat.set_commands(tree.nodes, tree.root, &lookups, &blocks);
        let mut players = vec!["MakoOracle".to_owned()];
        if name == "10_two_players" {
            players.push("Alex".into());
        }
        chat.set_players(players);
        chat.set_teams(vec!["reds".into()]);
        chat.set_levels(vec!["minecraft:overworld".into()]);
        chat.open("", Instant::now());
        let questions = questions(&trace)?;
        let mut shown: HashMap<i64, Value> = HashMap::new();
        let mut last = Value::Null;
        for tick in trace["ticks"].as_array().ok_or("ticks")? {
            if tick["chat_line"].is_object() {
                last = tick["chat_line"].clone();
            }
            shown.insert(tick["tick"].as_i64().ok_or("tick")?, last.clone());
        }
        let events: Vec<(i64, &Value)> = scenario["events"]
            .as_array()
            .ok_or("events")?
            .iter()
            .filter(|event| event["ui"].is_object())
            .filter_map(|event| Some((event["tick"].as_i64()?, &event["ui"])))
            .collect();
        let mut line = String::new();
        for &(tick, ui) in &events {
            let typed = ui["text"].as_str();
            if let Some(text) = typed {
                for c in text.chars() {
                    chat.key(KeyCode::F24, Some(&c.to_string()), false, false, false);
                }
                line.push_str(text);
            } else {
                let code = key_of(ui["key"].as_i64().ok_or("key")?)?;
                let ctrl = ui["ctrl"] == true;
                if chat.key(code, None, ctrl, false, false).closed {
                    chat.open("", Instant::now());
                }
                line.clear();
            }
            let mut ours = Vec::new();
            while let Some(send) = chat.take_request() {
                if let Send::TabComplete { text, .. } = send {
                    ours.push(text);
                }
            }
            let real = questions.get(&tick).cloned().unwrap_or_default();
            asked += real.len();
            if ours != real {
                failures.push(format!("{name} {tick} {ui}: asks {ours:?}, real {real:?}"));
            }
            // What the server offered is its own business.
            if typed.is_none() || !real.is_empty() || !line.starts_with('/') {
                continue;
            }
            let real = &shown[&(tick + 2)];
            let texts = strings(&real["texts"]);
            let count = real["count"].as_u64().unwrap_or(0) as usize;
            let range = |key: &str| real[key].as_u64().unwrap_or(0) as usize;
            let (start, end, mut items) = match chat.offered() {
                Some((start, length, items)) => (start, start + length, items.to_vec()),
                None => (0, 0, Vec::new()),
            };
            items.sort_by_key(|item| item.to_lowercase());
            offered += 1;
            let same = items.len() == count
                && (start, end) == (range("start"), range("end"))
                && items.iter().take(texts.len()).eq(&texts);
            if !same {
                let few = |items: &[String]| items.iter().take(8).cloned().collect::<Vec<_>>();
                failures.push(format!(
                    "{name} {line:?}: {start}..{end} {} {:?}, real {}..{} {count} {:?}",
                    items.len(),
                    few(&items),
                    range("start"),
                    range("end"),
                    few(&texts),
                ));
            }
        }
    }
    println!("{offered} lines and {asked} questions compared");
    assert!(
        failures.is_empty(),
        "{} differ:\n{}",
        failures.len(),
        failures.join("\n")
    );
    assert!(offered > 800 && asked > 280, "{offered} {asked}");
    Ok(())
}
