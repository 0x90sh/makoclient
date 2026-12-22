//! Replays the 1.21.11 creative screen scenarios against the traces recorded
//! from the real client (`1.21.11-creative-clicks`): the same mouse and key
//! actions go through our creative screen, and every Set Creative Mode Slot,
//! arm swing and close must be the real client's, byte for byte and in order.
//! The scenarios share one player, as in the recording: the cursor and what the
//! server was last told carry over.

use std::collections::HashMap;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};

use mako_client_v774::v774_creative::{Creative, DROP_SLOT, SlotKey, Writes};
use mako_client_v774::v774_edit::Mods;
use mako_protocol::Packet;
use mako_protocol::v774::configuration::{Registry, RegistryEntry};
use mako_protocol::v774::slot::clientbound::{ContainerSetSlot, SetCursorItem};
use mako_protocol::v774::slot::serverbound::SetCreativeModeSlot;
use mako_protocol::v774::slot::{DataComponent, Slot};
use mako_world_v774::{InventoryState, ItemRegistry, RegistryLookups};
use serde_json::Value;
use winit::keyboard::KeyCode;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const SET: &str = "1.21.11-creative-clicks";
/// The GUI size the recordings used, and where the 195x136 panel sits in it.
const SIZE: (f32, f32) = (427.0, 240.0);
const ORIGIN: (f32, f32) = (116.0, 52.0);
const GLFW_1: i64 = 49;
const GLFW_9: i64 = 57;
const GLFW_E: i64 = 69;
const GLFW_F: i64 = 70;
const GLFW_Q: i64 = 81;

fn dir(kind: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(kind).join(SET)
}

fn from_hex(text: &str) -> Result<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return Err("odd hex length".into());
    }
    (0..text.len())
        .step_by(2)
        .map(|i| Ok(u8::from_str_radix(&text[i..i + 2], 16)?))
        .collect()
}

fn body<P: Packet>(wire: &str) -> Result<P> {
    let mut bytes = vec![u8::try_from(P::ID)?];
    bytes.extend(from_hex(wire)?);
    Ok(P::decode(&bytes)?)
}

fn registry(path: &Path) -> Result<(ItemRegistry, HashMap<String, i32>)> {
    let list: Value = serde_json::from_slice(&fs::read(path)?)?;
    let mut listing = Vec::new();
    let mut ids = HashMap::new();
    for (index, entry) in list.as_array().ok_or("items.json")?.iter().enumerate() {
        let name = entry["name"].as_str().ok_or("name")?.to_string();
        let mut components = serde_json::Map::new();
        if let Some(slot) = entry["equip"].as_str() {
            components.insert(
                "minecraft:equippable".into(),
                serde_json::json!({ "slot": slot }),
            );
        }
        ids.insert(name.clone(), index as i32);
        listing.push((
            name,
            i32::try_from(entry["max"].as_i64().ok_or("max")?)?,
            components,
        ));
    }
    Ok((ItemRegistry::from_listing(listing), ids))
}

fn lookups(path: &Path) -> Result<RegistryLookups> {
    let names: Vec<String> = serde_json::from_slice(&fs::read(path)?)?;
    let registry = Registry {
        id: "minecraft:enchantment".into(),
        entries: names
            .into_iter()
            .map(|id| RegistryEntry { id, data: None })
            .collect(),
    };
    Ok(RegistryLookups::from_registries(&[registry], &[])?)
}

fn stack(ids: &HashMap<String, i32>, lookups: &RegistryLookups, spec: &Value) -> Result<Slot> {
    let mut added = Vec::new();
    if let Some(list) = spec["ench"].as_array() {
        let mut entries = Vec::new();
        for e in list {
            let id = lookups
                .id("minecraft:enchantment", e["id"].as_str().ok_or("ench id")?)
                .ok_or("unknown enchantment")?;
            entries.push((
                i32::try_from(id)?,
                i32::try_from(e["level"].as_i64().unwrap_or(1))?,
            ));
        }
        added.push(DataComponent::Enchantments(entries));
    }
    if let Some(damage) = spec["damage"].as_i64() {
        added.push(DataComponent::Damage(i32::try_from(damage)?));
    }
    Ok(Slot {
        count: i32::try_from(spec["count"].as_i64().unwrap_or(1))?,
        item_id: *ids
            .get(spec["item"].as_str().ok_or("item")?)
            .ok_or("unknown item")?,
        added,
        removed: Vec::new(),
    })
}

/// The scenario's inventory as the server gave it to the client before the run,
/// with the components the server sent (their order is the server's).
fn set_inventory(
    inventory: &mut InventoryState,
    scenario: &Value,
    ids: &HashMap<String, i32>,
    lookups: &RegistryLookups,
    real: &HashMap<i32, Slot>,
) -> Result {
    inventory.player_slots.fill(Slot::empty());
    let mut put = |menu: u64, spec: &Value| -> Result {
        let mut slot = stack(ids, lookups, spec)?;
        if let Some(recorded) = real.get(&slot.item_id)
            && !slot.added.is_empty()
        {
            slot.added.clone_from(&recorded.added);
        }
        inventory.player_slots[menu as usize] = slot;
        Ok(())
    };
    for spec in scenario["inventory"].as_array().into_iter().flatten() {
        put(9 + spec["slot"].as_u64().ok_or("slot")?, spec)?;
    }
    for spec in scenario["hotbar"].as_array().into_iter().flatten() {
        put(36 + spec["slot"].as_u64().ok_or("slot")?, spec)?;
    }
    for spec in scenario["armor"].as_array().into_iter().flatten() {
        put(8 - spec["slot"].as_u64().ok_or("slot")?, spec)?;
    }
    Ok(())
}

#[derive(Debug, PartialEq)]
enum Sent {
    Slot(i16, Slot),
    Swing,
    Close,
}

fn push(out: &mut Vec<Sent>, writes: Writes) {
    for (slot, item) in writes {
        if slot == DROP_SLOT {
            out.push(Sent::Swing);
        }
        out.push(Sent::Slot(slot, item));
    }
}

fn recorded(tick: &Value) -> Result<Vec<Sent>> {
    let mut out = Vec::new();
    for p in tick["packets"].as_array().ok_or("packets")? {
        match p["type"].as_str().ok_or("type")? {
            "creative_action" => {
                let packet = body::<SetCreativeModeSlot>(p["wire"].as_str().ok_or("wire")?)?;
                out.push(Sent::Slot(packet.slot, packet.item));
            }
            "swing" => out.push(Sent::Swing),
            "close_window" => out.push(Sent::Close),
            _ => {}
        }
    }
    Ok(out)
}

struct Player<'a> {
    items: &'a ItemRegistry,
    inventory: InventoryState,
    screen: Option<Creative>,
}

impl Player<'_> {
    fn act(&mut self, ui: &Value) -> Result<Vec<Sent>> {
        let mut out = Vec::new();
        if ui["open"].as_str() == Some("inventory") {
            self.screen = Some(Creative::new(self.items, &HashMap::new()));
            let writes = self.inventory.creative_changes();
            push(&mut out, writes);
            return Ok(out);
        }
        let Some(screen) = &mut self.screen else {
            return Ok(out);
        };
        let key = ui["key"].as_i64();
        if ui["close"].is_string() || key == Some(GLFW_E) {
            self.screen = None;
            return Ok(vec![Sent::Close]);
        }
        if let Some(text) = ui["text"].as_str() {
            for ch in text.chars() {
                screen.key(KeyCode::KeyA, Some(&ch.to_string()), Mods::default());
            }
            return Ok(out);
        }
        let point = (
            ORIGIN.0 + ui["x"].as_f64().ok_or("x")? as f32,
            ORIGIN.1 + ui["y"].as_f64().ok_or("y")? as f32,
        );
        let button = i8::try_from(ui["button"].as_i64().unwrap_or(0))?;
        let shift = ui["shift"].as_bool().unwrap_or(false);
        let inventory = &mut self.inventory;
        let writes = match ui["mouse"].as_str() {
            Some("press") => screen.press(
                point,
                SIZE,
                button,
                shift,
                ui["double"].as_bool().unwrap_or(false),
                inventory,
                self.items,
            ),
            Some("drag") => {
                screen.drag(point, SIZE, inventory, self.items);
                Vec::new()
            }
            Some("release") => screen.release(point, SIZE, button, shift, inventory, self.items),
            _ => {
                let key = match key.ok_or("an action")? {
                    k @ GLFW_1..=GLFW_9 => SlotKey::Hotbar((k - GLFW_1) as u8),
                    GLFW_F => SlotKey::Offhand,
                    GLFW_Q => SlotKey::Drop,
                    other => return Err(format!("key {other}").into()),
                };
                let control = ui["ctrl"].as_bool().unwrap_or(false);
                screen
                    .slot_key(point, SIZE, key, control, inventory, self.items)
                    .unwrap_or_default()
            }
        };
        push(&mut out, writes);
        Ok(out)
    }
}

#[test]
fn creative_clicks_and_keys_match_the_real_client() -> Result {
    let traces = dir("traces");
    let (items, ids) = registry(&traces.join("items.json"))?;
    let lookups = lookups(&traces.join("enchantments.json"))?;
    let mut names: Vec<String> = fs::read_dir(dir("scenarios"))?
        .filter_map(|e| e.ok())
        .filter_map(|e| e.file_name().to_str().map(str::to_owned))
        .filter_map(|n| n.strip_suffix(".json").map(str::to_owned))
        .collect();
    names.sort();
    // The stacks with components as the real client first told the server.
    let first: Value =
        serde_json::from_slice(&fs::read(traces.join(format!("{}.json", names[0])))?)?;
    let mut with_components = HashMap::new();
    for tick in first["ticks"].as_array().ok_or("ticks")?.iter().skip(1) {
        for sent in recorded(tick)? {
            if let Sent::Slot(_, item) = sent
                && !item.added.is_empty()
            {
                with_components.entry(item.item_id).or_insert(item);
            }
        }
    }
    let mut player = Player {
        items: &items,
        inventory: InventoryState::default(),
        screen: None,
    };
    let mut failures = Vec::new();
    let mut packets = 0;
    for name in &names {
        let mut failed = false;
        let scenario: Value =
            serde_json::from_slice(&fs::read(dir("scenarios").join(format!("{name}.json")))?)?;
        let trace: Value = serde_json::from_slice(&fs::read(traces.join(format!("{name}.json")))?)?;
        set_inventory(
            &mut player.inventory,
            &scenario,
            &ids,
            &lookups,
            &with_components,
        )?;
        player.screen = None;
        let events = scenario["events"].as_array().ok_or("events")?;
        for tick in trace["ticks"].as_array().ok_or("ticks")?.iter().skip(1) {
            let number = tick["tick"].as_i64().ok_or("tick")?;
            let mut ours = Vec::new();
            for p in tick["packets"].as_array().ok_or("packets")? {
                match p["type"].as_str().ok_or("type")? {
                    "recv_container_set_slot" => {
                        let packet = body::<ContainerSetSlot>(p["wire"].as_str().ok_or("wire")?)?;
                        player.inventory.apply_slot(&packet);
                        if player.screen.is_some() {
                            let writes = player.inventory.creative_changes();
                            push(&mut ours, writes);
                        }
                    }
                    "recv_set_cursor_item" => {
                        let packet = body::<SetCursorItem>(p["wire"].as_str().ok_or("wire")?)?;
                        player.inventory.apply_cursor(&packet);
                    }
                    _ => {}
                }
            }
            for event in events.iter().filter(|e| e["tick"].as_i64() == Some(number)) {
                if event["ui"].is_object() {
                    ours.extend(player.act(&event["ui"])?);
                }
            }
            let real = recorded(tick)?;
            packets += real.len();
            // Only the first difference of a scenario; the rest of it still runs.
            if ours != real && !failed {
                failed = true;
                failures.push(format!(
                    "{name} tick {number}:\n  ours {ours:?}\n  real {real:?}"
                ));
            }
        }
    }
    println!("{} scenarios, {packets} packets", names.len());
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
    assert!(names.len() >= 24 && packets > 500, "{packets}");
    Ok(())
}
