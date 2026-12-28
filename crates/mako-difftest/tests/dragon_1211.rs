//! The ender dragon's pose against the real 1.21.11 client (`traces/1.21.11-model-pose-dragon`,
//! scenarios in `scenarios/1.21.11-shots-newmobs` and `1.21.11-shots-dragon`).
//!
//! The real client records the packets it handles and, for every frame, how it posed the dragon's
//! model. Our `EntityStore` and `Motions` take the same packets, and the part matrices we would
//! draw with must agree in every frame.

use std::collections::HashMap;
use std::error::Error;
use std::fs;
use std::path::Path;

use glam::{EulerRot, Mat4, Quat, Vec3};
use mako_client_v774::v774_mob_sounds::Growl;
use mako_protocol::Packet;
use mako_protocol::v774::entities::clientbound::{
    MoveEntityPos, MoveEntityPosRot, MoveEntityRot, RotateHead, SetEntityMotion, SpawnEntity,
    SyncEntityPosition,
};
use mako_protocol::v774::metadata::clientbound::SetEntityData;
use mako_render::v774::{DRAGON_MODEL, DragonPose, MAX_PARTS, pose_dragon};
use mako_world_v774::flight::dragon_sits;
use mako_world_v774::{EntityStore, Motions, TICK_SECONDS, motion_rules};
use serde_json::Value;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn bytes(wire: &str) -> Result<Vec<u8>> {
    Ok((0..wire.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&wire[i..i + 2], 16))
        .collect::<std::result::Result<Vec<u8>, _>>()?)
}

fn handle(store: &mut EntityStore, packet: &Value) -> Result {
    let (Some(kind), Some(wire)) = (packet["type"].as_str(), packet["wire"].as_str()) else {
        return Ok(());
    };
    let body = bytes(wire)?;
    let mut r = body.as_slice();
    match (kind, packet["class"].as_str().unwrap_or("")) {
        ("recv_add_entity", _) => {
            store.spawn(&SpawnEntity::decode_body(&mut r)?);
        }
        ("recv_set_entity_data", _) => {
            store.apply_metadata(&SetEntityData::decode_body(&mut r)?);
        }
        ("recv_set_entity_motion", _) => {
            store.set_velocity(&SetEntityMotion::decode_body(&mut r)?);
        }
        ("recv_move_entity", "Pos") => {
            store.move_rel(&MoveEntityPos::decode_body(&mut r)?);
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
        ("recv_entity_position_sync", _) => {
            store.sync_position(&SyncEntityPosition::decode_body(&mut r)?);
        }
        _ => {}
    }
    Ok(())
}

fn number(value: &Value) -> Result<f32> {
    Ok(value.as_f64().ok_or("number")? as f32)
}

/// Our name of a recorded part (`body/left_wing/left_wing_tip`).
fn part_index(path: &str) -> Option<usize> {
    let name = path.rsplit('/').next().unwrap_or(path);
    let side = usize::from(name.starts_with("left_"));
    let short = match name.strip_prefix("left_").or(name.strip_prefix("right_")) {
        Some(short) if !short.starts_with("wing") => short,
        _ => name,
    };
    DRAGON_MODEL
        .parts
        .iter()
        .enumerate()
        .filter(|(_, part)| part.name == short)
        .map(|(index, _)| index)
        .nth(if short == name { 0 } else { side })
}

struct Report {
    frames: usize,
    parts: usize,
    /// The largest difference of a matrix entry, of a rotation or in blocks, and where it was.
    worst: (f32, String),
    flap: f32,
    /// The largest difference of the whole model's turn, which leaves out the up to 0.014 it nods
    /// with its wings.
    turn: f32,
    /// The largest distance from where the real client drew it, in blocks, and when.
    place: (f64, i64),
}

fn replay(file: &str) -> Result<Report> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("traces/1.21.11-model-pose-dragon")
        .join(file);
    let trace: Value = serde_json::from_str(&fs::read_to_string(path)?)?;
    let mut store = EntityStore::new();
    let mut motions = Motions::default();
    let mut report = Report {
        frames: 0,
        parts: 0,
        worst: (0.0, String::new()),
        flap: 0.0,
        turn: 0.0,
        place: (0.0, 0),
    };
    let mut mats = [Mat4::IDENTITY; MAX_PARTS];
    for tick in trace["ticks"].as_array().ok_or("ticks")? {
        motions.advance(TICK_SECONDS as f32, &store);
        for packet in tick["packets"].as_array().into_iter().flatten() {
            handle(&mut store, packet)?;
        }
        motions.track_rules(&store, |_| motion_rules("minecraft:ender_dragon"));
        for frame in tick["models"].as_array().into_iter().flatten() {
            if frame["type"].as_str() != Some("minecraft:ender_dragon") {
                continue;
            }
            let id = frame["id"].as_i64().ok_or("id")? as i32;
            let state = &frame["state"];
            let partial = number(&frame["partial"])?;
            let entity = store.get(id).ok_or("entity")?;
            let at = motions.get(id).ok_or("motion")?.sample(partial).position;
            for (ours, key) in at.into_iter().zip(["x", "y", "z"]) {
                let off = (ours - state[key].as_f64().ok_or("position")?).abs();
                if off > report.place.0 {
                    report.place = (off, tick["tick"].as_i64().ok_or("tick")?);
                }
            }
            let flight = motions.flight(id).ok_or("flight")?.sample(partial);
            let sitting = dragon_sits(entity);
            assert_eq!(
                state["isSitting"].as_bool(),
                Some(sitting),
                "{file} tick {}",
                tick["tick"]
            );
            report.flap = report
                .flap
                .max((flight.flap - number(&state["flapTime"])?).abs());
            pose_dragon(
                &DragonPose {
                    position: Vec3::ZERO,
                    flap: flight.flap,
                    sitting,
                    trail: flight.trail,
                },
                &mut mats,
            );
            let mut joints: HashMap<&str, Mat4> = HashMap::new();
            let mut parts: Vec<_> = frame["parts"].as_object().ok_or("parts")?.iter().collect();
            parts.sort_by_key(|(path, _)| path.len());
            let mut root = None;
            for (path, joint) in parts {
                let v: Vec<f32> = joint
                    .as_array()
                    .ok_or("joint")?
                    .iter()
                    .map(number)
                    .collect::<Result<_>>()?;
                let local = Mat4::from_rotation_translation(
                    Quat::from_euler(EulerRot::ZYX, v[5], v[4], v[3]),
                    Vec3::new(v[0], v[1], v[2]) / 16.0,
                );
                let group = path
                    .rsplit_once('/')
                    .and_then(|(parent, _)| joints.get(parent))
                    .copied()
                    .unwrap_or(Mat4::IDENTITY);
                joints.insert(path, group * local);
                if path == "body" {
                    root = Some(mats[0] * local.inverse());
                }
            }
            let root = root.ok_or("body")?;
            for column in 0..3 {
                for row in 0..3 {
                    let theirs = number(&frame["matrix"][4 * column + row])?;
                    let off = (root.col(column)[row] - theirs).abs();
                    report.turn = report.turn.max(off);
                }
            }
            for (path, joint) in &joints {
                let Some(index) = part_index(path) else {
                    continue;
                };
                let wanted = root * *joint;
                let off = mats[index]
                    .to_cols_array()
                    .iter()
                    .zip(wanted.to_cols_array())
                    .map(|(a, b)| (a - b).abs())
                    .fold(0.0, f32::max);
                if off > report.worst.0 {
                    report.worst = (off, format!("{path} at tick {} + {partial}", tick["tick"]));
                }
                report.parts += 1;
            }
            report.frames += 1;
        }
    }
    Ok(report)
}

#[test]
fn a_dragon_is_posed_like_the_real_clients() -> Result {
    for file in ["dragon_fly.json", "dragon_die.json", "dragon_takeoff.json"] {
        let report = replay(file)?;
        eprintln!(
            "{file}: {} frames, {} parts, flap {}, turn {}, place {:?}, worst {:?}",
            report.frames, report.parts, report.flap, report.turn, report.place, report.worst
        );
        assert!(report.frames > 90, "{file}: {} frames", report.frames);
        assert!(report.parts >= 36 * report.frames - 1, "{file}");
        assert!(report.flap < 2e-4, "{file}: flap off by {}", report.flap);
        assert!(report.place.0 < 1e-4, "{file}: {:?}", report.place);
        assert!(report.turn < 0.02, "{file}: turned by {}", report.turn);
        assert!(report.worst.0 < 0.002, "{file}: {:?}", report.worst);
    }
    Ok(())
}

/// What a dragon was heard to do in the recording, and where.
fn heard(tick: &Value, what: &str) -> Result<Vec<Vec<f64>>> {
    let mut places = Vec::new();
    for sound in tick["heard"].as_array().into_iter().flatten() {
        let sound = sound.as_array().ok_or("sound")?;
        if sound[0] == what {
            let place = sound[1..].iter().map(|v| v.as_f64().ok_or("place"));
            places.push(place.collect::<std::result::Result<_, _>>()?);
        }
    }
    Ok(places)
}

/// `1.21.11-dragon-sounds` (Oracle run 52332745507): one flying, two hovering, one sitting that
/// rises, one dying, one going through its phases, three without AI and two silent ones. The wings
/// are heard in the same ticks and at the same places, the first growl comes after 100 ticks of
/// flight and the next ones after 200 to 399.
#[test]
fn a_dragon_is_heard_when_and_where_the_real_one_was() -> Result {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("traces/1.21.11-mob-sounds/dragon.json");
    let table: Value = serde_json::from_str(&fs::read_to_string(path)?)?;
    let (mut flaps, mut growls) = (0, 0);
    let mut farthest: f64 = 0.0;
    for scene in table["scenes"].as_array().ok_or("scenes")? {
        let name = scene["scene"].as_str().ok_or("scene")?;
        let silent = name == "ds_silent";
        let mut store = EntityStore::new();
        let mut motions = Motions::default();
        let mut strokes: HashMap<i32, u32> = HashMap::new();
        // How long each has flown since it was last heard to growl, and whether it was.
        let mut waited: HashMap<i32, (u32, bool)> = HashMap::new();
        for (number, tick) in scene["ticks"].as_array().ok_or("ticks")?.iter().enumerate() {
            motions.advance(TICK_SECONDS as f32, &store);
            let mut ours = Vec::new();
            for entity in store.iter() {
                let now = motions.flight(entity.id).ok_or("flight")?.strokes();
                if strokes.insert(entity.id, now).unwrap_or(0) != now {
                    let motion = motions.get(entity.id).ok_or("motion")?;
                    ours.push(motion.sample(1.0).position);
                }
                if !dragon_sits(entity) {
                    waited.entry(entity.id).or_default().0 += 1;
                }
            }
            if silent {
                ours.clear();
            }
            let real = heard(tick, "flap")?;
            assert_eq!(ours.len(), real.len(), "{name} tick {number}");
            flaps += real.len();
            for place in &real {
                let off = ours.iter().map(|at| {
                    let [x, y, z] = [0, 1, 2].map(|axis| at[axis] - place[axis]);
                    x.hypot(y).hypot(z)
                });
                farthest = farthest.max(off.fold(f64::MAX, f64::min));
            }
            for place in heard(tick, "growl")? {
                let growler = store.iter().min_by(|a, b| {
                    let away = |entity: &mako_world_v774::Entity| {
                        (entity.position[0] - place[0]).hypot(entity.position[2] - place[2])
                    };
                    away(a).total_cmp(&away(b))
                });
                let (ticks, before) = waited
                    .get_mut(&growler.ok_or("growler")?.id)
                    .ok_or("a dragon that growls has flown")?;
                let expected = if *before { 200..=399 } else { 100..=100 };
                assert!(expected.contains(ticks), "{name} tick {number}: {ticks}");
                (*ticks, *before) = (0, true);
                growls += 1;
            }
            if !silent {
                assert!(
                    waited
                        .values()
                        .all(|(ticks, before)| *ticks < 400 && (*before || *ticks < 101)),
                    "{name} tick {number}: {waited:?}"
                );
            }
            for packet in tick["packets"].as_array().into_iter().flatten() {
                handle(&mut store, packet)?;
            }
            motions.track_rules(&store, |_| motion_rules("minecraft:ender_dragon"));
        }
    }
    eprintln!("{flaps} flaps, {growls} growls, farthest {farthest}");
    assert_eq!((flaps, growls), (356, 12));
    assert!(farthest < 1e-3, "{farthest}");
    Ok(())
}

/// `1.21.11-dragon-growls` (Oracle run 52340511944): 50 dragons without AI, of which some sat for a
/// while and ten were dying. Given the pauses the real client drew, ours growl in the same ticks.
#[test]
fn a_dragon_growls_in_the_ticks_of_the_real_one() -> Result {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("traces/1.21.11-mob-sounds/growls.json");
    let table: Value = serde_json::from_str(&fs::read_to_string(path)?)?;
    let numbers =
        |list: &Value| -> Option<Vec<u64>> { list.as_array()?.iter().map(Value::as_u64).collect() };
    let (mut growls, mut pauses) = (0, Vec::new());
    for scene in table["scenes"].as_array().ok_or("scenes")? {
        let dragons = scene["dragons"].as_array().ok_or("dragons")?;
        let last = scene["ticks"].as_u64().ok_or("ticks")?;
        let all: Vec<Vec<u64>> = dragons
            .iter()
            .map(|dragon| numbers(&dragon["growls"]).ok_or("growls"))
            .collect::<std::result::Result<_, _>>()?;
        for (dragon, real) in dragons.iter().zip(&all) {
            let phases = dragon["phases"].as_array().ok_or("phases")?;
            let sits = |tick: u64| {
                // Packets of a tick come after it, but once a dragon growled in the very tick in
                // which its phase let it.
                let early = all.iter().any(|growls| growls.contains(&tick));
                let until = tick + u64::from(early);
                let now = phases.iter().rev().find(|p| p[0].as_u64() < Some(until));
                now.is_none_or(|p| matches!(p[1].as_u64(), Some(5..=7 | 10)))
            };
            let mut growl = Growl::default();
            let mut ours = Vec::new();
            for tick in dragon["born"].as_u64().ok_or("born")?..=last {
                let next = real.iter().find(|at| **at > tick);
                // The roll with which the pause of the real client comes out.
                let pause = next.map(|next| (tick + 1..=*next).filter(|t| !sits(*t)).count());
                let roll = pause.map_or(1e3, |pause| (pause as f32 - 199.5) / 200.0);
                if growl.tick(sits(tick), roll) {
                    ours.push(tick);
                    pauses.extend(pause);
                }
            }
            assert_eq!(&ours, real, "{} {}", scene["scene"], dragon["born"]);
            growls += ours.len();
        }
    }
    assert_eq!((growls, pauses.len()), (405, 355));
    assert!(pauses.iter().all(|pause| (200..400).contains(pause)));
    Ok(())
}
