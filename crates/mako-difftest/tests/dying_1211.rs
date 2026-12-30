//! How dead mobs and players fall onto their side, against the matrices the real 1.21.11 client drew them
//! with (`traces/1.21.11-shots-dying`, scenarios of the same name, oracle run 52849102119).

use std::error::Error;
use std::fs;
use std::path::Path;

use glam::{Mat4, Vec3};
use mako_render::v774::{Look, MAX_PARTS, MobPose, death_fall, mob_model, passive_model};
use serde_json::Value;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

/// Blocks, and a cosine: the trace is rounded to 0.00001.
const TOLERANCE: f32 = 0.002;
/// A player that sneaks is drawn this far below its feet.
const SNEAK_DROP: f32 = 0.125;
/// They sway and bob as a whole, so their age counts.
const SWAYING: [&str; 4] = [
    "minecraft:cod",
    "minecraft:salmon",
    "minecraft:tropical_fish",
    "minecraft:pufferfish",
];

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
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("traces/1.21.11-shots-dying/bodies.json");
    let trace: Value = serde_json::from_str(&fs::read_to_string(path)?)?;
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
