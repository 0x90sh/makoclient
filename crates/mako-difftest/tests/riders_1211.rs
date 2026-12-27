//! Riders against the real 1.21.11 client (`traces/1.21.11-model-riders`): which way the body of a
//! rider faces on its mount, and how its arms and legs are bent.

use std::error::Error;
use std::fs;
use std::path::Path;

use glam::{EulerRot, Mat4, Quat, Vec3};
use mako_render::v774::{MAX_PARTS, MobPose, mob_model};
use mako_world_v774::{rider_body_yaw, wrap_degrees};
use serde_json::Value;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn number(value: &Value) -> Result<f32> {
    Ok(value.as_f64().ok_or("number")? as f32)
}

fn trace(file: &str) -> Result<Value> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("traces/1.21.11-model-riders")
        .join(file);
    Ok(serde_json::from_str(&fs::read_to_string(path)?)?)
}

fn frames(trace: &Value) -> impl Iterator<Item = &Value> {
    let ticks = trace["ticks"].as_array().into_iter().flatten();
    ticks.flat_map(|tick| tick["models"].as_array().into_iter().flatten())
}

/// Boats and carts do not turn a rider's body like a mount does; they are not living models, so
/// their riders are the ones without a mount among the frames.
fn mount_of<'a>(frames: &'a [&Value], rider: &Value) -> Result<Option<&'a Value>> {
    let at = |frame: &Value, axis: &str| number(&frame["state"][axis]);
    for frame in frames {
        let same = frame["state"]["ageInTicks"] == rider["state"]["ageInTicks"]
            || rider["type"] == "minecraft:player";
        if frame["id"] != rider["id"]
            && same
            && frame["partial"] == rider["partial"]
            && (at(frame, "x")? - at(rider, "x")?).abs() < 0.6
            && (at(frame, "z")? - at(rider, "z")?).abs() < 0.6
        {
            return Ok(Some(frame));
        }
    }
    Ok(None)
}

#[test]
fn the_body_of_a_rider_follows_its_head_and_its_mount() -> Result {
    let mut checked = 0;
    for file in ["01_front.json", "1_own_pig.json"] {
        let trace = trace(file)?;
        for tick in trace["ticks"].as_array().ok_or("ticks")? {
            let models: Vec<&Value> = tick["models"].as_array().into_iter().flatten().collect();
            for rider in models
                .iter()
                .filter(|m| m["state"]["isPassenger"] == true || m["state"]["isRiding"] == true)
            {
                let Some(mount) = mount_of(&models, rider)? else {
                    continue;
                };
                let body = number(&rider["state"]["bodyRot"])?;
                let head = body + number(&rider["state"]["yRot"])?;
                let ours = rider_body_yaw(head, number(&mount["state"]["bodyRot"])?);
                assert!(
                    wrap_degrees(ours - body).abs() < 0.01,
                    "{file} {} on {}: {ours} for {body}",
                    rider["type"],
                    mount["type"]
                );
                checked += 1;
            }
        }
    }
    assert!(checked > 300, "{checked} riders");
    Ok(())
}

#[test]
fn riders_bend_their_arms_and_legs_like_the_real_ones() -> Result {
    let mut checked = 0;
    let mut mats = [Mat4::IDENTITY; MAX_PARTS];
    let mut quads = Vec::new();
    for file in ["01_front.json", "1_own_pig.json"] {
        let trace = trace(file)?;
        for frame in frames(&trace) {
            let state = &frame["state"];
            let rides = state["isPassenger"] == true || state["isRiding"] == true;
            let kind = frame["type"].as_str().ok_or("type")?;
            let Some(model) = mob_model(kind).filter(|_| rides) else {
                continue;
            };
            let pose = MobPose {
                body_yaw: 180.0,
                age: number(&state["ageInTicks"])?,
                limb_swing: number(&state["walkAnimationPos"])?,
                limb_amount: number(&state["walkAnimationSpeed"])?,
                on_ground: true,
                riding: true,
                ..MobPose::default()
            };
            model.quads_and_parts(&pose, &mut quads, &mut mats);
            for part in ["right_leg", "left_leg", "right_arm", "left_arm"] {
                let index = model.part_index(part).ok_or(part)?;
                let angle = |i: usize| number(&frame["parts"][part][i]);
                let real = Quat::from_euler(EulerRot::ZYX, angle(5)?, angle(4)?, angle(3)?);
                for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
                    let theirs = Vec3::new(-1.0, -1.0, 1.0) * (real * axis);
                    let ours = mats[index].transform_vector3(axis).normalize();
                    assert!(
                        ours.distance(theirs) < 0.002,
                        "{file} {kind} {part} at age {}: {ours} for {theirs}",
                        pose.age
                    );
                }
                checked += 1;
            }
        }
    }
    assert!(checked > 1000, "{checked} arms and legs");
    Ok(())
}
