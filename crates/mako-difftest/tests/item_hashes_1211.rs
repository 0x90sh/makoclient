//! What a click packet of 1.21.11 says about a stack: the hash of every component the item does not
//! have by itself, and the names of those it lacks. The real client took 315 stacks out of a slot and
//! put them back (`1.21.11-item-hashes`, runs 52303175174, 52309773949, 52318299114, 52321996859 and
//! 52324450832), with 102 of the 104 kinds of components; each of them, as the server sent it, must
//! get the same hashes from us.

use std::collections::BTreeMap;
use std::error::Error;
use std::fs;
use std::path::Path;

use mako_client_v774::v774_saved_hotbars::SavedHotbars;
use mako_protocol::Packet;
use mako_protocol::v774::configuration::{Registry, RegistryEntry};
use mako_protocol::v774::entities::serverbound::ContainerClick;
use mako_protocol::v774::slot::clientbound::{
    ContainerSetContent, ContainerSetSlot, SetPlayerInventory,
};
use mako_protocol::v774::slot::serverbound::SetCreativeModeSlot;
use mako_protocol::v774::slot::{DataComponent, Slot};
use mako_world_v774::menu_pointer::hashed_slot;
use mako_world_v774::{InventoryState, RegistryLookups};
use serde_json::Value;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

/// The inventory slot of the scenes, in the player's menu.
const SLOT: i16 = 9;

fn read(path: &str) -> Result<Value> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(path);
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}

fn decode<P: Packet>(wire: &str) -> Result<P> {
    let mut bytes = Vec::new();
    mako_protocol::codec::write_var_int(&mut bytes, P::ID);
    for at in (0..wire.len()).step_by(2) {
        bytes.push(u8::from_str_radix(&wire[at..at + 2], 16)?);
    }
    Ok(P::decode(&bytes)?)
}

fn strings(value: &Value) -> Vec<String> {
    let list = value.as_array().into_iter().flatten();
    list.filter_map(|name| Some(name.as_str()?.to_owned()))
        .collect()
}

fn lookups() -> Result<RegistryLookups> {
    let mut registries = Vec::new();
    let named = read("traces/1.21.11-tooltips/registry-names.json")?;
    let mut sent: Vec<(String, Vec<String>)> = named
        .as_object()
        .ok_or("registry names")?
        .iter()
        .map(|(id, names)| (id.clone(), strings(names)))
        .collect();
    let enchantments = strings(&read("traces/1.21.11-inventory/enchantments.json")?);
    sent.push(("minecraft:enchantment".into(), enchantments));
    for (id, names) in sent {
        let entries = names.into_iter().map(|id| RegistryEntry { id, data: None });
        registries.push(Registry {
            id,
            entries: entries.collect(),
        });
    }
    let mut lookups = RegistryLookups::from_registries(&registries, &[])?;
    let items = read("traces/1.21.11-inventory/items.json")?;
    let items: Vec<String> = items
        .as_array()
        .ok_or("items")?
        .iter()
        .filter_map(|item| Some(item["name"].as_str()?.to_owned()))
        .collect();
    lookups.set_names("minecraft:item", &items);
    let known = read("fixtures/static-registries-1211.json")?;
    for (registry, ids) in known.as_object().ok_or("static registries")? {
        let mut names = Vec::new();
        for (name, id) in ids.as_object().ok_or("ids")? {
            let id = id.as_u64().ok_or("id")? as usize;
            if names.len() <= id {
                names.resize(id + 1, String::new());
            }
            names[id].clone_from(name);
        }
        lookups.set_names(registry, &names);
    }
    Ok(lookups)
}

/// What a received packet puts into the slot of the scenes.
fn received(kind: &str, wire: &str) -> Result<Option<Slot>> {
    Ok(match kind {
        "recv_container_set_content" => {
            let packet = decode::<ContainerSetContent>(wire)?;
            (packet.container_id == 0)
                .then(|| packet.items.get(SLOT as usize).cloned())
                .flatten()
        }
        "recv_container_set_slot" => {
            let packet = decode::<ContainerSetSlot>(wire)?;
            (packet.container_id == 0 && packet.slot == SLOT).then_some(packet.item)
        }
        "recv_set_player_inventory" => {
            let packet = decode::<SetPlayerInventory>(wire)?;
            (packet.slot == i32::from(SLOT)).then_some(packet.item)
        }
        _ => None,
    })
}

#[test]
fn stacks_get_the_hashes_of_the_real_client() -> Result {
    let lookups = lookups()?;
    let (mut stacks, mut components, mut wrong) = (0, 0, Vec::new());
    let scenes = [
        "h1_component_kinds",
        "h2_components",
        "h3_components",
        "h4_more_components",
        "h5_filtered",
        "h6_predicate_texts",
        "h7_predicate_kinds",
    ];
    for scene in scenes {
        let trace = read(&format!("traces/1.21.11-item-hashes/{scene}.json"))?;
        let mut slot = Slot::empty();
        for tick in trace["ticks"].as_array().ok_or("ticks")? {
            for packet in tick["packets"].as_array().into_iter().flatten() {
                let (Some(kind), Some(wire)) = (packet["type"].as_str(), packet["wire"].as_str())
                else {
                    continue;
                };
                let at = format!("{scene} {}", tick["tick"]);
                match received(kind, wire) {
                    Ok(sent) => slot = sent.unwrap_or(slot),
                    Err(error) => wrong.push(format!("{at}: {kind}: {error}: {wire}")),
                }
                if kind != "click_window" {
                    continue;
                }
                let click = decode::<ContainerClick>(wire)?;
                let Some(real) = click.cursor else {
                    continue;
                };
                let ours = hashed_slot(&slot, &lookups).ok_or("nothing in the slot")?;
                let real_hashes: BTreeMap<_, _> = real.components.iter().copied().collect();
                let our_hashes: BTreeMap<_, _> = ours.components.iter().copied().collect();
                stacks += 1;
                components += real_hashes.len();
                if (ours.item_id, ours.item_count) != (real.item_id, real.item_count) {
                    wrong.push(format!("{at}: another stack"));
                }
                for (id, hash) in &real_hashes {
                    if our_hashes.get(id) != Some(hash) {
                        let name = lookups.name("minecraft:data_component_type", *id);
                        let ours = slot.added.iter().find(|component| component.id() == *id);
                        wrong.push(format!(
                            "{at}: {}: real {hash}, ours {:?} for {ours:?}",
                            name.unwrap_or("?"),
                            our_hashes.get(id)
                        ));
                    }
                }
                for id in our_hashes.keys().filter(|id| !real_hashes.contains_key(id)) {
                    wrong.push(format!("{at}: component {id} only in ours"));
                }
                let sorted = |mut ids: Vec<i32>| {
                    ids.sort_unstable();
                    ids
                };
                let removed = sorted(ours.remove_components);
                if removed != sorted(real.remove_components.clone()) {
                    wrong.push(format!(
                        "{at}: without {removed:?}, real {:?}",
                        real.remove_components
                    ));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}:\n{}", wrong.len(), wrong.join("\n"));
    assert_eq!((stacks, components), (315, 327));
    Ok(())
}

/// The real client saved nine hotbars and brought each back (`1.21.11-hotbar-file`, run
/// 52341185166). From the file it wrote we must bring back the same stacks.
#[test]
fn a_hotbar_file_of_the_real_client_gives_its_stacks() -> Result {
    let lookups = lookups()?;
    let file = read("traces/1.21.11-hotbar-file/hotbar-nbt.json")?;
    let file = file["hex"].as_str().ok_or("hex")?;
    let bytes: std::result::Result<Vec<u8>, _> = (0..file.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&file[at..at + 2], 16))
        .collect();
    let saved = SavedHotbars::of_the_game(&bytes?).ok_or("hotbar.nbt")?;
    let trace = read("traces/1.21.11-hotbar-file/hotbar_file.json")?;
    // Components and enchantments are maps, whose order the real client changes.
    let sorted = |mut stack: Slot| {
        for component in &mut stack.added {
            if let DataComponent::Enchantments(all) | DataComponent::StoredEnchantments(all) =
                component
            {
                all.sort_unstable();
            }
        }
        stack
            .added
            .sort_by_cached_key(|component| format!("{component:?}"));
        stack.removed.sort_unstable();
        stack
    };
    let mut wrong = Vec::new();
    let (mut rows, mut with_components) = (0, 0);
    for tick in trace["ticks"].as_array().ok_or("ticks")? {
        let mut real = Vec::new();
        for packet in tick["packets"].as_array().into_iter().flatten() {
            if packet["type"] == "creative_action" {
                let wire = packet["wire"].as_str().ok_or("wire")?;
                let packet = decode::<SetCreativeModeSlot>(wire)?;
                real.push((packet.slot, sorted(packet.item)));
            }
        }
        if real.is_empty() {
            continue;
        }
        let ours = saved.restore(rows, &mut InventoryState::default(), &lookups);
        assert_eq!(ours.len(), real.len(), "row {rows}");
        for ((slot, ours), (real_slot, real)) in ours.into_iter().zip(real) {
            assert_eq!(slot, real_slot, "row {rows}");
            with_components += usize::from(!real.added.is_empty() || !real.removed.is_empty());
            let ours = sorted(ours);
            if ours != real {
                wrong.push(format!("row {rows} slot {slot}:\n  {ours:?}\n  {real:?}"));
            }
        }
        rows += 1;
    }
    assert!(wrong.is_empty(), "{}\n{}", wrong.len(), wrong.join("\n"));
    assert_eq!((rows, with_components), (9, 64));
    Ok(())
}
