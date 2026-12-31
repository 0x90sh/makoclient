//! How dead mobs and players fall onto their side, against the matrices the real 1.21.11 client drew them
//! with (`traces/1.21.11-shots-dying`, scenarios of the same name, oracle run 52849102119), and which way they
//! face while they do.

use std::collections::HashMap;
use std::error::Error;
use std::fs;
use std::path::Path;

use glam::{Mat4, Vec3};
use mako_protocol::Packet;
use mako_protocol::v774::entities::clientbound::{
    MoveEntityPos, MoveEntityPosRot, MoveEntityRot, RotateHead, SpawnEntity, SyncEntityPosition,
    TeleportEntity,
};
use mako_protocol::v774::metadata::clientbound::SetEntityData;
use mako_render::v774::{Look, MAX_PARTS, MobPose, death_fall, mob_model, passive_model};
use mako_world_v774::{EntityStore, Motions, TICK_SECONDS, motion_rules_for};
use serde_json::Value;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

/// Blocks, and a cosine: the trace is rounded to 0.00001.
const TOLERANCE: f32 = 0.002;
/// Degrees: the trace is rounded to 0.0001, its part of a tick too, and a body turns by up to 50 a tick.
const YAW_TOLERANCE: f32 = 0.02;
/// A player that sneaks is drawn this far below its feet.
const SNEAK_DROP: f32 = 0.125;
/// They sway and bob as a whole, so their age counts.
const SWAYING: [&str; 4] = [
    "minecraft:cod",
    "minecraft:salmon",
    "minecraft:tropical_fish",
    "minecraft:pufferfish",
];

fn read(file: &str) -> Result<Value> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("traces/1.21.11-shots-dying");
    Ok(serde_json::from_str(&fs::read_to_string(
        folder.join(file),
    )?)?)
}

fn number(value: &Value) -> Result<f32> {
    Ok(value.as_f64().ok_or("number")? as f32)
}

fn matrix(frame: &Value) -> Result<Mat4> {
    let list = frame["matrix"].as_array().ok_or("matrix")?;
    let mut columns = [0.0; 16];
    for (column, value) in columns.iter_mut().zip(list) {
        *column = number(value)?;
    }
    Ok(Mat4::from_cols_array(&columns))
}

/// Our place for a part of the body that does not move by itself.
fn ours(kind: &str, state: &Value, frame: &Value, age: f32, fall: Option<f32>) -> Result<Mat4> {
    let pose_is = |name: &str| state["pose"].as_str() == Some(name);
    let flag = |name: &str| state[name].as_bool() == Some(true);
    let pose = MobPose {
        body_yaw: number(&frame["yaw"])?,
        head_pitch: state["xRot"].as_f64().unwrap_or(0.0) as f32,
        age,
        position: if flag("isCrouching") {
            Vec3::NEG_Y * SNEAK_DROP
        } else {
            Vec3::ZERO
        },
        sneaking: flag("isCrouching"),
        lying: pose_is("SLEEPING").then_some(0.0),
        spinning: flag("isAutoSpinAttack"),
        gliding: flag("isFallFlying"),
        glide_lean: 1.0,
        swim: if pose_is("SWIMMING") { 1.0 } else { 0.0 },
        swimming: pose_is("SWIMMING"),
        swim_in_water: flag("isInWater"),
        upside_down: if flag("isUpsideDown") {
            number(&state["boundingBoxHeight"])? + 0.1
        } else {
            0.0
        },
        fall,
        ..MobPose::default()
    };
    let look = Look {
        side: match state["attachFace"].as_str() {
            Some("UP") => 1,
            Some("NORTH") => 2,
            Some("WEST") => 4,
            _ => 0,
        },
        ..Look::default()
    };
    let mut mats = [Mat4::IDENTITY; MAX_PARTS];
    if let Some(model) = passive_model(kind) {
        model.pose_parts(&pose, &look, &mut mats);
        let body = model.parts.iter().position(|p| p.name.contains("body"));
        return Ok(mats[body.unwrap_or(0)]);
    }
    let model = mob_model(kind).ok_or("a model")?;
    model.quads_and_parts(&pose, &mut Vec::new(), &mut mats);
    Ok(mats[0])
}

#[test]
fn the_dead_fall_like_the_real_ones() -> Result {
    let trace = read("bodies.json")?;
    let mut upright = Vec::new();
    let mut wrong = Vec::new();
    let mut frames = 0;
    for body in trace["bodies"].as_array().ok_or("bodies")? {
        let kind = body["type"].as_str().ok_or("type")?;
        let (state, alive) = (&body["state"], &body["alive"]);
        let real_alive = matrix(alive)?;
        let age = number(&alive["age"])?;
        let our_alive = ours(kind, state, alive, age, None)?;
        for frame in body["dying"].as_array().ok_or("dying")? {
            frames += 1;
            let ticks = number(&frame["ticks"])?;
            let real = matrix(frame)?;
            let Some(fall) = death_fall(kind, ticks) else {
                upright.push(kind);
                let side = real.x_axis.distance(real_alive.x_axis);
                assert!(side < TOLERANCE, "{kind} stays upright: {side}");
                continue;
            };
            let sways = SWAYING.contains(&kind);
            let age = if sways { number(&frame["age"])? } else { age };
            let ours = ours(kind, state, frame, age, Some(fall))? * our_alive.inverse();
            let real = real * real_alive.inverse();
            let off = (ours - real)
                .to_cols_array()
                .into_iter()
                .fold(0.0, |most: f32, v| most.max(v.abs()));
            if off > TOLERANCE {
                wrong.push(format!("{} {kind} {ticks}: {off}", body["scene"]));
            }
        }
    }
    upright.dedup();
    upright.sort_unstable();
    upright.dedup();
    assert_eq!(
        upright,
        [
            "minecraft:armor_stand",
            "minecraft:glow_squid",
            "minecraft:squid"
        ]
    );
    assert!(frames > 400, "{frames} frames");
    assert!(
        wrong.is_empty(),
        "{} frames:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
    Ok(())
}

fn receive(store: &mut EntityStore, packet: &Value) -> Result {
    let text = |i: usize| packet[i].as_str().ok_or("packet");
    let wire = text(3)?;
    let wire = (0..wire.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&wire[i..i + 2], 16))
        .collect::<std::result::Result<Vec<u8>, _>>()?;
    let mut wire = wire.as_slice();
    match (text(1)?, text(2)?) {
        ("add_entity", _) => store.spawn(&SpawnEntity::decode_body(&mut wire)?),
        ("move_entity", "Pos") => {
            store.move_rel(&MoveEntityPos::decode_body(&mut wire)?);
        }
        ("move_entity", "PosRot") => {
            store.move_rel_rot(&MoveEntityPosRot::decode_body(&mut wire)?);
        }
        ("move_entity", "Rot") => {
            store.rotate(&MoveEntityRot::decode_body(&mut wire)?);
        }
        ("rotate_head", _) => {
            store.rotate_head(&RotateHead::decode_body(&mut wire)?);
        }
        ("teleport_entity", _) => {
            store.teleport(&TeleportEntity::decode_body(&mut wire)?);
        }
        ("entity_position_sync", _) => {
            store.sync_position(&SyncEntityPosition::decode_body(&mut wire)?);
        }
        ("set_entity_data", _) => {
            store.apply_metadata(&SetEntityData::decode_body(&mut wire)?);
        }
        other => return Err(format!("{other:?}").into()),
    }
    Ok(())
}

/// Our bodies get the packets the real client got, and turn by themselves: other players, bodies that are turned
/// just before, while and after they die (`14_turning`), and mobs that walk about (`15_awake`, both oracle run
/// 52865168097).
#[test]
fn the_dead_face_the_way_the_real_ones_do() -> Result {
    let mut wrong = Vec::new();
    let (mut living, mut dead) = (0, 0);
    for scene in read("turns.json")?.as_array().ok_or("scenes")? {
        let name = scene["scene"].as_str().ok_or("scene")?;
        let kinds: HashMap<i32, &str> = scene["kinds"]
            .as_object()
            .ok_or("kinds")?
            .iter()
            .filter_map(|(id, kind)| Some((id.parse().ok()?, kind.as_str()?)))
            .collect();
        let packets = scene["packets"].as_array().ok_or("packets")?;
        let mut store = EntityStore::new();
        let mut motions = Motions::default();
        for tick in 0..100 {
            for packet in packets.iter().filter(|p| p[0].as_i64() == Some(tick)) {
                receive(&mut store, packet)?;
            }
            motions.track_rules(&store, |entity| {
                motion_rules_for(kinds.get(&entity.id).copied().unwrap_or(""), entity)
            });
            motions.advance(TICK_SECONDS as f32, &store);
            for (id, kind) in &kinds {
                let Some(motion) = motions.get(*id) else {
                    continue;
                };
                // The real client mirrors the head of an upside-down body, we do that when we draw it.
                let flipped = scene["upside_down"].as_array().ok_or("upside_down")?;
                let mirror = if flipped.contains(&Value::from(*id)) {
                    -1.0
                } else {
                    1.0
                };
                let frames = scene["frames"][id.to_string()].as_array();
                for frame in frames.ok_or("frames")? {
                    // What arrives in one tick is drawn in the next.
                    if frame[0].as_i64() != Some(tick + 1) {
                        continue;
                    }
                    let ours = motion.sample(number(&frame[1])?);
                    let off = [
                        (ours.body_yaw, &frame[2]),
                        (ours.head_yaw * mirror, &frame[3]),
                    ]
                    .map(|(ours, real)| -> Result<f32> {
                        Ok(((ours - number(real)? + 180.0).rem_euclid(360.0) - 180.0).abs())
                    });
                    let [body, head] = off;
                    let (body, head) = (body?, head?);
                    let died = number(&frame[4])?;
                    if died > 0.0 {
                        dead += 1;
                    } else {
                        living += 1;
                    }
                    if body.max(head) > YAW_TOLERANCE {
                        wrong.push(format!(
                            "{name} {kind} {id} {frame}: body {body} head {head}, ours {} {}",
                            ours.body_yaw, ours.head_yaw
                        ));
                    }
                }
            }
        }
    }
    assert!(living > 200 && dead > 200, "{living} and {dead} frames");
    assert!(
        wrong.is_empty(),
        "{} of {} frames:\n{}",
        wrong.len(),
        living + dead,
        wrong[..wrong.len().min(40)].join("\n")
    );
    Ok(())
}
