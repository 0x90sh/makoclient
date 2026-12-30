//! Recipe book and crafting against the real 1.21.11 client (scenario folder `1.21.11-crafting`,
//! recorded with `tools/oracle-1211`): our recipe book is driven with the same clicks and the
//! recipe packets the real server sent, and must send the same packets, tick for tick.

use std::collections::HashMap;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};

use mako_client_v774::v774_hud::inventory_origin;
use mako_client_v774::v774_recipe_book::{BookPacket, Ctx, RecipeBookUi, Screen, ghost_fuels};
use mako_protocol::Packet;
use mako_protocol::v774::configuration::clientbound::UpdateTags;
use mako_protocol::v774::play::serverbound::PlaceRecipe;
use mako_protocol::v774::recipe_book::clientbound::{
    PlaceGhostRecipe, RecipeBookAdd, RecipeBookRemove, RecipeBookSettings,
};
use mako_protocol::v774::recipe_book::serverbound::{ChangeRecipeBookSettings, SeenRecipe};
use mako_protocol::v774::slot::Slot;
use mako_world_v774::inventory::{MENU_CRAFTING, OpenContainer};
use mako_world_v774::{InventoryState, ItemRegistry, RegistryLookups};
use serde_json::Value;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const SET: &str = "1.21.11-crafting";
/// The GUI the oracle's frames have: 854x480 at scale 2.
const GUI: (f32, f32) = (427.0, 240.0);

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

fn with_id(id: i32, wire: &str) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut id = u32::try_from(id)?;
    while id >= 0x80 {
        bytes.push((id & 0x7f) as u8 | 0x80);
        id >>= 7;
    }
    bytes.push(id as u8);
    bytes.extend(from_hex(wire)?);
    Ok(bytes)
}

fn decode<P: Packet>(wire: &str) -> Result<P> {
    Ok(P::decode(&with_id(P::ID, wire)?)?)
}

fn json(kind: &str, name: &str) -> Result<Value> {
    Ok(serde_json::from_slice(&fs::read(
        dir(kind).join(format!("{name}.json")),
    )?)?)
}

fn items() -> Result<(ItemRegistry, HashMap<String, i32>)> {
    let list = json("traces", "items")?;
    let mut listing = Vec::new();
    let mut ids = HashMap::new();
    for (index, entry) in list.as_array().ok_or("items.json")?.iter().enumerate() {
        let name = entry["name"].as_str().ok_or("name")?.to_string();
        ids.insert(name.clone(), index as i32);
        listing.push((
            name,
            i32::try_from(entry["max"].as_i64().ok_or("max")?)?,
            serde_json::Map::new(),
        ));
    }
    Ok((ItemRegistry::from_listing(listing), ids))
}

/// The real item tags of 1.21.11 (the fixture the pack server also sends).
fn lookups() -> Result<RegistryLookups> {
    let hex = fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/update-tags-1211.hex"),
    )?;
    let tags = decode::<UpdateTags>(hex.trim())?;
    Ok(RegistryLookups::from_registries(&[], &tags.registries)?)
}

fn stack(ids: &HashMap<String, i32>, text: &Value) -> Slot {
    let Some(text) = text.as_str() else {
        return Slot::empty();
    };
    let (name, count) = text.split_once('*').unwrap_or((text, "1"));
    Slot {
        count: count.parse().unwrap_or(1),
        item_id: ids.get(name).copied().unwrap_or(0),
        ..Slot::empty()
    }
}

/// What the real client sent for the book in one tick.
fn real_packets(tick: &Value) -> Result<Vec<BookPacket>> {
    let mut out = Vec::new();
    for p in tick["packets"].as_array().into_iter().flatten() {
        let wire = p["wire"].as_str();
        match p["type"].as_str().ok_or("type")? {
            "recipe_seen" => out.push(BookPacket::Seen(decode::<SeenRecipe>(wire.ok_or("wire")?)?)),
            "recipe_settings" => out.push(BookPacket::Settings(
                decode::<ChangeRecipeBookSettings>(wire.ok_or("wire")?)?,
            )),
            "place_recipe" => out.push(BookPacket::Place(decode::<PlaceRecipe>(
                wire.ok_or("wire")?,
            )?)),
            _ => {}
        }
    }
    Ok(out)
}

struct Outcome {
    ticks: usize,
    packets: usize,
    ghosts: usize,
}

fn replay_book(name: &str) -> Result<Outcome> {
    let scenario = json("scenarios", name)?;
    let trace = json("traces", name)?;
    let (items, ids) = items()?;
    let lookups = lookups()?;
    let language = HashMap::new();
    let events = scenario["events"].as_array().ok_or("events")?;
    let table = events.iter().any(|e| e["open"]["kind"] == "crafting");
    let screen = if table {
        Screen::Table
    } else {
        Screen::Inventory
    };
    let mut book = RecipeBookUi::new();
    let mut inventory = InventoryState::default();
    let mut container = 0;
    let mut outcome = Outcome {
        ticks: 0,
        packets: 0,
        ghosts: 0,
    };
    let mut previous_slots: Option<Vec<Slot>> = None;
    for tick in trace["ticks"].as_array().ok_or("ticks")?.iter().skip(1) {
        let number = tick["tick"].as_i64().ok_or("tick")?;
        for p in tick["packets"].as_array().into_iter().flatten() {
            let wire = p["wire"].as_str();
            match p["type"].as_str().ok_or("type")? {
                "recv_recipe_book_add" => {
                    book.add(&decode::<RecipeBookAdd>(wire.ok_or("wire")?)?, &lookups)
                }
                "recv_recipe_book_remove" => {
                    book.remove(&decode::<RecipeBookRemove>(wire.ok_or("wire")?)?.display_ids)
                }
                "recv_recipe_book_settings" => {
                    book.settings(&decode::<RecipeBookSettings>(wire.ok_or("wire")?)?)
                }
                "recv_place_ghost_recipe" => {
                    book.set_ghost(&decode::<PlaceGhostRecipe>(wire.ok_or("wire")?)?, &lookups);
                    outcome.ghosts += 1;
                }
                _ => {}
            }
        }
        // The inventory the real client had when it handled this tick's clicks.
        if let Some(slots) = previous_slots.take() {
            inventory.player_slots = slots.clone();
            if table {
                inventory.open_container = Some(OpenContainer {
                    id: container,
                    kind: MENU_CRAFTING,
                    title: mako_protocol::v774::nbt::Nbt::String("Test".into()),
                    state_id: 0,
                    slots: slots.clone(),
                    properties: Default::default(),
                    mount: None,
                });
                // The player's storage sits at menu slots 10 to 45 on the table.
                for (index, slot) in slots.iter().enumerate().skip(10) {
                    inventory.player_slots[index - 1] = slot.clone();
                }
            }
        }
        let mut ours = Vec::new();
        for event in events.iter().filter(|e| e["tick"].as_i64() == Some(number)) {
            let ui = &event["ui"];
            if ui["mouse"] != "press" || ui["x"].is_null() {
                continue;
            }
            let origin = inventory_origin(book.layout(GUI.0), GUI.1);
            let point = (
                origin.0 + ui["x"].as_f64().ok_or("x")? as f32,
                origin.1 + ui["y"].as_f64().ok_or("y")? as f32,
            );
            let ctx = Ctx {
                inventory: &inventory,
                lookups: &lookups,
                items: &items,
                language: &language,
            };
            book.press(point, GUI, screen, container, ui["shift"] == true, &ctx);
            ours.extend(book.drain());
        }
        if book.typing() || tick["ui"].is_object() {
            let ctx = Ctx {
                inventory: &inventory,
                lookups: &lookups,
                items: &items,
                language: &language,
            };
            book.advance(1.0);
            book.prepare(screen, &ctx, &mut |_: &str| None);
            ours.extend(book.drain());
        }
        let real = real_packets(tick)?;
        if ours != real {
            return Err(format!(
                "{name} tick {number}:\n  ours {} packets {:?}\n  real {} packets {:?}",
                ours.len(),
                &ours[..ours.len().min(8)],
                real.len(),
                &real[..real.len().min(8)]
            )
            .into());
        }
        outcome.ticks += 1;
        outcome.packets += real.len();
        let ui = &tick["ui"];
        if let Some(list) = ui["slots"].as_array() {
            container = ui["window"].as_i64().unwrap_or(0) as i32;
            let mut slots: Vec<Slot> = list.iter().map(|text| stack(&ids, text)).collect();
            slots.resize(46, Slot::empty());
            previous_slots = Some(slots);
        }
    }
    Ok(outcome)
}

/// The fuel a furnace's ghost shows from its 150th turn on, read off 181 pictures of the real client
/// (`z_fuels_after_banners`, oracle run 52340249219).
const FUELS_IN_TURN: &str = "\
    black_banner bow fishing_rod ladder oak_sign spruce_sign birch_sign acacia_sign \
    jungle_sign dark_oak_sign pale_oak_sign mangrove_sign bamboo_sign cherry_sign \
    oak_hanging_sign spruce_hanging_sign birch_hanging_sign acacia_hanging_sign \
    cherry_hanging_sign jungle_hanging_sign dark_oak_hanging_sign pale_oak_hanging_sign \
    mangrove_hanging_sign bamboo_hanging_sign wooden_shovel wooden_sword wooden_spear \
    wooden_hoe wooden_axe wooden_pickaxe oak_door spruce_door birch_door jungle_door \
    acacia_door dark_oak_door pale_oak_door mangrove_door bamboo_door cherry_door oak_boat \
    spruce_boat birch_boat jungle_boat acacia_boat dark_oak_boat pale_oak_boat mangrove_boat \
    bamboo_raft cherry_boat oak_chest_boat spruce_chest_boat birch_chest_boat \
    jungle_chest_boat acacia_chest_boat dark_oak_chest_boat pale_oak_chest_boat \
    mangrove_chest_boat bamboo_chest_raft cherry_chest_boat white_wool orange_wool \
    magenta_wool light_blue_wool yellow_wool lime_wool pink_wool gray_wool light_gray_wool \
    cyan_wool purple_wool blue_wool brown_wool green_wool red_wool black_wool oak_button \
    spruce_button birch_button jungle_button acacia_button dark_oak_button pale_oak_button \
    mangrove_button bamboo_button cherry_button stick oak_sapling spruce_sapling \
    birch_sapling jungle_sapling acacia_sapling dark_oak_sapling pale_oak_sapling azalea \
    flowering_azalea mangrove_propagule cherry_sapling bowl white_carpet orange_carpet \
    magenta_carpet light_blue_carpet yellow_carpet lime_carpet pink_carpet gray_carpet \
    light_gray_carpet cyan_carpet purple_carpet blue_carpet brown_carpet green_carpet \
    red_carpet black_carpet dried_kelp_block crossbow bamboo dead_bush short_dry_grass \
    tall_dry_grass scaffolding loom barrel cartography_table fletching_table smithing_table \
    composter mangrove_roots leaf_litter lava_bucket coal_block blaze_rod coal charcoal \
    dark_oak_log dark_oak_wood stripped_dark_oak_log stripped_dark_oak_wood pale_oak_log \
    pale_oak_wood stripped_pale_oak_log stripped_pale_oak_wood oak_log oak_wood \
    stripped_oak_log stripped_oak_wood acacia_log acacia_wood stripped_acacia_log \
    stripped_acacia_wood birch_log birch_wood stripped_birch_log stripped_birch_wood \
    jungle_log jungle_wood stripped_jungle_log stripped_jungle_wood spruce_log spruce_wood \
    stripped_spruce_log stripped_spruce_wood mangrove_log mangrove_wood \
    stripped_mangrove_log stripped_mangrove_wood cherry_log cherry_wood stripped_cherry_log \
    stripped_cherry_wood bamboo_block stripped_bamboo_block oak_planks spruce_planks \
    birch_planks jungle_planks acacia_planks dark_oak_planks pale_oak_planks mangrove_planks";

#[test]
fn a_furnace_ghost_shows_the_fuels_in_the_order_of_the_real_client() -> Result {
    let (_, ids) = items()?;
    let mut names: Vec<&String> = ids.keys().collect();
    names.sort_by_key(|name| ids[*name]);
    let names: Vec<String> = names.into_iter().cloned().collect();
    let mut lookups = lookups()?;
    lookups.set_names("minecraft:item", &names);
    let mut fuels = Vec::new();
    ghost_fuels(&lookups, &mut fuels);
    assert_eq!(fuels.len(), 280);
    let first = 150;
    for (turn, name) in FUELS_IN_TURN.split_whitespace().enumerate() {
        let real = ids[&format!("minecraft:{name}")];
        assert_eq!(fuels[(first + turn) % fuels.len()], real, "{turn} {name}");
    }
    Ok(())
}

#[test]
fn the_recipe_book_sends_what_the_real_client_sends() -> Result {
    for name in ["b01_book_inventory", "b02_book_table"] {
        let outcome = replay_book(name)?;
        println!(
            "{name}: {} ticks, {} packets matched, {} ghost recipes",
            outcome.ticks, outcome.packets, outcome.ghosts
        );
        assert!(outcome.packets > 50, "{name} sent too little");
    }
    Ok(())
}
