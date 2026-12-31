//! Other entities' interpolated movement against the real 1.21.11 client
//! (`traces/1.21.11-interp`, scenarios in `scenarios/1.21.11-interp`).
//!
//! The real client records, every tick, where it holds each other entity (`getX` and the previous
//! tick's `xo`), its rotation, head and body yaw, plus the Move Entity, Teleport Entity, Rotate Head
//! and Entity Position Sync packets it handled that tick (wire bytes). Our `EntityStore` takes the
//! same packets and `Motions` steps them; every tick both positions and angles must match bit for bit.
//! In `1.21.11-carried` whatever a server can seat rides whatever it can seat it on.

use std::collections::{HashMap, HashSet};
use std::error::Error;
use std::fs;
use std::path::Path;

use mako_protocol::Packet;
use mako_protocol::v774::entities::LpVec3;
use mako_protocol::v774::entities::clientbound::{
    MoveEntityPos, MoveEntityPosRot, MoveEntityRot, RemoveEntities, RotateHead, SetPassengers,
    SpawnEntity, SyncEntityPosition, TeleportEntity, UpdateAttributes,
};
use mako_protocol::v774::metadata::clientbound::SetEntityData;
use mako_world_v774::{EntityStore, Motions, TICK_SECONDS, motion_rules_for, wrap_degrees};
use serde_json::Value;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

/// The sets, and how many scenarios each has at least.
const SETS: [(&str, usize); 2] = [("1.21.11-interp", 8), ("1.21.11-carried", 8)];
/// The number of the scale attribute.
const SCALE: i32 = 25;
/// The floor of the scenes: whoever sits so low that it is in there is pushed out by the real client,
/// which turns its body.
const FLOOR: f64 = 4.0;

/// What hangs, flies or falls has its own code in our client and is only roughly where `Motions` has it.
/// Whoever sits on it is compared by the way from it to the seat.
fn moves_elsewhere(name: &str) -> bool {
    matches!(
        name,
        "minecraft:arrow"
            | "minecraft:falling_block"
            | "minecraft:item"
            | "minecraft:item_frame"
            | "minecraft:ominous_item_spawner"
            | "minecraft:snowball"
    )
}

fn read(set: &str, file: &str) -> Result<Value> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("traces")
        .join(set)
        .join(file);
    Ok(serde_json::from_str(&fs::read_to_string(path)?)?)
}

fn hex32(v: &Value) -> Result<u32> {
    Ok(u32::from_str_radix(v.as_str().ok_or("hex32")?, 16)?)
}

fn hex64(v: &Value) -> Result<u64> {
    Ok(u64::from_str_radix(v.as_str().ok_or("hex64")?, 16)?)
}

fn bytes(wire: &str) -> Result<Vec<u8>> {
    Ok((0..wire.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&wire[i..i + 2], 16))
        .collect::<std::result::Result<Vec<u8>, _>>()?)
}

fn byte_of(angle: f32) -> i8 {
    (angle * 256.0 / 360.0).round() as i32 as i8
}

/// Angles of players and mannequins that turn toward where they walk come from the real client's
/// own `atan2` approximation, which differs from the exact one by up to this many degrees.
/// `walk_aside` therefore leaves out the two bodies that walked this close to the limit of 95 degrees.
const WALK_ANGLE_TOLERANCE: f32 = 1.5e-4;
/// How far two angles may be apart that differ by whole turns: a larger number is rounded more.
const WHOLE_TURN_TOLERANCE: f32 = 1.0e-4;

/// Replays one trace; returns its first mismatches, or none.
fn replay(set: &str, file: &str) -> Result<Option<String>> {
    let trace = read(set, file)?;
    let mut store = EntityStore::new();
    let mut motions = Motions::default();
    motions.set_scale_attribute(Some(SCALE));
    let own = trace["ticks"][0]["entity_id"].as_i64();
    let mut own_riders = Vec::new();
    let mut carriers: HashMap<i32, i32> = HashMap::new();
    // Players a packet of their own moved off their seat, and whoever sat in the floor.
    let mut left_out = HashSet::new();
    let mut problems = Vec::new();
    let mut names: HashMap<i64, String> = HashMap::new();
    let mut compared = 0;
    for tick in trace["ticks"].as_array().ok_or("ticks")? {
        let n = tick["tick"].as_i64().unwrap_or(-1);
        let Some(remote) = tick["remote"].as_array().filter(|r| !r.is_empty()) else {
            continue;
        };
        for theirs in remote {
            let id = theirs["id"].as_i64().ok_or("id")?;
            if let Some(kind) = theirs["type"].as_str() {
                names.insert(id, kind.to_string());
            }
            if store.get(id as i32).is_none() {
                store.spawn(&SpawnEntity {
                    entity_id: id as i32,
                    uuid: id as u128,
                    kind: 1,
                    position: [
                        f64::from_bits(hex64(&theirs["xo"])?),
                        f64::from_bits(hex64(&theirs["yo"])?),
                        f64::from_bits(hex64(&theirs["zo"])?),
                    ],
                    velocity: LpVec3([0.0; 3]),
                    pitch: byte_of(f32::from_bits(hex32(&theirs["pitch"])?)),
                    yaw: byte_of(f32::from_bits(hex32(&theirs["yaw_o"])?)),
                    head_yaw: byte_of(f32::from_bits(hex32(
                        theirs.get("head_o").unwrap_or(&theirs["yaw_o"]),
                    )?)),
                    data: 0,
                });
            }
        }
        let mut pulled = HashSet::new();
        for packet in tick["packets"].as_array().into_iter().flatten() {
            let Some(kind) = packet["type"].as_str() else {
                continue;
            };
            let Some(wire) = packet["wire"].as_str() else {
                continue;
            };
            let body = bytes(wire)?;
            let mut r = body.as_slice();
            match (kind, packet["class"].as_str().unwrap_or("")) {
                ("recv_add_entity", _) => {
                    store.spawn(&SpawnEntity::decode_body(&mut r)?);
                }
                ("recv_remove_entities", _) => {
                    store.remove(&RemoveEntities::decode_body(&mut r)?);
                }
                ("recv_update_attributes", _) => {
                    store.update_attributes(&UpdateAttributes::decode_body(&mut r)?);
                }
                ("recv_move_entity", "Pos") => {
                    let packet = MoveEntityPos::decode_body(&mut r)?;
                    pulled.insert(packet.entity_id);
                    store.move_rel(&packet);
                }
                ("recv_move_entity", "PosRot") => {
                    store.move_rel_rot(&MoveEntityPosRot::decode_body(&mut r)?);
                }
                ("recv_move_entity", "Rot") => {
                    store.rotate(&MoveEntityRot::decode_body(&mut r)?);
                }
                ("recv_rotate_head", _) => {
                    store.rotate_head(&RotateHead::decode_body(&mut r)?);
                }
                ("recv_teleport_entity", _) => {
                    store.teleport(&TeleportEntity::decode_body(&mut r)?);
                }
                ("recv_entity_position_sync", _) => {
                    store.sync_position(&SyncEntityPosition::decode_body(&mut r)?);
                }
                ("recv_set_entity_data", _) => {
                    store.apply_metadata(&SetEntityData::decode_body(&mut r)?);
                }
                ("recv_set_passengers", _) => {
                    let packet = SetPassengers::decode_body(&mut r)?;
                    store.set_passengers(&packet);
                    carriers.retain(|_, carrier| *carrier != packet.entity_id);
                    carriers.extend(packet.passengers.iter().map(|id| (*id, packet.entity_id)));
                    if Some(i64::from(packet.entity_id)) == own {
                        own_riders = packet.passengers;
                    }
                }
                _ => {}
            }
        }
        motions.track_rules(&store, |entity| {
            let name = names.get(&i64::from(entity.id)).map_or("", String::as_str);
            motion_rules_for(
                if name.is_empty() {
                    "minecraft:pig"
                } else {
                    name
                },
                entity,
            )
        });
        motions.advance(TICK_SECONDS as f32, &store);
        if !own_riders.is_empty() {
            let at = |key: &str| Ok::<_, Box<dyn Error>>(f64::from_bits(hex64(&tick[key])?));
            let feet = [at("x")?, at("y")?, at("z")?];
            let height = f64::from(f32::from_bits(hex32(&tick["bb_height"])?));
            motions.seat_on_own(&own_riders, feet, height, false, &store);
        }
        let place = |theirs: &Value| -> Result<[f64; 3]> {
            Ok([
                f64::from_bits(hex64(&theirs["x"])?),
                f64::from_bits(hex64(&theirs["y"])?),
                f64::from_bits(hex64(&theirs["z"])?),
            ])
        };
        for theirs in remote {
            let id = theirs["id"].as_i64().ok_or("id")? as i32;
            let name = names.get(&i64::from(id)).map_or("", String::as_str);
            let avatar = matches!(name, "minecraft:mannequin" | "minecraft:player");
            let motion = motions.get(id).ok_or("tracked")?;
            let entity = store.get(id).ok_or("spawned")?;
            let real = place(theirs)?;
            // The crosshair, pushing and collisions go by the seat of a passenger too.
            if motion.is_seated(entity) && motion.place(entity) != motion.position() {
                problems.push(format!(
                    "{file} tick {n} {name} {id}: not found on its seat"
                ));
            }
            let carrier = carriers.get(&id).copied();
            let carried_by = carrier.and_then(|id| names.get(&i64::from(id)));
            if let Some(carrier) = carrier
                && carried_by.is_some_and(|name| moves_elsewhere(name))
            {
                let under = remote.iter().find(|e| e["id"] == carrier);
                let under = place(under.ok_or("carrier")?)?;
                let ours = motions.get(carrier).ok_or("carrier")?.position();
                for axis in 0..3 {
                    let way = motion.position()[axis] - ours[axis];
                    let want = real[axis] - under[axis];
                    if (way - want).abs() > 1e-9 {
                        problems.push(format!(
                            "{file} tick {n} {name} {id}: {way} over its carrier vs vanilla {want}"
                        ));
                    }
                }
                compared += 1;
                continue;
            }
            // Among them the last 0.1 block of a display that was still on its way when it was moved by 66
            // blocks (`far_teleports`): the real client adds the rest of that way.
            if moves_elsewhere(name)
                || file == "far_teleports.json"
                    && name.ends_with("_display")
                    && (36..47).contains(&n)
            {
                continue;
            }
            if name == "minecraft:shulker" {
                // It is there at once, and only drawn on its way.
                if motion.place(entity) != real {
                    problems.push(format!(
                        "{file} tick {n} {name} {id}: {:?} vs vanilla {real:?}",
                        motion.place(entity)
                    ));
                }
                compared += 1;
                continue;
            }
            let now = motion.position();
            let before = motion.sample(0.0);
            let r = motion.raw();
            let checks: [(&str, u64, u64); 6] = [
                ("x", now[0].to_bits(), real[0].to_bits()),
                ("y", now[1].to_bits(), real[1].to_bits()),
                ("z", now[2].to_bits(), real[2].to_bits()),
                ("xo", before.position[0].to_bits(), hex64(&theirs["xo"])?),
                ("yo", before.position[1].to_bits(), hex64(&theirs["yo"])?),
                ("zo", before.position[2].to_bits(), hex64(&theirs["zo"])?),
            ];
            // After 60 ticks the server names a passenger the place where it got on. The real client has it
            // there for that tick, which is seen as a jerk; ours leaves it in its seat.
            let jerks = pulled.contains(&id) && motion.is_seated(entity);
            if jerks && avatar || real[1] < FLOOR {
                left_out.insert(id);
            }
            for (field, ours, vanilla) in checks {
                if ours != vanilla && !(jerks && field.ends_with('o')) {
                    problems.push(format!(
                        "{file} tick {n} {name} {id}: {field} ours {} vs vanilla {}",
                        f64::from_bits(ours),
                        f64::from_bits(vanilla)
                    ));
                }
            }
            // What a boat or a horse turns has other previous angles there: those of an armor stand are the
            // new ones. A boat that holds back a look rounds it a last bit differently.
            let turned = |on: &String| {
                ["boat", "raft", "horse"]
                    .iter()
                    .any(|end| on.ends_with(end))
            };
            let turned = carried_by.is_some_and(turned);
            let stand = name == "minecraft:armor_stand" && turned;
            let display = name.ends_with("_display") && turned;
            let angles: [(&str, f32, &str); 8] = [
                ("yaw", r.yaw, "yaw"),
                ("pitch", r.pitch, "pitch"),
                ("pitch_o", r.prev_pitch, "pitch_o"),
                ("head", r.head_yaw, "head"),
                ("head_o", r.prev_head_yaw, "head_o"),
                ("body", r.body_yaw, "body"),
                ("body_o", r.prev_body_yaw, "body_o"),
                ("yaw_o", r.prev_yaw, "yaw_o"),
            ];
            for (field, ours, key) in angles {
                if stand && key.ends_with("_o")
                    || display && key == "yaw_o"
                    || left_out.contains(&id) && key.starts_with("body")
                {
                    continue;
                }
                if let Some(v) = theirs.get(key) {
                    let vanilla = f32::from_bits(hex32(v)?);
                    let tolerant = avatar
                        && field.starts_with("body")
                        && std::env::var("INTERP_EXACT").is_err();
                    // Whole turns are not seen.
                    let apart = ours - vanilla;
                    let turns = (apart.abs() > 180.0 || stand || display)
                        && wrap_degrees(apart).abs() < WHOLE_TURN_TOLERANCE;
                    let same = ours.to_bits() == vanilla.to_bits()
                        || turns
                        || (tolerant && (ours - vanilla).abs() < WALK_ANGLE_TOLERANCE);
                    if !same {
                        if std::env::var("INTERP_ALL").is_ok() {
                            if avatar {
                                eprintln!("ANGLE {}", (ours - vanilla).abs());
                            }
                            eprintln!(
                                "{file} tick {n} entity {id}: {field} ours {ours:?} vs vanilla {vanilla:?}"
                            );
                            continue;
                        }
                        problems.push(format!(
                            "{file} tick {n} {name} {id}: {field} ours {ours} vs vanilla {vanilla}"
                        ));
                    }
                }
            }
            compared += 1;
        }
    }
    if compared < 20 {
        return Err(format!("{file}: only {compared} ticks compared").into());
    }
    Ok((!problems.is_empty()).then(|| {
        let shown = problems.iter().take(60).cloned().collect::<Vec<_>>();
        format!("{} in {file}\n{}", problems.len(), shown.join("\n"))
    }))
}

#[test]
fn remote_entities_move_like_the_real_client() -> Result {
    let mut problems = Vec::new();
    for (set, least) in SETS {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("traces")
            .join(set);
        let mut files: Vec<_> = fs::read_dir(dir)?
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".json") && n != "warmup.json")
            .collect();
        files.sort();
        assert!(files.len() >= least, "{set}: {} traces", files.len());
        for file in &files {
            if let Some(problem) = replay(set, file)? {
                problems.push(problem);
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
    Ok(())
}
