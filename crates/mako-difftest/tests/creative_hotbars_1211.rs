//! Replays saving, loading and clicking the saved hotbars on the real 1.21.11 client
//! (`1.21.11-creative-hotbars`, oracle run 52117508306) through ours: every Set Creative Mode Slot
//! must be the real client's, in order, and so must the cells of the tab.

use std::collections::HashMap;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};

use mako_client_v774::v774_creative::{Creative, SlotKey, Writes};
use mako_client_v774::v774_edit::Mods;
use mako_client_v774::v774_menu_keys::BoundInput;
use mako_client_v774::v774_saved_hotbars::{HOTBARS, SavedHotbars};
use mako_protocol::Packet;
use mako_protocol::v774::slot::Slot;
use mako_protocol::v774::slot::clientbound::ContainerSetSlot;
use mako_protocol::v774::slot::serverbound::SetCreativeModeSlot;
use mako_world_v774::{InventoryState, ItemRegistry, RegistryLookups};
use serde_json::Value;
use winit::keyboard::KeyCode;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const SET: &str = "1.21.11-creative-hotbars";
const SIZE: (f32, f32) = (427.0, 240.0);
const ORIGIN: (f32, f32) = (116.0, 52.0);

fn json(kind: &str, set: &str, name: &str) -> Result<Value> {
    let folder: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR")).join(kind).join(set);
    Ok(serde_json::from_slice(&fs::read(
        folder.join(format!("{name}.json")),
    )?)?)
}

fn body<P: Packet>(wire: &str) -> Result<P> {
    let mut bytes = vec![u8::try_from(P::ID)?];
    for at in (0..wire.len()).step_by(2) {
        bytes.push(u8::from_str_radix(&wire[at..at + 2], 16)?);
    }
    Ok(P::decode(&bytes)?)
}

/// The components of a stack are a map; the real client writes a restored stack's in another
/// order than the server sent them.
fn sort_components(stack: &mut Slot) {
    stack
        .added
        .sort_by_cached_key(|component| format!("{component:?}"));
}

struct Player {
    items: ItemRegistry,
    lookups: RegistryLookups,
    inventory: InventoryState,
    saved: SavedHotbars,
    screen: Option<Creative>,
    /// The X key names that are held.
    held: Vec<String>,
}

impl Player {
    fn act(&mut self, ui: &Value) -> Writes {
        let names = |key: &str| -> Vec<String> {
            let list = ui[key].as_array().into_iter().flatten();
            list.filter_map(|name| name.as_str().map(str::to_owned))
                .collect()
        };
        let released = names("release_keys");
        self.held.retain(|key| !released.contains(key));
        let mut out = Vec::new();
        for key in names("hold_keys") {
            if let Ok(number) = key.parse::<u8>() {
                out.extend(self.number(number - 1));
            } else if let Some(screen) = &mut self.screen
                && screen.typing()
            {
                screen.key(KeyCode::KeyA, Some(&key), Mods::default());
            }
            self.held.push(key);
        }
        if ui["open"] == "inventory" {
            let mut screen = Creative::new(&self.items, &HashMap::new());
            screen.set_saved(
                (0..HOTBARS)
                    .flat_map(|row| self.saved.row(row, &self.lookups))
                    .collect(),
            );
            self.screen = Some(screen);
            return self.inventory.creative_changes();
        }
        if ui["close"].is_string() {
            self.screen = None;
        }
        let (Some(screen), Some(x), Some(y)) =
            (&mut self.screen, ui["x"].as_f64(), ui["y"].as_f64())
        else {
            return out;
        };
        let point = (ORIGIN.0 + x as f32, ORIGIN.1 + y as f32);
        let (inventory, items) = (&mut self.inventory, &self.items);
        let button = ui["button"].as_i64().unwrap_or(0) as i8;
        let shift = ui["shift"] == true;
        if let Some(notches) = ui["scroll"].as_f64() {
            screen.scroll(notches as f32);
        }
        if let Some(key) = ui["key"].as_i64() {
            let input = BoundInput {
                swap: match key {
                    49..=57 => Some(SlotKey::Hotbar((key - 49) as u8)),
                    70 => Some(SlotKey::Offhand),
                    _ => None,
                },
                pick: false,
                drop: key == 81,
            };
            let control = ui["ctrl"] == true;
            let writes = screen.slot_key(point, SIZE, input, control, inventory, items);
            out.extend(writes.unwrap_or_default());
        }
        out.extend(match ui["mouse"].as_str() {
            Some("press") => screen.press(point, SIZE, button, shift, false, inventory, items),
            Some("release") => screen.release(point, SIZE, button, shift, inventory, items),
            _ => Vec::new(),
        });
        out
    }

    /// A number key with the mouse in the middle of the window.
    fn number(&mut self, slot: u8) -> Writes {
        let held = |key: &str| self.held.iter().any(|held| held == key);
        let Some(screen) = &mut self.screen else {
            if held("x") {
                return self
                    .saved
                    .restore(usize::from(slot), &mut self.inventory, &self.lookups);
            }
            if held("c") {
                let saved = self
                    .saved
                    .save(usize::from(slot), &self.inventory, &self.lookups);
                assert!(saved.is_ok(), "{saved:?}");
            }
            return Vec::new();
        };
        let input = BoundInput {
            swap: Some(SlotKey::Hotbar(slot)),
            ..BoundInput::default()
        };
        let middle = (SIZE.0 / 2.0, SIZE.1 / 2.0);
        let (inventory, items) = (&mut self.inventory, &self.items);
        screen
            .slot_key(middle, SIZE, input, false, inventory, items)
            .unwrap_or_default()
    }
}

/// The writes and the ticks with the tab open of one scene, which starts with the hotbars `saved`.
fn replay(name: &str, saved: SavedHotbars) -> Result<(usize, usize, SavedHotbars)> {
    let listing = json("traces", "1.21.11-creative-clicks", "items")?;
    let list = listing.as_array().ok_or("items.json")?;
    let mut names = Vec::new();
    let mut sizes = Vec::new();
    for item in list {
        let name = item["name"].as_str().ok_or("name")?.to_owned();
        let size = i32::try_from(item["max"].as_i64().ok_or("max")?)?;
        sizes.push((name.clone(), size, serde_json::Map::new()));
        names.push(name);
    }
    let enchantments = json("traces", "1.21.11-creative-clicks", "enchantments")?;
    let enchantments: Vec<String> = serde_json::from_value(enchantments)?;
    let mut lookups = RegistryLookups::empty();
    lookups.set_names("minecraft:item", &names);
    lookups.set_names("minecraft:enchantment", &enchantments);
    let mut player = Player {
        items: ItemRegistry::from_listing(sizes),
        lookups,
        inventory: InventoryState::default(),
        saved,
        screen: None,
        held: Vec::new(),
    };
    let scenario = json("scenarios", SET, name)?;
    let trace = json("traces", SET, name)?;
    let events = scenario["events"].as_array().ok_or("events")?;
    // What the server gave before the recording is in the first loaded or told stacks.
    let first = json("traces", SET, "001_hotbar_keys")?;
    let mut told: HashMap<i32, SetCreativeModeSlot> = HashMap::new();
    for tick in first["ticks"].as_array().ok_or("ticks")? {
        for packet in tick["packets"].as_array().into_iter().flatten() {
            if packet["type"] == "creative_action" {
                let packet = body::<SetCreativeModeSlot>(packet["wire"].as_str().ok_or("wire")?)?;
                told.entry(packet.item.item_id).or_insert(packet);
            }
        }
    }
    for spec in scenario["hotbar"].as_array().into_iter().flatten() {
        let id = names.iter().position(|name| spec["item"] == **name);
        let mut stack = told[&i32::try_from(id.ok_or("item")?)?].item.clone();
        stack.count = i32::try_from(spec["count"].as_i64().unwrap_or(1))?;
        let slot = usize::try_from(spec["slot"].as_u64().ok_or("slot")?)?;
        player.inventory.player_slots[36 + slot] = stack;
    }
    let (mut packets, mut tabs) = (0, 0);
    let mut writes_due: Writes = Vec::new();
    let mut real_due: Writes = Vec::new();
    for tick in trace["ticks"].as_array().ok_or("ticks")?.iter().skip(1) {
        let number = tick["tick"].as_i64().ok_or("tick")?;
        for packet in tick["packets"].as_array().ok_or("packets")? {
            let wire = packet["wire"].as_str();
            match packet["type"].as_str() {
                Some("recv_container_set_slot") => {
                    let packet = body::<ContainerSetSlot>(wire.ok_or("wire")?)?;
                    player.inventory.apply_slot(&packet, &ItemRegistry::empty());
                }
                Some("creative_action") => {
                    let packet = body::<SetCreativeModeSlot>(wire.ok_or("wire")?)?;
                    real_due.push((packet.slot, packet.item));
                }
                _ => {}
            }
        }
        for event in events.iter().filter(|event| event["tick"] == number) {
            writes_due.extend(player.act(&event["ui"]));
        }
        // The window system hands a held key over a tick later.
        if real_due.len() < writes_due.len() {
            continue;
        }
        for (_, stack) in writes_due.iter_mut().chain(&mut real_due) {
            sort_components(stack);
        }
        assert_eq!(writes_due, real_due, "{name} tick {number}");
        packets += real_due.len();
        writes_due.clear();
        real_due.clear();
        let slots = tick["ui"]["slots"].as_array();
        let Some(slots) = slots.filter(|slots| slots.len() == 54) else {
            continue;
        };
        let Some(screen) = player.screen.as_ref().filter(|screen| screen.memory().1) else {
            continue;
        };
        tabs += 1;
        for (at, real) in slots.iter().take(45).enumerate() {
            let index = screen.first_cell() + at;
            let stack = screen.grid_stack(index);
            let ours = match screen.placeholder(index) {
                Some(_) => "minecraft:paper*1".to_owned(),
                None if stack.is_empty() => String::new(),
                None => format!("{}*{}", names[stack.item_id as usize], stack.count),
            };
            assert_eq!(ours, real.as_str().unwrap_or(""), "{name} {number} {at}");
        }
    }
    assert!(writes_due.is_empty() && real_due.is_empty());
    Ok((packets, tabs, player.saved))
}

#[test]
fn saved_hotbars_write_what_the_real_client_writes() -> Result {
    let (packets, tabs, _) = replay("001_hotbar_keys", SavedHotbars::default())?;
    // Four restored hotbars, two stacks put into the hotbar and one thrown.
    assert_eq!(packets, 4 * 9 + 3);
    assert!(tabs > 40, "{tabs}");
    Ok(())
}

#[test]
fn stacks_of_the_saved_hotbars_tab_are_taken_like_in_the_real_client() -> Result {
    // The recording kept what an earlier scene had saved.
    let (.., saved) = replay("001_hotbar_keys", SavedHotbars::default())?;
    let (packets, tabs, _) = replay("071_saved_clicks", saved)?;
    // Every write of the recording.
    assert_eq!(packets, 20);
    assert!(tabs > 180, "{tabs}");
    Ok(())
}
