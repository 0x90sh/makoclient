//! Where our client has item frames, paintings and leash knots, against the real 1.21.11 client
//! (`traces/1.21.11-hanging`, scenarios `1.21.11-shots-hanging` and `1.21.11-shots-hanging-pack`).
//!
//! The server sends the block they hang in, and later sometimes a place between the blocks. The
//! real client recorded where it has each of them after every tick; ours gets the same packets.

use std::collections::HashMap;
use std::error::Error;
use std::fs;
use std::path::Path;

use mako_protocol::Packet;
use mako_protocol::v774::configuration::RegistryEntry;
use mako_protocol::v774::entities::clientbound::{
    MoveEntityPos, RemoveEntities, SpawnEntity, SyncEntityPosition,
};
use mako_protocol::v774::metadata::clientbound::SetEntityData;
use mako_protocol::v774::nbt::Nbt;
use mako_world_v774::hanging::{Hanging, PAINTINGS};
use mako_world_v774::{EntityStore, RegistryLookups};
use serde_json::Value;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn bytes(wire: &str) -> Result<Vec<u8>> {
    Ok((0..wire.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&wire[i..i + 2], 16))
        .collect::<std::result::Result<Vec<u8>, _>>()?)
}

fn hex64(value: &Value) -> Result<f64> {
    let hex = value.as_str().ok_or("expected hex")?;
    Ok(f64::from_bits(u64::from_str_radix(hex, 16)?))
}

/// The game's own paintings and, with `packs`, those of the scenario's data pack, sorted by name as
/// the real server numbers them.
fn registries(packs: bool) -> Result<RegistryLookups> {
    let mut entries: Vec<RegistryEntry> = PAINTINGS
        .iter()
        .map(|(name, _)| RegistryEntry {
            id: format!("minecraft:{name}"),
            data: None,
        })
        .collect();
    let pack = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("scenarios/1.21.11-shots-hanging-pack/worldpack/shop/data/shop/painting_variant");
    for file in fs::read_dir(pack)?.filter(|_| packs) {
        let path = file?.path();
        let json: Value = serde_json::from_slice(&fs::read(&path)?)?;
        let side = |key: &str| Nbt::Int(json[key].as_i64().unwrap_or(0) as i32);
        let name = path.file_stem().ok_or("no name")?.to_string_lossy();
        entries.push(RegistryEntry {
            id: format!("shop:{name}"),
            data: Some(Nbt::Compound(vec![
                ("width".into(), side("width")),
                ("height".into(), side("height")),
                (
                    "asset_id".into(),
                    Nbt::String(json["asset_id"].as_str().ok_or("no asset")?.into()),
                ),
            ])),
        });
    }
    entries.sort_by(|a, b| a.id.split(':').nth(1).cmp(&b.id.split(':').nth(1)));
    let mut lookups = RegistryLookups::default();
    lookups.set_paintings(&entries);
    Ok(lookups)
}

/// How many places of each kind were compared.
fn replay(file: &str, packs: bool) -> Result<HashMap<String, usize>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("traces/1.21.11-hanging")
        .join(file);
    let trace: Value = serde_json::from_str(&fs::read_to_string(path)?)?;
    let registries = registries(packs)?;
    let mut store = EntityStore::new();
    let mut compared = HashMap::new();
    for tick in trace["ticks"].as_array().ok_or("ticks")? {
        for packet in tick["packets"].as_array().into_iter().flatten() {
            let (Some(kind), Some(wire)) = (packet["type"].as_str(), packet["wire"].as_str())
            else {
                continue;
            };
            let body = bytes(wire)?;
            let mut r = body.as_slice();
            match kind {
                "recv_add_entity" => store.spawn(&SpawnEntity::decode_body(&mut r)?),
                "recv_set_entity_data" => {
                    store.apply_metadata(&SetEntityData::decode_body(&mut r)?);
                }
                "recv_entity_position_sync" => {
                    store.sync_position(&SyncEntityPosition::decode_body(&mut r)?);
                }
                "recv_move_entity" if packet["class"] == "Pos" => {
                    store.move_rel(&MoveEntityPos::decode_body(&mut r)?);
                }
                "recv_remove_entities" => {
                    store.remove(&RemoveEntities::decode_body(&mut r)?);
                }
                _ => {}
            }
        }
        for theirs in tick["remote"].as_array().into_iter().flatten() {
            let kind = theirs["type"].as_str().ok_or("type")?;
            let id = theirs["id"].as_i64().ok_or("id")? as i32;
            let Some(ours) = store
                .get(id)
                .and_then(|entity| Hanging::of(kind, &registries, entity))
            else {
                continue;
            };
            let place = [
                hex64(&theirs["x"])?,
                hex64(&theirs["y"])?,
                hex64(&theirs["z"])?,
            ];
            assert_eq!(
                ours.place, place,
                "{file}, tick {}: {kind} {id}",
                tick["tick"]
            );
            *compared.entry(kind.to_string()).or_default() += 1;
        }
    }
    Ok(compared)
}

#[test]
fn frames_and_paintings_hang_where_the_real_client_has_them() -> Result {
    let compared = replay("00_walls.json", false)?;
    assert!(compared["minecraft:item_frame"] > 100, "{compared:?}");
    assert!(compared["minecraft:glow_item_frame"] > 100, "{compared:?}");
    assert!(compared["minecraft:painting"] > 500, "{compared:?}");
    Ok(())
}

#[test]
fn frames_on_floors_and_ceilings_and_knots_too() -> Result {
    let compared = replay("01_floor_knot_name.json", false)?;
    assert!(compared["minecraft:item_frame"] > 100, "{compared:?}");
    assert!(compared["minecraft:leash_knot"] > 50, "{compared:?}");
    Ok(())
}

#[test]
fn what_the_server_moves_between_the_blocks_hangs_in_the_block_it_is_in() -> Result {
    let compared = replay("02_moved.json", false)?;
    assert!(compared["minecraft:item_frame"] > 40, "{compared:?}");
    assert!(compared["minecraft:painting"] > 40, "{compared:?}");
    Ok(())
}

#[test]
fn paintings_of_a_servers_data_pack_have_their_own_sizes() -> Result {
    let compared = replay("00_own.json", true)?;
    assert!(compared["minecraft:painting"] > 50, "{compared:?}");
    Ok(())
}
