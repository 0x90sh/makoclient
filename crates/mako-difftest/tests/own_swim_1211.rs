//! The local player's own model in third person from the start of swimming to its end, against the
//! real 1.21.11 client (`traces/1.21.11-model-own/own_swim.json`): level, up, down and upright
//! again. Our motion gets the recorded position and pose of every tick, our model the result.

use std::error::Error;
use std::fs;
use std::path::Path;

use glam::{EulerRot, Mat4, Quat, Vec3};
use mako_physics_v774::Pose;
use mako_protocol::v774::entities::clientbound::SpawnEntity;
use mako_protocol::v774::metadata::EntityDataValue;
use mako_render::v774::{MAX_PARTS, MobPose, mob_model};
use mako_world_v774::{EntityStore, MotionRules, Motions, TICK_SECONDS, motion_rules};
use serde_json::Value;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const PARTS: [&str; 6] = [
    "head",
    "body",
    "right_arm",
    "left_arm",
    "right_leg",
    "left_leg",
];
const POSE_INDEX: u8 = 6;
/// How far the third person camera is behind the eye, in blocks.
const CAMERA: f32 = 4.0;

fn bits(value: &Value) -> Result<f64> {
    let hex = value.as_str().ok_or("expected hex")?;
    Ok(f64::from_bits(u64::from_str_radix(hex, 16)?))
}

fn float(value: &Value) -> Result<f32> {
    let hex = value.as_str().ok_or("expected hex")?;
    Ok(f32::from_bits(u32::from_str_radix(hex, 16)?))
}

fn numbers<const N: usize>(value: &Value) -> Result<[f32; N]> {
    let mut out = [0.0; N];
    for (cell, value) in out.iter_mut().zip(value.as_array().ok_or("numbers")?) {
        *cell = value.as_f64().ok_or("number")? as f32;
    }
    Ok(out)
}

fn position(tick: &Value) -> Result<[f64; 3]> {
    Ok([bits(&tick["x"])?, bits(&tick["y"])?, bits(&tick["z"])?])
}

#[test]
fn the_own_swimmer_moves_like_the_real_one() -> Result {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("traces/1.21.11-model-own/own_swim.json");
    let trace: Value = serde_json::from_str(&fs::read_to_string(path)?)?;
    let ticks = trace["ticks"].as_array().ok_or("ticks")?;
    let model = mob_model("minecraft:player").ok_or("player")?;
    let mut store = EntityStore::new();
    store.spawn(&SpawnEntity {
        entity_id: 1,
        uuid: 1,
        kind: 0,
        position: position(&ticks[0])?,
        velocity: Default::default(),
        pitch: 0,
        yaw: 0,
        head_yaw: 0,
        data: 0,
    });
    let mut motions = Motions::default();
    motions.track_rules(&store, |_| MotionRules {
        exact: true,
        ..motion_rules("minecraft:player")
    });
    let mut mats = [Mat4::IDENTITY; MAX_PARTS];
    let (mut frames, mut placed) = (0, 0);
    let mut problems = Vec::new();
    for tick in &ticks[1..] {
        let at = &tick["tick"];
        // The recorder's frame comes before the changes of its tick.
        for record in tick["models"].as_array().into_iter().flatten() {
            let state = &record["state"];
            let number = |key: &str| state[key].as_f64().map(|v| v as f32).ok_or("state");
            let partial = record["partial"].as_f64().ok_or("partial")? as f32;
            let ours = motions.get(1).ok_or("motion")?.sample(partial);
            frames += 1;
            for (what, ours, real, slack) in [
                ("swim", ours.swim, number("swimAmount")?, 1e-3),
                ("walk", ours.limb_swing, number("walkAnimationPos")?, 2e-3),
                (
                    "speed",
                    ours.limb_amount,
                    number("walkAnimationSpeed")?,
                    1e-3,
                ),
                ("pitch", ours.pitch, number("xRot")?, 1e-3),
            ] {
                if (ours - real).abs() > slack {
                    problems.push(format!("tick {at}: {what} {ours}, real {real}"));
                }
            }
            let pose = MobPose {
                limb_swing: ours.limb_swing,
                limb_amount: ours.limb_amount,
                head_pitch: ours.pitch,
                body_yaw: ours.body_yaw,
                head_yaw: ours.head_yaw,
                // The recorder's player is older than its scene.
                age: number("ageInTicks")?,
                swim: ours.swim,
                swimming: state["isVisuallySwimming"] == true,
                swim_in_water: state["isInWater"] == true,
                ..MobPose::default()
            };
            model.quads_and_parts(&pose, &mut Vec::new(), &mut mats);
            let whole = Mat4::from_cols_array(&numbers(&record["matrix"])?);
            let mut pairs = Vec::new();
            for name in PARTS {
                let [x, y, z, rx, ry, rz] = numbers(&record["parts"][name])?;
                let real = whole
                    * Mat4::from_scale(Vec3::splat(1.0 / 16.0))
                    * Mat4::from_rotation_translation(
                        Quat::from_euler(EulerRot::ZYX, rz, ry, rx),
                        Vec3::new(x, y, z),
                    );
                let ours = mats[model.part_index(name).ok_or("part")?]
                    * Mat4::from_scale(Vec3::splat(1.0 / 16.0));
                pairs.push((name, ours, real));
            }
            // Where the camera is while the eye rises or sinks was not recorded: the parts are
            // compared with the body's place then.
            let look = number("xRot")?.to_radians();
            let settled = ours.swim == 1.0 && pose.swimming && number("xRot")? == ours.pitch;
            let shift = if settled {
                placed += 1;
                Vec3::Y * number("eyeHeight")? + Vec3::new(0.0, look.sin(), -look.cos()) * CAMERA
            } else {
                let body = &pairs[1];
                body.1.transform_point3(Vec3::ZERO) - body.2.transform_point3(Vec3::ZERO)
            };
            for (name, ours, real) in pairs {
                let off = [Vec3::ZERO, Vec3::X * 8.0, Vec3::Y * 8.0, Vec3::Z * 8.0]
                    .map(|p| {
                        let real = real.transform_point3(p) + shift;
                        real.distance(ours.transform_point3(p)) * 16.0
                    })
                    .into_iter()
                    .fold(0.0, f32::max);
                if off > 0.05 {
                    problems.push(format!("tick {at}: {name} is {off} pixels off"));
                }
            }
        }
        let entity = store.get_mut(1).ok_or("entity")?;
        entity.position = position(tick)?;
        entity.pitch = float(&tick["pitch"])?;
        let pose = match tick["pose"].as_str() {
            Some("SWIMMING") => Pose::Swimming,
            _ => Pose::Standing,
        };
        entity
            .metadata
            .insert(POSE_INDEX, EntityDataValue::Pose(pose.id()));
        motions.advance(TICK_SECONDS as f32, &store);
    }
    assert!(
        frames > 60 && placed > 30,
        "only {frames} frames, {placed} placed"
    );
    assert!(problems.is_empty(), "{}", problems.join("\n"));
    Ok(())
}
