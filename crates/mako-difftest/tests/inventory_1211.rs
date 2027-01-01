//! Replays the 1.21.11 inventory and container scenarios against the traces
//! recorded from the real client (`tools/oracle-1211`, scenario folder
//! `1.21.11-inventory`): the same mouse and key actions go through our menu
//! pointer and click engine, and the click packets must match the real
//! client's packet for packet. Server packets the real client handled are
//! applied in the order it saw them.

use std::collections::HashMap;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};

use mako_client_v774::v774_containers::{
    ContainerPacket, ContainerScreen, ContainerTextures, PlayerView, swings,
};
use mako_client_v774::v774_edit::Mods;
use mako_client_v774::v774_hud::{inventory_origin, inventory_slot_at};
use mako_client_v774::v774_menu_keys::BoundInput;
use mako_protocol::Packet;
use mako_protocol::v774::configuration::clientbound::UpdateTags;
use mako_protocol::v774::configuration::{Registry, RegistryEntry};
use mako_protocol::v774::containers::clientbound::DeclareRecipes;
use mako_protocol::v774::entities::clientbound::{CloseContainer, OpenScreen, SpawnEntity};
use mako_protocol::v774::entities::serverbound::ContainerClick;
use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::play::clientbound::SetExperience;
use mako_protocol::v774::play::serverbound::{ContainerButtonClick, SelectTrade};
use mako_protocol::v774::slot::clientbound::{
    ContainerSetContent, ContainerSetData, ContainerSetSlot, MerchantOffers, SetCursorItem,
    SetEquipment, SetPlayerInventory,
};
use mako_protocol::v774::slot::{DataComponent, Slot};
use mako_world_v774::InventoryState;
use mako_world_v774::ItemRegistry;
use mako_world_v774::RegistryLookups;
use mako_world_v774::lectern_ui;
use mako_world_v774::machine_rules::{Machine, MachineRules};
use mako_world_v774::menu_click::{Layout, MODE_CLONE, MODE_PICKUP, OFFHAND_BUTTON, OUTSIDE};
use mako_world_v774::menu_pointer::{ClickOp, MenuPointer, NO_SLOT, build_click};
use mako_world_v774::menus::{MOUNT_SLOTS, mount_menu};
use mako_world_v774::merchant_ui::TradeList;
use serde_json::{Value, json};
use winit::keyboard::KeyCode;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const SET: &str = "1.21.11-inventory";
/// Stacks whose own `equippable` component differs from that of their item, and slots for armour.
const WEAR_SET: &str = "1.21.11-wear-clicks";
/// The same stacks in the window of a horse, a llama and a donkey (oracle run 52753902180).
const MOUNT_WEAR_SET: &str = "1.21.11-wear-mounts";
/// The player's own menu and a crafting table (oracle run 52877731257).
const OWN_SET: &str = "1.21.11-own-windows";
const KEY_ESCAPE_CLOSE: &str = "escape";
const GLFW_1: i64 = 49;
const GLFW_9: i64 = 57;
const GLFW_F: i64 = 70;
const GLFW_Q: i64 = 81;
const GLFW_A: i64 = 65;
const GLFW_BACKSPACE: i64 = 259;
const GLFW_DELETE: i64 = 261;

fn dir(kind: &str) -> PathBuf {
    dir_in(SET, kind)
}

fn dir_in(set: &str, kind: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(kind).join(set)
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

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// A recorded body has no packet id; the decoder wants one.
fn decode_clientbound<P: Packet>(wire: &str) -> Result<P> {
    let mut bytes = Vec::new();
    let mut id = u32::try_from(P::ID)?;
    while id >= 0x80 {
        bytes.push((id & 0x7f) as u8 | 0x80);
        id >>= 7;
    }
    bytes.push(id as u8);
    bytes.extend(from_hex(wire)?);
    Ok(P::decode(&bytes)?)
}

fn fixture(name: &str) -> Result<Vec<u8>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures")
        .join(name);
    Ok(fs::read(path)?)
}

/// Who may wear an item that is not for everybody (`allowed_entities` in the game's items report).
fn wearers_of(item: &str) -> Option<Value> {
    let kind = item.rsplit_once('_').map_or(item, |(_, kind)| kind);
    Some(match kind {
        "minecraft:saddle" => json!("#minecraft:can_equip_saddle"),
        "carpet" => json!(["minecraft:llama", "minecraft:trader_llama"]),
        "harness" => json!("#minecraft:can_equip_harness"),
        _ if item.ends_with("_horse_armor") => json!("#minecraft:can_wear_horse_armor"),
        _ if item.ends_with("_nautilus_armor") => json!("#minecraft:can_wear_nautilus_armor"),
        _ if item == "minecraft:wolf_armor" => json!("minecraft:wolf"),
        _ => return None,
    })
}

fn registry(path: &Path) -> Result<(ItemRegistry, HashMap<String, i32>)> {
    let list: Value = serde_json::from_slice(&fs::read(path)?)?;
    let durability: Value = serde_json::from_slice(&fixture("item-durability-1211.json")?)?;
    let mut listing = Vec::new();
    let mut ids = HashMap::new();
    for (index, entry) in list.as_array().ok_or("items.json")?.iter().enumerate() {
        let name = entry["name"].as_str().ok_or("name")?.to_string();
        if entry["id"].as_i64() != Some(index as i64) {
            return Err("items.json is not in network id order".into());
        }
        let mut components = serde_json::Map::new();
        if let Some(slot) = entry["equip"].as_str() {
            let mut equippable = json!({ "slot": slot });
            if let Some(wearers) = wearers_of(&name) {
                equippable["allowed_entities"] = wearers;
            }
            components.insert("minecraft:equippable".into(), equippable);
        }
        let wears = &durability[&name];
        if let Some(most) = wears.get("max_damage") {
            components.insert("minecraft:max_damage".into(), most.clone());
        }
        if let Some(material) = wears.get("repairable") {
            components.insert(
                "minecraft:repairable".into(),
                serde_json::json!({ "items": material }),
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

fn stack(ids: &HashMap<String, i32>, lookups: &RegistryLookups, spec: &Value) -> Result<Slot> {
    let name = spec["item"].as_str().ok_or("item")?;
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
    if let Some(text) = spec["custom_name"].as_str() {
        added.push(DataComponent::CustomName(Nbt::String(text.to_string())));
    }
    if spec["unbreakable"].as_bool() == Some(true) {
        added.push(DataComponent::Unbreakable);
    }
    Ok(Slot {
        count: i32::try_from(spec["count"].as_i64().unwrap_or(1))?,
        item_id: *ids.get(name).ok_or("unknown item")?,
        added,
        removed: Vec::new(),
    })
}

fn initial_inventory(
    scenario: &Value,
    ids: &HashMap<String, i32>,
    lookups: &RegistryLookups,
) -> Result<InventoryState> {
    let mut inventory = InventoryState::default();
    for spec in scenario["inventory"].as_array().into_iter().flatten() {
        inventory.player_slots[9 + spec["slot"].as_u64().ok_or("slot")? as usize] =
            stack(ids, lookups, spec)?;
    }
    for spec in scenario["hotbar"].as_array().into_iter().flatten() {
        inventory.player_slots[36 + spec["slot"].as_u64().ok_or("slot")? as usize] =
            stack(ids, lookups, spec)?;
    }
    for spec in scenario["armor"].as_array().into_iter().flatten() {
        // Armor slots 0 to 3 are feet, legs, chest, head: menu slots 8 down to 5.
        inventory.player_slots[8 - spec["slot"].as_u64().ok_or("slot")? as usize] =
            stack(ids, lookups, spec)?;
    }
    if scenario["offhand"].is_object() {
        inventory.player_slots[45] = stack(ids, lookups, &scenario["offhand"])?;
    }
    Ok(inventory)
}

fn nbt(value: &Value) -> Result<Nbt> {
    Ok(match value {
        Value::String(text) => Nbt::String(text.clone()),
        Value::Number(number) => Nbt::Int(i32::try_from(number.as_i64().ok_or("number")?)?),
        Value::Array(list) => Nbt::List(list.iter().map(nbt).collect::<Result<_>>()?),
        Value::Object(map) => Nbt::Compound(
            map.iter()
                .map(|(key, value)| Ok((key.clone(), nbt(value)?)))
                .collect::<Result<_>>()?,
        ),
        _ => return Err("no such data".into()),
    })
}

/// The numbers of entity types, sounds and the like that the hash of a component needs.
fn name_static_registries(lookups: &mut RegistryLookups) -> Result {
    let known = serde_json::from_slice::<Value>(&fixture("static-registries-1211.json")?)?;
    for (registry, ids) in known.as_object().ok_or("static registries")? {
        let mut names = Vec::new();
        for (name, id) in ids.as_object().ok_or("ids")? {
            let id = usize::try_from(id.as_u64().ok_or("id")?)?;
            if names.len() <= id {
                names.resize(id + 1, String::new());
            }
            names[id].clone_from(name);
        }
        lookups.set_names(registry, &names);
    }
    Ok(())
}

/// The enchantments with their rules from the game's data files, and the real tags of 1.21.11.
fn lookups(path: &Path) -> Result<RegistryLookups> {
    let names: Vec<String> = serde_json::from_slice(&fs::read(path)?)?;
    let rules: Value = serde_json::from_slice(&fixture("enchantment-rules-1211.json")?)?;
    let enchantments = Registry {
        id: "minecraft:enchantment".into(),
        entries: names
            .into_iter()
            .map(|id| {
                let data = Some(nbt(rules
                    .get(&id)
                    .ok_or("an enchantment without rules")?)?);
                Ok(RegistryEntry { id, data })
            })
            .collect::<Result<_>>()?,
    };
    let patterns: Value =
        serde_json::from_slice(&fs::read(dir("traces").join("banner_patterns.json"))?)?;
    let patterns = Registry {
        id: "minecraft:banner_pattern".into(),
        entries: patterns["names"]
            .as_array()
            .ok_or("banner patterns")?
            .iter()
            .filter_map(|id| {
                Some(RegistryEntry {
                    id: id.as_str()?.into(),
                    data: None,
                })
            })
            .collect(),
    };
    let mut registries = vec![enchantments, patterns];
    let sent: Value = serde_json::from_slice(&fs::read(
        dir_in("1.21.11-tooltips", "traces").join("registry-names.json"),
    )?)?;
    for id in ["minecraft:trim_material", "minecraft:trim_pattern"] {
        let names = sent[id].as_array().ok_or(id)?;
        let entries = names.iter().filter_map(|name| {
            let id = name.as_str()?.to_owned();
            Some(RegistryEntry { id, data: None })
        });
        registries.push(Registry {
            id: id.into(),
            entries: entries.collect(),
        });
    }
    let tags = String::from_utf8(fixture("update-tags-1211.hex")?)?;
    let tags = decode_clientbound::<UpdateTags>(tags.trim())?;
    let mut lookups = RegistryLookups::from_registries(&registries, &tags.registries)?;
    let items: Value = serde_json::from_slice(&fs::read(dir("traces").join("items.json"))?)?;
    let items: Vec<String> = items
        .as_array()
        .ok_or("items.json")?
        .iter()
        .filter_map(|item| Some(item["name"].as_str()?.to_owned()))
        .collect();
    lookups.set_names("minecraft:item", &items);
    name_static_registries(&mut lookups)?;
    Ok(lookups)
}

struct Replay<'a> {
    items: &'a ItemRegistry,
    lookups: &'a RegistryLookups,
    inventory: InventoryState,
    pointer: MenuPointer,
    /// The middle or a side button that went down with a stack on the cursor.
    extra_held: Option<i8>,
    trade_list: TradeList,
    /// The mob the scene puts the player on.
    mount: Option<String>,
    mount_id: Option<i32>,
    /// The buttons, the name field and the lists of our screens.
    screen: ContainerScreen,
    textures: ContainerTextures,
    language: HashMap<String, String>,
    /// Packets that follow from what the server sent.
    answers: Vec<Sent>,
    /// The slot under the mouse, for the scenes that move it and press the buttons alone.
    under_mouse: Option<i16>,
    /// The own inventory opens in this tick.
    opening: bool,
}

impl<'a> Replay<'a> {
    fn new(
        items: &'a ItemRegistry,
        lookups: &'a RegistryLookups,
        inventory: InventoryState,
    ) -> Self {
        let mut screen = ContainerScreen::new();
        screen.set_lookups(lookups);
        Self {
            items,
            lookups,
            inventory,
            pointer: MenuPointer::new(),
            extra_held: None,
            trade_list: TradeList::default(),
            mount: None,
            mount_id: None,
            screen,
            textures: ContainerTextures::empty(),
            language: HashMap::from([("item.minecraft.iron_sword".into(), "Iron Sword".into())]),
            answers: Vec::new(),
            under_mouse: None,
            opening: false,
        }
    }

    fn sync(&mut self) -> Vec<Sent> {
        self.screen
            .sync(
                &mut self.inventory,
                self.lookups,
                self.items,
                &self.language,
            )
            .into_iter()
            .map(sent)
            .collect()
    }

    /// What stands in the slots and on the cursor, as the recorder writes it.
    fn shown(&self) -> (Vec<Option<String>>, Option<String>) {
        let text = |slot: &Slot| {
            (!slot.is_empty()).then(|| {
                let name = u16::try_from(slot.item_id)
                    .ok()
                    .and_then(|id| self.items.name(id));
                format!("{}*{}", name.unwrap_or("?"), slot.count)
            })
        };
        let slots = match &self.inventory.open_container {
            Some(open) => open.slots.iter().map(text).collect(),
            None => self.inventory.player_slots.iter().map(text).collect(),
        };
        (slots, text(&self.inventory.cursor))
    }

    fn layout(&self) -> Option<Layout> {
        Layout::of(&self.inventory)
    }

    fn container_id(&self) -> i32 {
        self.inventory.open_container.as_ref().map_or(0, |o| o.id)
    }

    fn apply_received(&mut self, kind: &str, wire: &str) -> Result {
        let inventory = &mut self.inventory;
        match kind {
            "recv_open_screen" => {
                inventory.open_screen(&decode_clientbound::<OpenScreen>(wire)?);
                self.screen.open(inventory, &self.language);
            }
            "recv_container_set_content" => {
                let packet = decode_clientbound::<ContainerSetContent>(wire)?;
                // The recorder does not note Open Horse Screen, which comes right before.
                if let Some(mount) = &self.mount
                    && packet.container_id != 0
                    && inventory.open_container.is_none()
                {
                    let columns = (packet.items.len() - MOUNT_SLOTS - 36) / 3;
                    let kind = mount_menu(mount, columns as i32).ok_or("a mob without a window")?;
                    let mob = self.mount_id.ok_or("a window before its mob")?;
                    inventory.open_mount(packet.container_id, kind, mob, Nbt::String("".into()));
                }
                inventory.apply_content(&packet, self.items);
            }
            "recv_container_set_slot" => {
                let packet = decode_clientbound::<ContainerSetSlot>(wire)?;
                inventory.apply_slot(&packet, self.items);
            }
            "recv_set_cursor_item" => {
                inventory.apply_cursor(&decode_clientbound::<SetCursorItem>(wire)?);
            }
            "recv_set_player_inventory" => {
                inventory.apply_player_inventory(&decode_clientbound::<SetPlayerInventory>(wire)?);
            }
            "recv_container_set_data" => {
                inventory.apply_data(&decode_clientbound::<ContainerSetData>(wire)?);
            }
            "recv_merchant_offers" => {
                inventory.set_trades(&decode_clientbound::<MerchantOffers>(wire)?);
                self.trade_list = TradeList::default();
            }
            "recv_container_close" => {
                let packet = decode_clientbound::<CloseContainer>(wire)?;
                inventory.close_container(
                    &mako_protocol::v774::entities::clientbound::CloseContainer {
                        container_id: packet.container_id,
                    },
                );
                self.pointer.reset();
            }
            "recv_set_experience" => {
                inventory.xp_level = decode_clientbound::<SetExperience>(wire)?.level;
            }
            // Traders, mounts, dropped items, unlocked recipes and blocks, which no slot depends on.
            "recv_add_entity" => {
                let mob = decode_clientbound::<SpawnEntity>(wire)?.entity_id;
                self.mount_id.get_or_insert(mob);
            }
            "recv_set_equipment" => {
                inventory.apply_mount_equipment(&decode_clientbound::<SetEquipment>(wire)?);
            }
            "recv_set_entity_data"
            | "recv_move_entity"
            | "recv_entity_position_sync"
            | "recv_set_passengers"
            | "recv_set_entity_motion"
            | "recv_remove_entities"
            | "recv_recipe_book_add"
            | "recv_block_update"
            | "recv_block_changed_ack"
            | "recv_sound" => {}
            other => return Err(format!("unhandled {other}").into()),
        }
        let answers = self.sync();
        self.answers.extend(answers);
        Ok(())
    }

    /// What the pointer of a scene is on: a slot, a point of the bare panel or beside the window.
    fn slot_id(ui: &Value, layout: Layout) -> Result<i16> {
        Ok(match ui["slot"].as_i64() {
            // A place where a slot would be that this window does not have is bare panel.
            Some(slot) if usize::try_from(slot).is_ok_and(|slot| !layout.shows(slot)) => NO_SLOT,
            None if ui["x"].as_f64().is_some_and(|x| x >= 0.0) => NO_SLOT,
            None | Some(-1) => OUTSIDE,
            Some(slot) => i16::try_from(slot)?,
        })
    }

    /// The slot at a place in the own inventory or in a chest of three rows.
    fn slot_at(&self, ui: &Value) -> Result<Option<i16>> {
        // The recorder moved the mouse here before the screen it just opened had its place: every
        // click after such a move names this slot, not the one at `x` and `y`.
        const BEFORE_LAYOUT: i16 = 13;
        if self.opening {
            return Ok(Some(BEFORE_LAYOUT));
        }
        const SIZE: (f32, f32) = (427.0, 240.0);
        let (x, y) = (ui["x"].as_f64().ok_or("x")?, ui["y"].as_f64().ok_or("y")?);
        if self.inventory.open_container.is_none() {
            let (left, top) = inventory_origin(SIZE.0, SIZE.1);
            let point = (left + x as f32, top + y as f32);
            return Ok(inventory_slot_at(point, SIZE.0, SIZE.1));
        }
        let (column, row) = ((x - 8.0) / 18.0, (y - 18.0) / 18.0);
        if (0.0..9.0).contains(&column) && (0.0..3.0).contains(&row) {
            Ok(Some(row as i16 * 9 + column as i16))
        } else {
            Err("only the chest's own slots are known here".into())
        }
    }

    /// The click packets and close that a scenario action produces.
    fn action(&mut self, ui: &Value) -> Result<Vec<Sent>> {
        let Some(layout) = self.layout() else {
            return Ok(Vec::new());
        };
        if layout == Layout::Merchant && (ui["x"].is_number() || ui["scroll"].is_number()) {
            let point = (
                ui["x"].as_f64().unwrap_or(0.0) as f32,
                ui["y"].as_f64().unwrap_or(0.0) as f32,
            );
            if let Some(amount) = ui["scroll"].as_f64() {
                self.trade_list.scroll(amount, self.inventory.trades.len());
                return Ok(Vec::new());
            }
            if ui["mouse"].as_str() == Some("press")
                && let Some(index) = self.trade_list.press(&mut self.inventory, point)
            {
                return Ok(vec![Sent::Select(i32::try_from(index)?)]);
            }
            return Ok(Vec::new());
        }
        if ui["mouse"].as_str() == Some("move") {
            self.under_mouse = self.slot_at(ui)?;
            return Ok(Vec::new());
        }
        for (list, mouse) in [("buttons_press", "press"), ("buttons_lift", "release")] {
            if let Some(button) = ui[list][0].as_i64() {
                let slot = self.under_mouse;
                return self.action(&json!({"mouse": mouse, "slot": slot, "button": button}));
            }
        }
        if ui["x"].is_number() && self.screen.is_open(&self.inventory) {
            return self.press_button(ui);
        }
        if self.screen.typing() && (ui["key"].is_number() || ui["text"].is_string()) {
            return self.type_name(ui);
        }
        let mut ops: Vec<ClickOp> = Vec::new();
        let shift = ui["shift"].as_bool().unwrap_or(false);
        let button = i8::try_from(ui["button"].as_i64().unwrap_or(0))?;
        match ui["mouse"].as_str() {
            Some("press") if button > 1 => {
                self.extra_held = (!self.inventory.cursor.is_empty()).then_some(button);
            }
            Some("release") if button > 1 => {
                if self.extra_held.take() == Some(button) {
                    ops.push(ClickOp {
                        slot: Self::slot_id(ui, layout)?,
                        button,
                        mode: if button == 2 { MODE_CLONE } else { MODE_PICKUP },
                        drag: None,
                    });
                }
            }
            Some("press") => {
                let slot = Self::slot_id(ui, layout)?;
                ops = self.pointer.press(
                    &self.inventory,
                    layout,
                    slot,
                    button,
                    shift,
                    ui["double"].as_bool().unwrap_or(false),
                );
            }
            Some("drag") => {
                let slot = Self::slot_id(ui, layout)?;
                self.pointer
                    .drag(&self.inventory, self.items, self.lookups, layout, slot);
            }
            Some("release") => {
                let slot = Self::slot_id(ui, layout)?;
                ops = self
                    .pointer
                    .release(&self.inventory, layout, slot, button, shift);
            }
            Some(other) => return Err(format!("unknown mouse action {other}").into()),
            None => {}
        }
        if let Some(key) = ui["key"].as_i64() {
            let hover = ui["hover"].as_i64().map_or(-1, |h| h as i16);
            let hover = if hover < 0 { -1 } else { hover };
            let op = match key {
                GLFW_1..=GLFW_9 => {
                    self.pointer
                        .key_swap(&self.inventory, hover, (key - GLFW_1) as i8)
                }
                GLFW_F => self
                    .pointer
                    .key_swap(&self.inventory, hover, OFFHAND_BUTTON),
                GLFW_Q => self.pointer.key_drop(
                    &self.inventory,
                    layout,
                    hover,
                    ui["ctrl"].as_bool().unwrap_or(false),
                ),
                _ => None,
            };
            ops.extend(op);
        }
        let mut out = Vec::new();
        for op in ops {
            self.screen.toggle_slot(&mut self.inventory, &op);
            out.extend(self.screen.take_toggled().map(sent));
            let click = build_click(
                &mut self.inventory,
                self.items,
                self.lookups,
                Some(layout),
                &op,
            );
            out.extend(self.sync());
            if swings(&click) {
                out.push(Sent::Swing);
            }
            out.push(Sent::Click(click));
        }
        if ui["close"].as_str() == Some(KEY_ESCAPE_CLOSE) {
            let container_id = self.container_id();
            out.push(Sent::Close(container_id));
            self.inventory
                .close_container(&CloseContainer { container_id });
            self.pointer.reset();
        }
        Ok(out)
    }

    /// The mouse at a point of the window, for its buttons and its scroll bar.
    fn press_button(&mut self, ui: &Value) -> Result<Vec<Sent>> {
        let point = (
            ui["x"].as_f64().ok_or("x")? as f32,
            ui["y"].as_f64().ok_or("y")? as f32,
        );
        match ui["mouse"].as_str() {
            Some("press") => {}
            Some("drag") => {
                self.screen.drag(point, WINDOW);
                return Ok(Vec::new());
            }
            _ => {
                self.screen.release();
                return Ok(Vec::new());
            }
        }
        let player = PlayerView {
            xp_level: self.inventory.xp_level,
            creative: self.inventory.creative,
        };
        let packets = self.screen.press(
            &mut self.inventory,
            self.items,
            &self.textures,
            point,
            WINDOW,
            i8::try_from(ui["button"].as_i64().unwrap_or(0))?,
            false,
            player,
        );
        Ok(packets.into_iter().map(sent).collect())
    }

    /// Keys while the name field of the anvil takes them.
    fn type_name(&mut self, ui: &Value) -> Result<Vec<Sent>> {
        let mods = Mods {
            ctrl: ui["ctrl"].as_bool().unwrap_or(false),
            ..Mods::default()
        };
        let mut presses: Vec<(KeyCode, Option<String>)> = ui["text"]
            .as_str()
            .unwrap_or_default()
            .chars()
            .map(|c| (KeyCode::KeyX, Some(c.to_string())))
            .collect();
        presses.extend(match ui["key"].as_i64() {
            Some(GLFW_A) => Some((KeyCode::KeyA, None)),
            Some(GLFW_BACKSPACE) => Some((KeyCode::Backspace, None)),
            Some(GLFW_DELETE) => Some((KeyCode::Delete, None)),
            _ => None,
        });
        let mut out = Vec::new();
        for (code, text) in presses {
            let packets = self.screen.key(
                &mut self.inventory,
                self.items,
                code,
                text.as_deref(),
                BoundInput::default(),
                mods,
                false,
                &self.language,
            );
            out.extend(packets.into_iter().flatten().map(sent));
        }
        Ok(out)
    }
}

/// The size of the loom's and the stonecutter's window, whose buttons the scenes press.
const WINDOW: (f32, f32) = (176.0, 166.0);

#[derive(Debug, PartialEq)]
enum Sent {
    Swing,
    Select(i32),
    Click(ContainerClick),
    Close(i32),
    Button(i8),
    Rename,
    Other(String),
    /// The slots and buttons of a drag, sorted.
    Dragged(Vec<(i16, i8)>),
}

fn sent(packet: ContainerPacket) -> Sent {
    match packet {
        ContainerPacket::Click(click) => Sent::Click(click),
        ContainerPacket::Button(press) => Sent::Button(press.button),
        ContainerPacket::Rename(_) => Sent::Rename,
        ContainerPacket::SelectTrade(select) => Sent::Select(select.slot),
        ContainerPacket::Close(close) => Sent::Close(close.container_id),
        ContainerPacket::SlotState(_) => Sent::Other("slot state".into()),
        ContainerPacket::Beacon(_) => Sent::Other("beacon".into()),
    }
}

fn recorded(tick: &Value) -> Result<Vec<Sent>> {
    let mut out = Vec::new();
    let mut before = "";
    for p in tick["packets"].as_array().ok_or("packets")? {
        let kind = p["type"].as_str().ok_or("type")?;
        match kind {
            "click_window" => {
                // Every other swing is of the hand in the world.
                if before == "swing" {
                    out.push(Sent::Swing);
                }
                let mut bytes = vec![u8::try_from(ContainerClick::ID)?];
                bytes.extend(from_hex(p["wire"].as_str().ok_or("wire")?)?);
                out.push(Sent::Click(ContainerClick::decode(&bytes)?));
            }
            "select_trade" => {
                let wire = p["wire"].as_str().ok_or("wire")?;
                let mut bytes = vec![u8::try_from(SelectTrade::ID)?];
                bytes.extend(from_hex(wire)?);
                out.push(Sent::Select(SelectTrade::decode(&bytes)?.slot));
            }
            "close_window" => out.push(Sent::Close(p["window"].as_i64().unwrap_or(0) as i32)),
            "container_button" => {
                let mut bytes = vec![u8::try_from(ContainerButtonClick::ID)?];
                bytes.extend(from_hex(p["wire"].as_str().ok_or("wire")?)?);
                out.push(Sent::Button(ContainerButtonClick::decode(&bytes)?.button));
            }
            "other" => match p["class"].as_str().ok_or("class")? {
                "ServerboundRenameItemPacket" => out.push(Sent::Rename),
                "ServerboundContainerSlotStateChangedPacket" => {
                    out.push(Sent::Other("slot state".into()));
                }
                _ => {}
            },
            _ => {}
        }
        before = kind;
    }
    Ok(out)
}

/// The game keeps dragged-over slots in a hash set, so the order of the
/// add-slot packets is arbitrary: compare each run of them as a group.
fn canonical(list: Vec<Sent>) -> Vec<Sent> {
    let mut out = Vec::new();
    let mut group = Vec::new();
    let flush = |group: &mut Vec<(i16, i8)>, out: &mut Vec<Sent>| {
        if !group.is_empty() {
            group.sort_unstable();
            out.push(Sent::Dragged(std::mem::take(group)));
        }
    };
    for entry in list {
        match entry {
            Sent::Click(click) if click.mode == 5 && click.button & 3 == 1 => {
                group.push((click.slot, click.button));
            }
            Sent::Click(mut click) => {
                flush(&mut group, &mut out);
                // The order of a stack's components changes with each start of the game.
                let changed = click.changed_slots.iter_mut().map(|(_, stack)| stack);
                for stack in changed.chain([&mut click.cursor]).flatten() {
                    stack.components.sort_unstable();
                    stack.remove_components.sort_unstable();
                }
                out.push(Sent::Click(click));
            }
            other => {
                flush(&mut group, &mut out);
                out.push(other);
            }
        }
    }
    flush(&mut group, &mut out);
    out
}

fn first_click_state(trace: &Value) -> Option<i32> {
    for tick in trace["ticks"].as_array()?.iter().skip(1) {
        for p in tick["packets"].as_array()? {
            if p["type"] == "click_window" {
                let mut bytes = vec![u8::try_from(ContainerClick::ID).ok()?];
                bytes.extend(from_hex(p["wire"].as_str()?).ok()?);
                let click = ContainerClick::decode(&bytes).ok()?;
                if click.container_id == 0 {
                    return Some(click.state_id);
                }
            }
        }
    }
    None
}

fn replay(
    set: &str,
    name: &str,
    items: &ItemRegistry,
    lookups: &RegistryLookups,
    ids: &HashMap<String, i32>,
    recipes: &str,
    shows: bool,
) -> Result<bool> {
    let scenario: Value = serde_json::from_slice(&fs::read(
        dir_in(set, "scenarios").join(format!("{name}.json")),
    )?)?;
    let trace_path =
        dir_in(set, "traces").join(format!("{}.json", scenario["name"].as_str().ok_or("name")?));
    let trace: Value = serde_json::from_slice(&fs::read(&trace_path).map_err(|e| {
        format!(
            "{}: {e}; record it with tools/oracle-1211",
            trace_path.display()
        )
    })?)?;
    let mut replay = Replay::new(items, lookups, initial_inventory(&scenario, ids, lookups)?);
    replay.mount = summoned(&scenario);
    replay.inventory.creative = scenario["creative"].as_bool().unwrap_or(false);
    // Without `all_packets` the recorder leaves out what it has no name for.
    let all_packets = scenario["all_packets"].as_bool().unwrap_or(false);
    let levels_recorded = scenario["play_packets"].as_bool().unwrap_or(false);
    let recipes = decode_clientbound::<DeclareRecipes>(recipes)?;
    replay.inventory.set_property_sets(&recipes.property_sets);
    replay
        .inventory
        .set_stonecutter_inputs(&recipes.stonecutter, lookups);
    replay.screen.set_recipes(&recipes);
    let curse = lookups.id("minecraft:enchantment", "minecraft:binding_curse");
    replay.inventory.binding_curse = curse.map(|id| id as i32);
    if let Some(state) = first_click_state(&trace) {
        replay.inventory.player_state_id = state;
    }
    let events = scenario["events"].as_array().ok_or("events")?;
    let mut replayed = true;
    // Until a menu opens the slots can still hold what the scene before left.
    let mut opened = false;
    for tick in trace["ticks"].as_array().ok_or("ticks")?.iter().skip(1) {
        let number = tick["tick"].as_i64().ok_or("tick")?;
        for p in tick["packets"].as_array().ok_or("packets")? {
            let kind = p["type"].as_str().ok_or("type")?;
            if kind.starts_with("recv_") {
                replay.apply_received(kind, p["wire"].as_str().ok_or("wire")?)?;
            }
        }
        let mut ours = std::mem::take(&mut replay.answers);
        let now = || events.iter().filter(|e| e["tick"].as_i64() == Some(number));
        replay.opening = now().any(|e| e["ui"]["open"].is_string());
        for event in now() {
            let levels = event["command"].as_str().and_then(levels_set);
            if let (Some(levels), false) = (levels, levels_recorded) {
                replay.inventory.xp_level = levels;
            }
            if let Some(slot) = event["held_slot"].as_i64() {
                replay.inventory.set_held_slot(slot as i32);
            }
            if replay.layout().is_none() && replay.inventory.open_container.is_some() {
                replayed = false;
            }
            if event["ui"].is_object() {
                ours.extend(replay.action(&event["ui"])?);
            }
        }
        if replay.layout().is_none() {
            return Ok(false);
        }
        if !all_packets {
            ours.retain(|sent| !matches!(sent, Sent::Rename | Sent::Other(_)));
        }
        let real = recorded(tick)?;
        let (ours, real) = (canonical(ours), canonical(real));
        if ours != real {
            return Err(
                format!("{name} tick {number}:\n  ours {ours:#?}\n  real {real:#?}").into(),
            );
        }
        let ui = &tick["ui"];
        let window = replay
            .inventory
            .open_container
            .as_ref()
            .map_or(0, |open| open.id);
        opened |= window != 0 || replay.opening && [WEAR_SET, OWN_SET].contains(&set);
        if !shows || !opened || ui["window"].as_i64() != Some(i64::from(window)) {
            continue;
        }
        let (slots, cursor) = replay.shown();
        let real: Vec<Option<String>> = serde_json::from_value(ui["slots"].clone())?;
        let differs: Vec<String> = slots
            .iter()
            .zip(&real)
            .enumerate()
            .filter(|(_, (ours, real))| ours != real)
            .map(|(slot, (ours, real))| format!("slot {slot}: ours {ours:?}, real {real:?}"))
            .collect();
        if !differs.is_empty() || cursor.as_deref() != ui["cursor"].as_str() {
            return Err(format!(
                "{name} tick {number}: {differs:?}, cursor: ours {cursor:?}, real {}",
                ui["cursor"]
            )
            .into());
        }
    }
    Ok(replayed)
}

/// The levels a scene gives the player.
fn levels_set(command: &str) -> Option<i32> {
    let rest = command.trim_start_matches('/').strip_prefix("xp set @p ")?;
    rest.strip_suffix(" levels")?.parse().ok()
}

#[test]
fn inventory_and_container_clicks_match_the_real_client() -> Result {
    replay_set(SET, 59, &[])
}

/// Stacks larger than their item allows, sent into every kind of slot.
#[test]
fn clicks_on_oversized_stacks_match_the_real_client() -> Result {
    replay_set("1.21.11-big-stacks", 42, &[])
}

/// The first mob a scene summons.
fn summoned(scenario: &Value) -> Option<String> {
    let commands = scenario["events"].as_array()?;
    let command = commands.iter().find_map(|event| {
        let command = event["command"].as_str()?;
        command.strip_prefix("summon ")
    })?;
    command.split(' ').next().map(str::to_string)
}

/// Every kind of click on every slot of a horse's, a donkey's and a llama's window (oracle run
/// 52212888706), on the bare panel of a donkey's (52301449752), and on stacks that are too big and
/// on cursed armour (52358811106), and with such stacks between the player's rows (52370360357).
#[test]
fn clicks_in_the_window_of_a_mount_match_the_real_client() -> Result {
    replay_set("1.21.11-mount-clicks", 7, &[])
}

/// A mount wears what the stack's own component names, if it is for that mob, also in a slot that its
/// window does not show.
#[test]
fn stacks_a_mount_can_wear_match_the_real_client() -> Result {
    replay_set(MOUNT_WEAR_SET, 3, &[])
}

/// The off-hand key over every kind of slot. Only the player's own menu shows the off hand itself.
#[test]
fn the_off_hand_key_matches_the_real_client() -> Result {
    replay_set("1.21.11-offhand-key", 16, &[])
}

/// The recipe update of the real server, which also says what the machines take.
fn recorded_recipes() -> Result<String> {
    let trace: Value = serde_json::from_slice(&fs::read(
        dir_in("1.21.11-menu-clicks", "traces").join("07_stonecutter.json"),
    )?)?;
    trace["ticks"]
        .as_array()
        .ok_or("ticks")?
        .iter()
        .find_map(|tick| tick["ui"]["update_recipes"].as_str())
        .map(str::to_owned)
        .ok_or_else(|| "no recipe update recorded".into())
}

/// Every kind of click in every window: the packets, and what the slots and the cursor show.
#[test]
fn clicks_in_every_window_match_the_real_client() -> Result {
    replay_set("1.21.11-menu-clicks", 16, &[])
}

/// What the anvil, the grindstone, the loom and the others give, and taking it.
#[test]
fn results_of_every_window_match_the_real_client() -> Result {
    replay_set("1.21.11-menu-results", 46, &[])
}

/// Where a stack can be worn is what its own `equippable` component says, else that of its item:
/// shift clicks, clicks, drags and keys on the armour and off hand slots, free, taken and cursed.
#[test]
fn stacks_the_server_makes_wearable_match_the_real_client() -> Result {
    replay_set(WEAR_SET, 15, &[])
}

/// A stack that is still on the cursor when a window closes stays with that window, and the own
/// inventory has its stack again after a window that the server opened over it.
#[test]
fn every_window_keeps_its_own_stack_on_the_cursor() -> Result {
    replay_set("1.21.11-close-held", 3, &[])
}

/// Shift clicks into the grid of a table, and keys, throws and drags on the grid, the result and the
/// armour: the packets, and what the slots and the cursor show.
#[test]
fn clicks_in_the_own_menu_and_at_a_table_match_the_real_client() -> Result {
    replay_set(OWN_SET, 14, &[])
}

/// Every scene of `set` has to match, but for those in `skipped`: windows whose rules are not known.
fn replay_set(set: &str, matching: usize, skipped: &[&str]) -> Result {
    let traces = dir("traces");
    if !traces.join("items.json").exists() {
        return Err(format!(
            "{} has no traces; record them with tools/oracle-1211",
            traces.display()
        )
        .into());
    }
    let (items, ids) = registry(&traces.join("items.json"))?;
    let lookups = lookups(&traces.join("enchantments.json"))?;
    let recipes = recorded_recipes()?;
    let shows =
        set.starts_with("1.21.11-menu-") || [WEAR_SET, MOUNT_WEAR_SET, OWN_SET].contains(&set);
    let mut names: Vec<String> = fs::read_dir(dir_in(set, "scenarios"))?
        .filter_map(|e| e.ok())
        .filter_map(|e| e.file_name().to_str().map(str::to_owned))
        .filter_map(|n| n.strip_suffix(".json").map(str::to_owned))
        .collect();
    names.sort();
    let mut failures = Vec::new();
    let mut matched = 0;
    let mut left_out = Vec::new();
    for name in &names {
        match replay(set, name, &items, &lookups, &ids, &recipes, shows) {
            Ok(true) => matched += 1,
            Ok(false) => left_out.push(name.as_str()),
            Err(error) => failures.push(error.to_string()),
        }
    }
    println!(
        "{matched} of {} scenarios replayed packet for packet, {} skipped (menu rules not known): {}",
        names.len(),
        left_out.len(),
        left_out.join(", ")
    );
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
    assert_eq!((matched, &*left_out), (matching, skipped));
    let _ = to_hex;
    Ok(())
}

/// Every stack the real server sent in these scenarios decodes and encodes back
/// to the same bytes, including enchantments, damage, names and unbreakable.
#[test]
fn slots_and_components_from_the_real_server_round_trip() -> Result {
    fn round_trip<P: Packet>(wire: &str) -> Result {
        let packet = decode_clientbound::<P>(wire)?;
        let again = packet.encode()?;
        assert_eq!(to_hex(&again[1..]), wire, "re-encoded packet differs");
        Ok(())
    }
    let mut total = 0;
    let mut with_components = 0;
    for entry in fs::read_dir(dir("traces"))? {
        let path = entry?.path();
        if path.file_name().and_then(|n| n.to_str()) == Some("items.json")
            || path.file_name().and_then(|n| n.to_str()) == Some("enchantments.json")
            || path.extension().and_then(|e| e.to_str()) != Some("json")
        {
            continue;
        }
        let trace: Value = serde_json::from_slice(&fs::read(&path)?)?;
        // Registry dumps (items, enchantments, banner patterns) have no ticks.
        let Some(ticks) = trace["ticks"].as_array() else {
            continue;
        };
        for tick in ticks.iter().skip(1) {
            for p in tick["packets"].as_array().ok_or("packets")? {
                let (Some(kind), Some(wire)) = (p["type"].as_str(), p["wire"].as_str()) else {
                    continue;
                };
                match kind {
                    "recv_container_set_content" => round_trip::<ContainerSetContent>(wire)?,
                    "recv_container_set_slot" => round_trip::<ContainerSetSlot>(wire)?,
                    "recv_set_cursor_item" => round_trip::<SetCursorItem>(wire)?,
                    "recv_set_player_inventory" => round_trip::<SetPlayerInventory>(wire)?,
                    _ => continue,
                }
                total += 1;
                if kind == "recv_container_set_slot"
                    && !decode_clientbound::<ContainerSetSlot>(wire)?
                        .item
                        .added
                        .is_empty()
                {
                    with_components += 1;
                }
            }
        }
    }
    println!("{total} packets round-trip, {with_components} slots with components");
    assert!(total > 100);
    assert!(with_components > 0);
    Ok(())
}

/// Stacks with every kind of component the real server could give (37 stacks:
/// enchantments, attributes, food, tools, books, banners, fireworks, potions,
/// containers, profiles, variants and more) decode and encode back to the same bytes.
#[test]
fn stacks_with_many_component_kinds_round_trip() -> Result {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("traces")
        .join("1.21.11-components")
        .join("components_give.json");
    let trace: Value = serde_json::from_slice(&fs::read(&path)?)?;
    let mut slots = 0;
    let mut kinds = std::collections::BTreeSet::new();
    for tick in trace["ticks"].as_array().ok_or("ticks")?.iter().skip(1) {
        for p in tick["packets"].as_array().ok_or("packets")? {
            let (Some(kind), Some(wire)) = (p["type"].as_str(), p["wire"].as_str()) else {
                continue;
            };
            let items: Vec<Slot> = match kind {
                "recv_container_set_slot" => {
                    let packet = decode_clientbound::<ContainerSetSlot>(wire)
                        .map_err(|e| format!("tick {}: {e}: {wire}", tick["tick"]))?;
                    assert_eq!(to_hex(&packet.encode()?[1..]), wire, "slot packet differs");
                    vec![packet.item]
                }
                "recv_container_set_content" => {
                    let packet = decode_clientbound::<ContainerSetContent>(wire)?;
                    assert_eq!(to_hex(&packet.encode()?[1..]), wire, "content differs");
                    packet.items
                }
                _ => continue,
            };
            for item in items {
                for component in &item.added {
                    kinds.insert(component.id());
                }
                slots += usize::from(!item.is_empty());
            }
        }
    }
    println!("{slots} stacks, {} component kinds", kinds.len());
    assert!(slots >= 37);
    assert!(kinds.len() >= 25, "only {} component kinds", kinds.len());
    Ok(())
}

/// The built-in slot rules of the furnace, enchanting table, brewing stand,
/// smithing table and loom equal what the real client's slots accepted, for
/// every item, and how many each slot holds.
#[test]
fn machine_slot_rules_match_the_real_clients_slots() -> Result {
    let traces = dir("traces");
    let list: Value = serde_json::from_slice(&fs::read(traces.join("items.json"))?)?;
    let names: Vec<&str> = list
        .as_array()
        .ok_or("items")?
        .iter()
        .filter_map(|e| e["name"].as_str())
        .collect();
    let rules = MachineRules::vanilla();
    let mut seen = 0;
    for (file, machine) in [
        ("furnace_slot_validity_and_shift", Machine::Furnace),
        ("enchanting_slot_validity", Machine::Enchanting),
        ("brewing_slot_validity", Machine::Brewing),
        ("smithing_slot_validity", Machine::Smithing),
        ("loom_slot_validity", Machine::Loom),
    ] {
        let trace: Value = serde_json::from_slice(&fs::read(traces.join(format!("{file}.json")))?)?;
        let ui = trace["ticks"]
            .as_array()
            .ok_or("ticks")?
            .iter()
            .map(|tick| &tick["ui"])
            .find(|ui| ui["rules"].is_array())
            .ok_or("no rules recorded")?;
        for slot in 0..machine.slots() {
            let rule = rules.rule(machine, slot).ok_or("rule")?;
            let accepted: std::collections::HashSet<usize> = ui["rules"][slot]
                .as_array()
                .ok_or("slot rules")?
                .iter()
                .filter_map(|id| id.as_u64().map(|id| id as usize))
                .collect();
            for (id, name) in names.iter().enumerate() {
                assert_eq!(
                    rule.accepts(name),
                    accepted.contains(&id),
                    "{machine:?} slot {slot} item {name}"
                );
            }
            assert_eq!(
                i64::from(rule.limit),
                ui["limits"][slot].as_i64().ok_or("limit")?,
                "{machine:?} slot {slot} limit"
            );
            seen += 1;
        }
    }
    assert_eq!(seen, 18);
    Ok(())
}

/// The trade list the real server sent decodes and encodes back to the same bytes.
#[test]
fn merchant_offers_round_trip() -> Result {
    let trace: Value = serde_json::from_slice(&fs::read(
        dir_in("1.21.11-trading", "traces").join("merchant_trades.json"),
    )?)?;
    let mut found = 0;
    for tick in trace["ticks"].as_array().ok_or("ticks")?.iter().skip(1) {
        for p in tick["packets"].as_array().ok_or("packets")? {
            if p["type"] == "recv_merchant_offers" {
                let wire = p["wire"].as_str().ok_or("wire")?;
                let packet = decode_clientbound::<MerchantOffers>(wire)?;
                assert_eq!(packet.offers.len(), 9);
                assert_eq!(to_hex(&packet.encode()?[1..]), wire);
                found += 1;
            }
        }
    }
    assert_eq!(found, 1);
    Ok(())
}

/// Villager trading: selecting a trade, scrolling the list and taking a
/// result, packet for packet with the real client (`1.21.11-trading`).
#[test]
fn trading_matches_the_real_client() -> Result {
    let traces = dir_in("1.21.11-trading", "traces");
    let (items, ids) = registry(&traces.join("items.json"))?;
    let lookups = lookups(&traces.join("enchantments.json"))?;
    assert!(replay(
        "1.21.11-trading",
        "001_merchant_trades",
        &items,
        &lookups,
        &ids,
        &recorded_recipes()?,
        false,
    )?);
    Ok(())
}

/// The lectern's page and take-book buttons send the same container button
/// packets as the real client, with the page and book it was shown
/// (`1.21.11-lectern`).
#[test]
fn lectern_buttons_match_the_real_client() -> Result {
    let set = "1.21.11-lectern";
    let traces = dir_in(set, "traces");
    let (items, ids) = registry(&traces.join("items.json"))?;
    let lookups = lookups(&traces.join("enchantments.json"))?;
    let scenario: Value = serde_json::from_slice(&fs::read(
        dir_in(set, "scenarios").join("001_lectern_pages.json"),
    )?)?;
    let trace: Value = serde_json::from_slice(&fs::read(traces.join("lectern_pages.json"))?)?;
    let inventory = initial_inventory(&scenario, &ids, &lookups)?;
    let mut replay = Replay::new(&items, &lookups, inventory);
    let events = scenario["events"].as_array().ok_or("events")?;
    let mut pressed = 0;
    for tick in trace["ticks"].as_array().ok_or("ticks")?.iter().skip(1) {
        let number = tick["tick"].as_i64().ok_or("tick")?;
        let mut real = Vec::new();
        for p in tick["packets"].as_array().ok_or("packets")? {
            let kind = p["type"].as_str().ok_or("type")?;
            if kind.starts_with("recv_") {
                replay.apply_received(kind, p["wire"].as_str().ok_or("wire")?)?;
            } else if kind == "container_button" {
                let mut bytes = vec![u8::try_from(ContainerButtonClick::ID)?];
                bytes.extend(from_hex(p["wire"].as_str().ok_or("wire")?)?);
                real.push(ContainerButtonClick::decode(&bytes)?.button);
            }
        }
        let mut ours = Vec::new();
        for event in events.iter().filter(|e| e["tick"].as_i64() == Some(number)) {
            let ui = &event["ui"];
            if ui["mouse"] != "press" || ui["centered"] != true {
                continue;
            }
            let open = replay
                .inventory
                .open_container
                .as_ref()
                .ok_or("no lectern")?;
            let page = open.properties.get(&0).copied().unwrap_or(0) as usize;
            let pages = replay
                .inventory
                .menu_slot(0)
                .map_or(0, lectern_ui::page_count);
            let point = (
                ui["x"].as_f64().ok_or("x")? as f32,
                ui["y"].as_f64().ok_or("y")? as f32,
            );
            if let Some(button) = lectern_ui::press(point, page, pages, true) {
                ours.push(button as i8);
                pressed += 1;
            }
        }
        assert_eq!(ours, real, "tick {number}");
    }
    assert_eq!(pressed, 5);
    Ok(())
}
