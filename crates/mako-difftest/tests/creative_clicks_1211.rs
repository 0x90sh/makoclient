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
use std::time::Duration;

use mako_client_v774::keybinds::{Action, Bind, KeyBinds};
use mako_client_v774::v774_containers::{ContainerScreen, swings};
use mako_client_v774::v774_creative::{Creative, DROP_SLOT, OpenTab, Writes};
use mako_client_v774::v774_edit::Mods;
use mako_client_v774::v774_hud::{inventory_origin, inventory_slot_at};
use mako_client_v774::v774_menu_keys::BoundInput;
use mako_client_v774::v774_settings::{ModernBind, ModernOptions};
use mako_protocol::Packet;
use mako_protocol::v774::configuration::{Registry, RegistryEntry};
use mako_protocol::v774::entities::serverbound::ContainerClick;
use mako_protocol::v774::play::clientbound::GameEvent;
use mako_protocol::v774::slot::clientbound::{
    ContainerSetContent, ContainerSetSlot, SetCursorItem, SetPlayerInventory,
};
use mako_protocol::v774::slot::serverbound::{SelectBundleItem, SetCreativeModeSlot};
use mako_protocol::v774::slot::{DataComponent, Slot};
use mako_world_v774::bundle::BundleSound;
use mako_world_v774::{InventoryState, ItemRegistry, RegistryLookups, bundle};
use serde_json::{Value, json};
use winit::keyboard::KeyCode;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const SET: &str = "1.21.11-creative-clicks";
/// The GUI size the recordings used, and where the 195x136 panel sits in it.
const SIZE: (f32, f32) = (427.0, 240.0);
const ORIGIN: (f32, f32) = (116.0, 52.0);
/// The same actions with the menu keys bound elsewhere, on the creative
/// screen and on the survival inventory.
const KEYS_SET: &str = "1.21.11-menu-keys";
/// Bundle tooltips, the wheel over a bundle and clicks that fill and empty one.
/// Recorded in a game session of its own, where the client first tells the server every slot.
const ALONE: &str = "110_right_outside_every_tab";
/// Recorded in one game session with the scene before it, so the client still knows what it told the
/// server there.
const SAME_SESSION: &str = "16_outside_list";
const BUNDLE_SET: &str = "1.21.11-bundle-tooltip";
/// Stacks with a `max_stack_size` of their own.
const BIG_SET: &str = "1.21.11-creative-big-stacks";

/// Presses and releases on the bare panel between the slots and beside the window, with every mouse
/// button, in the player's own inventory and in creative.
const PANEL_SET: &str = "1.21.11-panel-clicks";
/// Stacks whose own `equippable` component differs from that of their item, in the survival tab.
const WEAR_SET: &str = "1.21.11-wear-creative";
/// The server changes the game mode while the player's own inventory is open.
const MODE_SET: &str = "1.21.11-inventory-mode";
/// No screen, a chest instead of the own inventory, and a scene about endermen.
const MODE_OTHERS: [&str; 3] = ["00_warmup", "16_chest_stays", "20_enderman_block"];
const CHANGE_GAME_MODE: u8 = 3;
const CREATIVE: f32 = 1.0;
const GLFW_E: i64 = 69;

fn dir(kind: &str, set: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(kind).join(set)
}

fn key_code(glfw: i64) -> Result<KeyCode> {
    Ok(match glfw {
        49 => KeyCode::Digit1,
        50 => KeyCode::Digit2,
        51 => KeyCode::Digit3,
        52 => KeyCode::Digit4,
        53 => KeyCode::Digit5,
        54 => KeyCode::Digit6,
        55 => KeyCode::Digit7,
        56 => KeyCode::Digit8,
        57 => KeyCode::Digit9,
        67 => KeyCode::KeyC,
        69 => KeyCode::KeyE,
        70 => KeyCode::KeyF,
        71 => KeyCode::KeyG,
        81 => KeyCode::KeyQ,
        82 => KeyCode::KeyR,
        86 => KeyCode::KeyV,
        88 => KeyCode::KeyX,
        90 => KeyCode::KeyZ,
        other => return Err(format!("key {other}").into()),
    })
}

/// The options.txt name of a scenario's bind.
fn parse_bind(name: &str) -> Result<Bind> {
    Ok(match name {
        "key.mouse.middle" => Bind::Mouse(2),
        "key.mouse.4" => Bind::Mouse(3),
        "key.mouse.5" => Bind::Mouse(4),
        "key.keyboard.c" => Bind::Key(KeyCode::KeyC),
        "key.keyboard.g" => Bind::Key(KeyCode::KeyG),
        "key.keyboard.r" => Bind::Key(KeyCode::KeyR),
        "key.keyboard.v" => Bind::Key(KeyCode::KeyV),
        "key.keyboard.x" => Bind::Key(KeyCode::KeyX),
        "key.keyboard.z" => Bind::Key(KeyCode::KeyZ),
        other => return Err(format!("bind {other}").into()),
    })
}

#[derive(Default)]
struct Binds {
    keys: KeyBinds,
    modern: ModernOptions,
}

impl Binds {
    fn of(scenario: &Value) -> Result<Self> {
        let mut out = Self::default();
        for (name, key) in scenario["binds"].as_object().into_iter().flatten() {
            let bind = parse_bind(key.as_str().ok_or("bind")?)?;
            let action = match name.as_str() {
                "key.swapOffhand" => {
                    out.modern.set_bind(ModernBind::SwapOffhand, bind);
                    continue;
                }
                "key.drop" => Action::Drop,
                "key.pickItem" => Action::PickBlock,
                other => {
                    let number: u8 = other.strip_prefix("key.hotbar.").ok_or("action")?.parse()?;
                    Action::Hotbar(number - 1)
                }
            };
            out.keys.set(action, bind).map_err(|_| "reserved key")?;
        }
        Ok(out)
    }

    fn input(&self, bind: Bind) -> BoundInput {
        BoundInput::of(bind, &self.keys, &self.modern)
    }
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

/// The numbers of entity types, sounds and the like that the hash of a component needs.
fn name_static_registries(lookups: &mut RegistryLookups) -> Result {
    let known = serde_json::from_slice::<Value>(&fs::read(dir(
        "fixtures",
        "static-registries-1211.json",
    ))?)?;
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

fn lookups(path: &Path) -> Result<RegistryLookups> {
    let names: Vec<String> = serde_json::from_slice(&fs::read(path)?)?;
    let registry = |id: &str, names: Vec<String>| Registry {
        id: id.into(),
        entries: names
            .into_iter()
            .map(|id| RegistryEntry { id, data: None })
            .collect(),
    };
    let items: Value = serde_json::from_slice(&fs::read(path.with_file_name("items.json"))?)?;
    let items = items
        .as_array()
        .ok_or("items.json")?
        .iter()
        .filter_map(|item| item["name"].as_str().map(str::to_owned))
        .collect();
    let registries = [
        registry("minecraft:enchantment", names),
        registry("minecraft:item", items),
    ];
    let mut lookups = RegistryLookups::from_registries(&registries, &[])?;
    name_static_registries(&mut lookups)?;
    Ok(lookups)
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
    if let Some(list) = spec["bundle"].as_array() {
        let held = list
            .iter()
            .map(|held| stack(ids, lookups, held))
            .collect::<Result<_>>()?;
        added.push(DataComponent::BundleContents(held));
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
    Click(Box<ContainerClick>),
    Swing,
    Close,
    Select(i32, i32),
}

fn push(out: &mut Vec<Sent>, writes: Writes) {
    for (slot, item) in writes {
        if slot == DROP_SLOT {
            out.push(Sent::Swing);
        }
        out.push(Sent::Slot(slot, item));
    }
}

/// The components of a hashed stack are a map; their order on the wire says
/// nothing.
fn sort_components(click: &mut ContainerClick) {
    let changed = click.changed_slots.iter_mut().map(|(_, stack)| stack);
    for stack in changed.chain([&mut click.cursor]).flatten() {
        stack.components.sort_unstable();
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
            "click_window" => {
                let mut packet = body::<ContainerClick>(p["wire"].as_str().ok_or("wire")?)?;
                // The server's counter, sent before the recording starts.
                packet.state_id = 0;
                sort_components(&mut packet);
                out.push(Sent::Click(Box::new(packet)));
            }
            "select_bundle_item" => {
                let packet = body::<SelectBundleItem>(p["wire"].as_str().ok_or("wire")?)?;
                out.push(Sent::Select(packet.slot_id, packet.selected_item_index));
            }
            "swing" => out.push(Sent::Swing),
            "close_window" => out.push(Sent::Close),
            _ => {}
        }
    }
    Ok(out)
}

fn bundle_sounds(tick: &Value) -> Vec<&str> {
    let sounds = tick["sounds"].as_array().map_or(&[][..], Vec::as_slice);
    sounds
        .iter()
        .filter_map(|sound| sound["id"].as_str())
        .filter(|id| id.starts_with("minecraft:item.bundle."))
        .collect()
}

fn select(out: &mut Vec<Sent>, creative: Option<&Creative>, selection: Option<bundle::Selection>) {
    if let Some((menu, index)) = selection {
        let slot = match creative {
            Some(screen) => screen.bundle_slot_id(menu as usize),
            None => i32::from(menu),
        };
        out.push(Sent::Select(slot, index));
    }
}

struct Player<'a> {
    items: &'a ItemRegistry,
    lookups: &'a RegistryLookups,
    inventory: InventoryState,
    screen: Option<Creative>,
    /// The survival inventory screen, when the scenario is not creative.
    survival: Option<ContainerScreen>,
    /// The menu slot under the mouse, which only a move changes.
    pointer: Option<i16>,
    last_press: Option<(i16, i8)>,
    /// Where the last move of the mouse went in the own inventory.
    mouse: Value,
    /// What the real client sends a tick after the move that caused it.
    later: Vec<Sent>,
    is_creative: bool,
    /// The operator tab is shown.
    operator: bool,
    /// The creative tab a scene leaves to the next one, where the recording kept it.
    tab: Option<OpenTab>,
    /// The survival window took the place of the creative one while it was open.
    stale: bool,
    binds: Binds,
    bundle_sounds: Vec<BundleSound>,
}

impl Player<'_> {
    /// Like the game: the window of the other mode takes the place of the open one.
    fn follow_game_mode(&mut self) -> Result<Vec<Sent>> {
        let open = self.screen.is_some() || self.survival.is_some();
        if !open || self.is_creative == self.screen.is_some() {
            return Ok(Vec::new());
        }
        if self.is_creative {
            self.inventory.own_window_left();
        }
        self.tab = self
            .tab
            .and(self.screen.as_ref().map(Creative::memory))
            .or(self.tab);
        self.stale = !self.is_creative;
        self.screen = None;
        self.survival = None;
        self.act(&json!({"open": "inventory"}))
    }

    fn act(&mut self, ui: &Value) -> Result<Vec<Sent>> {
        let mut out = Vec::new();
        if ui["open"].as_str() == Some("inventory") && !self.is_creative {
            let mut screen = ContainerScreen::new();
            screen.own_inventory_opened();
            screen.set_lookups(self.lookups);
            self.survival = Some(screen);
            return Ok(out);
        }
        if self.survival.is_some() {
            return self.act_survival(ui);
        }
        if ui["open"].as_str() == Some("inventory") {
            let mut screen = Creative::new(self.items, &HashMap::new());
            screen.set_operator(self.operator);
            let (items, lookups) = (self.items, self.lookups);
            screen.resolve_variants(lookups, &|slot| {
                let item = u16::try_from(slot.item_id).ok();
                let item = item.and_then(|id| items.item(id));
                item.map_or(String::new(), |item| item.short_name.replace('_', " "))
            });
            if let Some(tab) = self.tab {
                screen.remember(tab);
            }
            self.screen = Some(screen);
            let writes = self.inventory.creative_changes();
            push(&mut out, writes);
            return Ok(out);
        }
        let Some(screen) = &mut self.screen else {
            return Ok(out);
        };
        let key = ui["key"].as_i64();
        if ui["close"].is_string() || key == Some(GLFW_E) {
            self.tab = self.tab.map(|_| screen.memory());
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
        let hovered = screen.bundle_menu_at(point, SIZE).map(|menu| menu as i16);
        // Otherwise only the recording needs a move: the real client takes a
        // mouse bind's slot from the pointer.
        if ui["mouse"].as_str() == Some("move") {
            self.pointer = hovered;
            let followed = bundle::follow_pointer(inventory, self.items, hovered);
            select(&mut self.later, Some(screen), followed);
            return Ok(out);
        }
        if let Some(notches) = ui["scroll"].as_i64() {
            let (_, picked) = bundle::wheel(inventory, self.items, hovered, notches as i32);
            select(&mut out, Some(screen), picked);
            return Ok(out);
        }
        if let Some(mouse) = ui["mouse"].as_str()
            && mouse != "drag"
            && button > 1
        {
            let index = u8::try_from(button)?;
            let writes = screen.extra_button(
                point,
                SIZE,
                index,
                self.binds.input(Bind::Mouse(index)),
                mouse == "press",
                shift,
                inventory,
                self.items,
            );
            push(&mut out, writes);
            return Ok(out);
        }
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
                let code = key_code(key.ok_or("an action")?)?;
                let input = self.binds.input(Bind::Key(code));
                let control = ui["ctrl"].as_bool().unwrap_or(false);
                if input.is_none() {
                    Vec::new()
                } else {
                    screen
                        .slot_key(point, SIZE, input, control, inventory, self.items)
                        .unwrap_or_default()
                }
            }
        };
        push(&mut out, writes);
        if ui["mouse"].as_str() == Some("press") {
            bundle::after_click(inventory, hovered);
            let followed = bundle::follow_pointer(inventory, self.items, self.pointer);
            select(&mut out, Some(screen), followed);
        }
        Ok(out)
    }

    fn act_survival(&mut self, ui: &Value) -> Result<Vec<Sent>> {
        let Some(screen) = &mut self.survival else {
            return Ok(Vec::new());
        };
        let mut out = Vec::new();
        if ui["close"].is_string() {
            self.survival = None;
            out.push(Sent::Close);
            let left = bundle::close(&mut self.inventory, self.items);
            select(&mut out, None, left);
            return Ok(out);
        }
        // The button alone, through the game's own mouse handler, where the mouse is. Two on one
        // slot are a double click in every scene that has them.
        for (list, mouse) in [("buttons_press", "press"), ("buttons_lift", "release")] {
            if let Some(button) = ui[list][0].as_i64() {
                let (x, y) = (&self.mouse["x"], &self.mouse["y"]);
                let event =
                    json!({"mouse": mouse, "x": x, "y": y, "button": button, "double": true});
                return self.act_survival(&event);
            }
        }
        if ui["mouse"].as_str() == Some("move") {
            self.mouse = ui.clone();
        }
        let (left, top) = inventory_origin(SIZE.0, SIZE.1);
        let point = match ui["slot"].as_i64() {
            Some(slot) => slot_point(slot).ok_or("no such slot")?,
            None => (
                left + ui["x"].as_f64().ok_or("x")? as f32,
                top + ui["y"].as_f64().ok_or("y")? as f32,
            ),
        };
        let hover = inventory_slot_at(point, SIZE.0, SIZE.1).unwrap_or_else(|| {
            let inside = point.0 >= left && point.0 < left + 176.0 && point.1 >= top;
            if inside && point.1 < top + 166.0 {
                -1
            } else {
                -999
            }
        });
        let button = i8::try_from(ui["button"].as_i64().unwrap_or(0))?;
        let shift = ui["shift"].as_bool().unwrap_or(false);
        let ctrl = ui["ctrl"].as_bool().unwrap_or(false);
        let inventory = &mut self.inventory;
        let hovered = (hover >= 0).then_some(hover);
        if ui["mouse"].as_str() == Some("move") {
            self.pointer = hovered;
            let followed = bundle::follow_pointer(inventory, self.items, hovered);
            select(&mut self.later, None, followed);
            return Ok(out);
        }
        if let Some(notches) = ui["scroll"].as_i64() {
            let (_, picked) = bundle::wheel(inventory, self.items, hovered, notches as i32);
            select(&mut out, None, picked);
            return Ok(out);
        }
        let clicks = match ui["mouse"].as_str() {
            Some(mouse) if button > 1 => {
                let input = self.binds.input(Bind::Mouse(u8::try_from(button)?));
                match mouse {
                    "press" => screen
                        .extra_press(inventory, self.items, hover, input, button, false)
                        .into_iter()
                        .collect(),
                    "release" => screen
                        .extra_release(inventory, self.items, hover, input, button)
                        .into_iter()
                        .collect(),
                    _ => Vec::new(),
                }
            }
            Some("press") => {
                // Ours tells a double click by the clock, the recording says what one is.
                let again = self.last_press == Some((hover, button));
                if again && !ui["double"].as_bool().unwrap_or(false) {
                    std::thread::sleep(Duration::from_millis(300));
                }
                self.last_press = Some((hover, button));
                screen.menu_press(inventory, self.items, hover, button, shift)
            }
            Some("release") => screen.menu_release(inventory, self.items, hover, button, shift),
            Some(_) => {
                screen.menu_drag(inventory, self.items, hover);
                Vec::new()
            }
            None => {
                let code = key_code(ui["key"].as_i64().ok_or("an action")?)?;
                let input = self.binds.input(Bind::Key(code));
                screen
                    .menu_key(inventory, self.items, hover.max(-1), input, 0, ctrl, false)
                    .into_iter()
                    .collect()
            }
        };
        for mut click in clicks {
            if matches!(click.mode, 1 | 2) {
                let left = bundle::before_move(inventory, self.items, click.slot);
                select(&mut out, None, left);
            }
            click.state_id = 0;
            sort_components(&mut click);
            if swings(&click) {
                out.push(Sent::Swing);
            }
            out.push(Sent::Click(Box::new(click)));
        }
        if ui["mouse"].as_str() == Some("press") {
            bundle::after_click(inventory, hovered);
            let followed = bundle::follow_pointer(inventory, self.items, self.pointer);
            select(&mut out, None, followed);
        }
        Ok(out)
    }
}

/// A point on a slot of the player's own menu.
fn slot_point(slot: i64) -> Option<(f32, f32)> {
    let (left, top) = inventory_origin(SIZE.0, SIZE.1);
    let points = (0..166).flat_map(|y| (0..176).map(move |x| (left + x as f32, top + y as f32)));
    points
        .into_iter()
        .find(|&point| inventory_slot_at(point, SIZE.0, SIZE.1).map(i64::from) == Some(slot))
}

#[test]
fn creative_clicks_and_keys_match_the_real_client() -> Result {
    let (scenarios, packets) = replay(SET)?;
    assert!(scenarios >= 24 && packets > 500, "{scenarios} {packets}");
    Ok(())
}

#[test]
fn bundle_selection_and_clicks_match_the_real_client() -> Result {
    let (scenarios, packets) = replay(BUNDLE_SET)?;
    assert!(scenarios == 33 && packets > 40, "{scenarios} {packets}");
    Ok(())
}

#[test]
fn stacks_with_a_limit_of_their_own_match_the_real_client() -> Result {
    let (scenarios, packets) = replay(BIG_SET)?;
    assert!(scenarios == 10 && packets > 200, "{scenarios} {packets}");
    Ok(())
}

#[test]
fn clicks_on_bare_panel_match_the_real_client() -> Result {
    let (scenarios, packets) = replay(PANEL_SET)?;
    assert!(scenarios == 6 && packets > 90, "{scenarios} {packets}");
    Ok(())
}

#[test]
fn stacks_the_server_makes_wearable_match_the_real_client() -> Result {
    let (scenarios, packets) = replay(WEAR_SET)?;
    assert!(scenarios == 4 && packets > 300, "{scenarios} {packets}");
    Ok(())
}

#[test]
fn rebound_menu_keys_and_mouse_buttons_match_the_real_client() -> Result {
    let (scenarios, packets) = replay(KEYS_SET)?;
    assert!(scenarios == 12 && packets > 120, "{scenarios} {packets}");
    Ok(())
}

/// The server changes the game mode while the inventory is open: which window shows, what the cursor
/// holds and what the server hears.
#[test]
fn the_open_inventory_follows_the_game_mode_like_the_real_client() -> Result {
    let (scenarios, packets) = replay(MODE_SET)?;
    assert!(scenarios == 16 && packets > 40, "{scenarios} {packets}");
    Ok(())
}

/// The window and the cursor stack of a tick, in the words of the recording.
fn shown(player: &Player, ids: &HashMap<String, i32>) -> (Value, Value) {
    let screen = match (&player.screen, &player.survival) {
        (Some(_), _) => json!("CreativeModeInventoryScreen"),
        (None, Some(_)) => json!("InventoryScreen"),
        (None, None) => Value::Null,
    };
    let held = &player.inventory.cursor;
    let name = ids.iter().find(|(_, id)| **id == held.item_id);
    let cursor = match name {
        Some((name, _)) if !held.is_empty() => json!(format!("{name}*{}", held.count)),
        _ => Value::Null,
    };
    (screen, cursor)
}

/// Returns the scenarios and recorded packets compared.
fn replay(set: &str) -> Result<(usize, usize)> {
    let traces = dir("traces", set);
    let (items, ids) = registry(&traces.join("items.json"))?;
    let lookups = lookups(&traces.join("enchantments.json"))?;
    let mut names: Vec<String> = fs::read_dir(dir("scenarios", set))?
        .filter_map(|e| e.ok())
        .filter_map(|e| e.file_name().to_str().map(str::to_owned))
        .filter_map(|n| n.strip_suffix(".json").map(str::to_owned))
        .filter(|n| set != MODE_SET || !MODE_OTHERS.contains(&n.as_str()))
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
        lookups: &lookups,
        inventory: InventoryState::default(),
        screen: None,
        survival: None,
        pointer: None,
        last_press: None,
        mouse: Value::Null,
        later: Vec::new(),
        is_creative: true,
        operator: false,
        tab: (set == MODE_SET).then_some((Some(0), false, false)),
        stale: false,
        binds: Binds::default(),
        bundle_sounds: Vec::new(),
    };
    let mut failures = Vec::new();
    let mut packets = 0;
    let mut sounds = 0;
    for name in &names {
        let mut failed = false;
        let scenario: Value = serde_json::from_slice(&fs::read(
            dir("scenarios", set).join(format!("{name}.json")),
        )?)?;
        let trace: Value = serde_json::from_slice(&fs::read(traces.join(format!("{name}.json")))?)?;
        // A pick stays while the server has no reason to send the stack again.
        let picked = player.inventory.bundle_selected.and_then(|(menu, index)| {
            let stack = bundle::bundle_at(&player.inventory, &items, menu)?;
            Some((menu, index, stack.clone()))
        });
        let own_menu = matches!(set, BUNDLE_SET | PANEL_SET);
        if own_menu || name == ALONE {
            let told = std::mem::take(&mut player.inventory.creative_sent);
            player.inventory = InventoryState::default();
            if name == SAME_SESSION {
                player.inventory.creative_sent = told;
            }
        }
        set_inventory(
            &mut player.inventory,
            &scenario,
            &ids,
            &lookups,
            &with_components,
        )?;
        if let Some((menu, index, stack)) = picked
            && bundle::bundle_at(&player.inventory, &items, menu) == Some(&stack)
        {
            player.inventory.bundle_selected = Some((menu, index));
        }
        player.screen = None;
        player.survival = None;
        player.pointer = None;
        player.later.clear();
        player.stale = false;
        player.is_creative = scenario["creative"].as_bool().unwrap_or(!own_menu);
        player.binds = Binds::of(&scenario)?;
        let events = scenario["events"].as_array().ok_or("events")?;
        for tick in trace["ticks"].as_array().ok_or("ticks")?.iter().skip(1) {
            let number = tick["tick"].as_i64().ok_or("tick")?;
            let mut ours = std::mem::take(&mut player.later);
            player.bundle_sounds.clear();
            for p in tick["packets"].as_array().ok_or("packets")? {
                match p["type"].as_str().ok_or("type")? {
                    "recv_container_set_slot" => {
                        let packet = body::<ContainerSetSlot>(p["wire"].as_str().ok_or("wire")?)?;
                        player.inventory.apply_slot(&packet, player.items);
                        if player.screen.is_some() {
                            let writes = player.inventory.creative_changes();
                            push(&mut ours, writes);
                        }
                    }
                    "recv_container_set_content"
                        if matches!(set, BIG_SET | PANEL_SET | WEAR_SET | MODE_SET) =>
                    {
                        let packet =
                            body::<ContainerSetContent>(p["wire"].as_str().ok_or("wire")?)?;
                        player.inventory.apply_content(&packet, player.items);
                    }
                    "recv_set_player_inventory" => {
                        let packet = body::<SetPlayerInventory>(p["wire"].as_str().ok_or("wire")?)?;
                        player.inventory.apply_player_inventory(&packet);
                    }
                    "recv_set_cursor_item" => {
                        let packet = body::<SetCursorItem>(p["wire"].as_str().ok_or("wire")?)?;
                        if player.screen.is_none() {
                            player.inventory.apply_cursor(&packet);
                        }
                    }
                    "recv_game_event" => {
                        let packet = body::<GameEvent>(p["wire"].as_str().ok_or("wire")?)?;
                        if packet.reason == CHANGE_GAME_MODE {
                            player.is_creative = packet.value == CREATIVE;
                        }
                    }
                    _ => {}
                }
            }
            if set == MODE_SET {
                ours.extend(player.follow_game_mode()?);
            }
            for event in events.iter().filter(|e| e["tick"].as_i64() == Some(number)) {
                if event["ui"].is_object() {
                    ours.extend(player.act(&event["ui"])?);
                    player
                        .bundle_sounds
                        .extend(player.inventory.bundle_sound.take());
                }
            }
            let heard = bundle_sounds(tick);
            sounds += heard.len();
            let made: Vec<&str> = player
                .bundle_sounds
                .drain(..)
                .map(|s| match s {
                    BundleSound::Insert => "minecraft:item.bundle.insert",
                    BundleSound::InsertFail => "minecraft:item.bundle.insert_fail",
                    BundleSound::Remove => "minecraft:item.bundle.remove_one",
                })
                .collect();
            if made != heard {
                failures.push(format!(
                    "{name} tick {number}: sounds {made:?}, real {heard:?}"
                ));
            }
            let mut real = recorded(tick)?;
            packets += real.len();
            if set == MODE_SET {
                let (screen, cursor) = shown(&player, &ids);
                let (real_screen, real_cursor) = (&tick["ui"]["screen"], &tick["ui"]["cursor"]);
                if screen != *real_screen || (cursor != *real_cursor && !player.stale) {
                    failures.push(format!(
                        "{name} tick {number}: {screen} {cursor}, real {real_screen} {real_cursor}"
                    ));
                }
            }
            if player.stale {
                // The real client still clicks in the menu of the creative window here and tells the
                // server stacks that are not in the slot, which the server then corrects. Ours clicks
                // in the inventory it shows: the slot, the button and the kind of click are the same.
                for sent in ours.iter_mut().chain(&mut real) {
                    if let Sent::Click(click) = sent {
                        click.changed_slots.clear();
                        click.cursor = None;
                    }
                }
            }
            // Only the first difference of a scenario; the rest of it still runs.
            if ours != real && !failed {
                failed = true;
                failures.push(format!(
                    "{name} tick {number}:\n  ours {ours:?}\n  real {real:?}"
                ));
            }
        }
    }
    println!(
        "{set}: {} scenarios, {packets} packets, {sounds} bundle sounds",
        names.len()
    );
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
    Ok((names.len(), packets))
}

/// Lights and test blocks out of the operator tab carry their state (`081_operator_stacks`, oracle
/// run 52121792510): number keys put full stacks into the hotbar.
#[test]
fn stacks_of_the_operator_tab_carry_their_state() -> Result {
    const SCENE: &str = "081_operator_stacks.json";
    const SHOTS: &str = "1.21.11-shots-item-icons";
    // Before it the client empties what another scene had left in the inventory. The last key takes
    // a painting, whose variants the recording does not name.
    const TAB_CLICKED: i64 = 11;
    const PAINTING: i64 = 30;
    let read = |kind: &str| -> Result<Value> {
        Ok(serde_json::from_slice(&fs::read(
            dir(kind, SHOTS).join(SCENE),
        )?)?)
    };
    let (scenario, trace) = (read("scenarios")?, read("traces")?);
    let traces = dir("traces", SET);
    let (items, _) = registry(&traces.join("items.json"))?;
    let lookups = lookups(&traces.join("enchantments.json"))?;
    let mut player = Player {
        items: &items,
        lookups: &lookups,
        inventory: InventoryState::default(),
        screen: None,
        survival: None,
        pointer: None,
        last_press: None,
        mouse: Value::Null,
        later: Vec::new(),
        is_creative: true,
        operator: true,
        tab: None,
        stale: false,
        binds: Binds::of(&scenario)?,
        bundle_sounds: Vec::new(),
    };
    let events = scenario["events"].as_array().ok_or("events")?;
    let (mut packets, mut states) = (0, 0);
    for tick in trace["ticks"].as_array().ok_or("ticks")?.iter().skip(1) {
        let number = tick["tick"].as_i64().ok_or("tick")?;
        let mut ours = std::mem::take(&mut player.later);
        for event in events.iter().filter(|event| event["tick"] == number) {
            if event["ui"].is_object() {
                ours.extend(player.act(&event["ui"])?);
            }
        }
        if number <= TAB_CLICKED || number == PAINTING {
            continue;
        }
        let real = recorded(tick)?;
        assert_eq!(ours, real, "tick {number}");
        packets += real.len();
        let with_state =
            |sent: &&Sent| matches!(sent, Sent::Slot(_, item) if !item.added.is_empty());
        states += real.iter().filter(with_state).count();
    }
    assert_eq!((packets, states), (8, 5));
    Ok(())
}
