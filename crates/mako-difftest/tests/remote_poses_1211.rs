//! Remote players' pose sizes and swim lean against the real 1.21.11 client
//! (`traces/1.21.11-shots-poses`, scenarios in `scenarios/1.21.11-shots-poses`): the box and eye
//! height of mannequins in each pose (and with a scale attribute), and the swim amount tick by tick.
//! The camera's eye height easing is `movement_1211.rs` (set `1.21.11-eye`).

use std::error::Error;
use std::fs;
use std::path::Path;

use mako_physics_v774::Pose;
use mako_protocol::v774::entities::LpVec3;
use mako_protocol::v774::entities::clientbound::SpawnEntity;
use mako_protocol::v774::metadata::clientbound::SetEntityData;
use mako_protocol::v774::metadata::{EntityDataEntry, EntityDataValue};
use mako_world_v774::{EntityStore, Motions};
use serde_json::Value;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const SET: &str = "1.21.11-shots-poses";

fn read(kind: &str, file: &str) -> Result<Value> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(kind)
        .join(SET)
        .join(file);
    Ok(serde_json::from_str(&fs::read_to_string(path)?)?)
}

fn hex32(v: &Value) -> Result<f32> {
    Ok(f32::from_bits(u32::from_str_radix(
        v.as_str().ok_or("expected hex")?,
        16,
    )?))
}

/// The pose id of the recorded pose name (entity data index 6).
fn pose_id(name: &str) -> Result<i32> {
    Ok(match name {
        "STANDING" => 0,
        "FALL_FLYING" => 1,
        "SLEEPING" => 2,
        "SWIMMING" => 3,
        "SPIN_ATTACK" => 4,
        "CROUCHING" => 5,
        other => return Err(format!("no pose id for {other}").into()),
    })
}

/// The scale attribute of each mannequin the scenario summons, in order (1 when it has none).
fn scales(scenario: &Value) -> Result<Vec<f32>> {
    let commands = scenario["events"][0]["commands"]
        .as_array()
        .ok_or("commands")?;
    let mut out = Vec::new();
    for command in commands {
        let command = command.as_str().ok_or("command")?;
        if !command.starts_with("summon ") {
            continue;
        }
        out.push(match command.find("base:") {
            Some(at) => command[at + 5..]
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == '.')
                .collect::<String>()
                .parse()?,
            None => 1.0,
        });
    }
    Ok(out)
}

#[test]
fn pose_sizes_and_eye_heights_match_the_real_client() -> Result {
    let scenario = read("scenarios", "02_pose_sizes.json")?;
    let trace = read("traces", "pose_sizes.json")?;
    let scales = scales(&scenario)?;
    let last = trace["ticks"]
        .as_array()
        .ok_or("ticks")?
        .last()
        .ok_or("empty")?;
    let mut others: Vec<&Value> = last["others"].as_array().ok_or("others")?.iter().collect();
    others.sort_by_key(|o| o["id"].as_i64());
    assert_eq!(others.len(), scales.len(), "one recorded entity per summon");
    let mut seen = Vec::new();
    for (other, scale) in others.iter().zip(&scales) {
        let name = other["pose"].as_str().ok_or("pose")?;
        let dims = Pose::from_id(pose_id(name)?).scaled_dimensions(*scale);
        let theirs = (hex32(&other["bb_height"])?, hex32(&other["eye_height"])?);
        assert_eq!(
            (dims.height.to_bits(), dims.eye_height.to_bits()),
            (theirs.0.to_bits(), theirs.1.to_bits()),
            "{name} at scale {scale}: ours {} / {} vs vanilla {} / {}",
            dims.height,
            dims.eye_height,
            theirs.0,
            theirs.1
        );
        seen.push((name.to_string(), *scale));
    }
    // Every pose a mannequin can take, and a scale above and below 1, were measured.
    for pose in ["STANDING", "CROUCHING", "SWIMMING", "FALL_FLYING"] {
        assert!(seen.iter().any(|(name, _)| name == pose), "{pose} measured");
    }
    assert!(seen.iter().any(|(_, scale)| *scale > 1.0));
    assert!(seen.iter().any(|(_, scale)| *scale < 1.0));
    Ok(())
}

#[test]
fn swim_lean_follows_the_pose_by_nine_hundredths_a_tick_like_the_real_client() -> Result {
    let trace = read("traces", "players_swim.json")?;
    let mut store = EntityStore::new();
    let mut motions = Motions::default();
    let mut spawned = false;
    let mut compared = 0;
    for tick in trace["ticks"].as_array().ok_or("ticks")? {
        let others = tick["others"].as_array().ok_or("others")?;
        let Some(other) = others.iter().find(|o| o["id"].as_i64() == Some(5)) else {
            continue;
        };
        if !spawned {
            // The entity arrives with its pose already set and takes its first tick at once.
            store.spawn(&SpawnEntity {
                entity_id: 5,
                uuid: 5,
                kind: 1,
                position: [0.0, 64.0, 0.0],
                velocity: LpVec3([0.0; 3]),
                pitch: 0,
                yaw: 0,
                head_yaw: 0,
                data: 0,
            });
            store.apply_metadata(&SetEntityData {
                entity_id: 5,
                entries: vec![EntityDataEntry {
                    index: 6,
                    value: EntityDataValue::Pose(pose_id(other["pose"].as_str().ok_or("pose")?)?),
                }],
            });
            motions.track(&store);
            spawned = true;
        }
        motions.advance(mako_world_v774::TICK_SECONDS as f32, &store);
        let motion = motions.get(5).ok_or("tracked")?;
        let now = motion.sample(1.0).swim;
        let before = motion.sample(0.0).swim;
        assert_eq!(
            (now.to_bits(), before.to_bits()),
            (
                hex32(&other["swim_amount"])?.to_bits(),
                hex32(&other["swim_amount_old"])?.to_bits()
            ),
            "tick {}: ours {now} / {before} vs vanilla {} / {}",
            tick["tick"],
            hex32(&other["swim_amount"])?,
            hex32(&other["swim_amount_old"])?
        );
        compared += 1;
    }
    assert!(compared >= 20, "{compared} ticks compared");
    Ok(())
}
