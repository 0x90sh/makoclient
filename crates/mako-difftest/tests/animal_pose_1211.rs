//! The parts of animals against the real 1.21.11 client (`traces/1.21.11-model-animals`, scenarios
//! of the same name): for every recorded frame our model gets the pose the real client had, and
//! each part must sit where the real one sat.

use std::error::Error;
use std::fs;
use std::path::Path;

use glam::{EulerRot, Mat4, Quat, Vec3};
use mako_render::v774::{Look, MAX_PARTS, MobPose, passive_model};
use serde_json::Value;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

/// Our parts the real model draws in another way (blocks, equipment) or as part of another part.
const OURS_ONLY: [&str; 13] = [
    "none",
    "saddle",
    "saddle_top",
    "blanket",
    "bridle",
    "head_saddle",
    "left_rein",
    "right_rein",
    "pumpkin",
    "m1",
    "m2",
    "m3",
    "egg_belly",
];

fn number(value: &Value) -> Result<f32> {
    Ok(value.as_f64().ok_or("number")? as f32)
}

fn joint(at: &[Value], scale: Vec3) -> Result<Mat4> {
    let n = |i: usize| at.get(i).ok_or("part")?.as_f64().ok_or("part".into());
    let v = |i: usize| -> Result<f32> { n(i).map(|v: f64| v as f32) };
    Ok(Mat4::from_scale_rotation_translation(
        scale,
        Quat::from_euler(EulerRot::ZYX, v(5)?, v(4)?, v(3)?),
        Vec3::new(v(0)?, v(1)?, v(2)?),
    ))
}

/// Where the real client put the part at `path`, in pixels below the model's origin.
fn real(frame: &Value, path: &str) -> Result<Mat4> {
    let root = frame["root"].as_array().ok_or("root")?;
    let size = |v: &[Value]| -> Result<Vec3> {
        Ok(Vec3::new(number(&v[0])?, number(&v[1])?, number(&v[2])?))
    };
    let mut matrix = joint(root, size(&root[6..])?)?;
    let mut at = 0;
    while at < path.len() {
        at = path[at + 1..].find('/').map_or(path.len(), |i| at + 1 + i);
        let name = &path[..at];
        let scale = match frame["scales"][name].as_array() {
            Some(scale) => size(scale)?,
            None => Vec3::ONE,
        };
        matrix *= joint(frame["parts"][name].as_array().ok_or("part")?, scale)?;
    }
    Ok(matrix)
}

fn check(file: &str) -> Result {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("traces/1.21.11-model-animals")
        .join(file);
    let trace: Value = serde_json::from_str(&fs::read_to_string(path)?)?;
    let mut mats = [Mat4::IDENTITY; MAX_PARTS];
    let mut worst: Vec<(f32, String)> = Vec::new();
    let mut frames = 0;
    for tick in trace["ticks"].as_array().ok_or("ticks")? {
        for frame in tick["models"].as_array().into_iter().flatten() {
            let kind = frame["type"].as_str().ok_or("type")?;
            let Some(model) = passive_model(kind) else {
                continue;
            };
            let state = &frame["state"];
            let flag = |name: &str| state[name].as_bool().unwrap_or(false);
            // How far a parrot in the air has its wings up is not in here.
            if state["flapAngle"].as_f64().is_some_and(|flap| flap > 0.0) {
                continue;
            }
            // A camel's walk and the sway of its head, ears and tail are not in here.
            let camel = kind.contains("camel");
            if camel && number(&state["walkAnimationSpeed"])? > 0.0 {
                continue;
            }
            frames += 1;
            let pose = MobPose {
                body_yaw: 180.0,
                head_yaw: number(&state["yRot"])?,
                head_pitch: number(&state["xRot"])?,
                limb_swing: number(&state["walkAnimationPos"])?,
                limb_amount: number(&state["walkAnimationSpeed"])?,
                age: number(&state["ageInTicks"])?,
                baby: flag("isBaby"),
                on_ground: kind == "minecraft:parrot" || flag("isOnLand"),
                swim_in_water: flag("isInWater"),
                ..MobPose::default()
            };
            let look = Look {
                sitting: flag("isSitting") || camel && lies(frame)?,
                sleeping: flag("isSleeping"),
                angry: flag("isAngry"),
                tame: state["collarColor"].is_string(),
                ..Look::default()
            };
            let look = Look {
                sitting: look.sitting || kind == "minecraft:parrot" && perched(frame)?,
                ..look
            };
            model.pose_parts(&pose, &look, &mut mats);
            // Our matrices are in blocks and turned over; the recorded ones in pixels.
            let over = Mat4::from_scale(Vec3::new(-1.0, -1.0, 1.0) / 16.0)
                * Mat4::from_translation(Vec3::new(0.0, -24.016, 0.0));
            let names = frame["parts"].as_object().ok_or("parts")?;
            for (part, ours) in model.parts.iter().zip(&mats) {
                let known = OURS_ONLY.iter().any(|name| part.name.starts_with(name));
                let path = names
                    .keys()
                    .find(|path| path.rsplit('/').next() == Some(part.name));
                let Some(path) = path else {
                    if known || kind == "minecraft:panda" || kind == "minecraft:llama" {
                        continue;
                    }
                    return Err(format!("{kind} has no part {}", part.name).into());
                };
                // A sleeping fox tucks its legs in: the real client does not draw them.
                if names[path].as_array().is_some_and(|at| at.len() > 6) {
                    continue;
                }
                if camel && (part.name.ends_with("ear") || matches!(part.name, "tail" | "head")) {
                    continue;
                }
                let theirs = over * real(frame, path)?;
                let ours = *ours * Mat4::from_scale(Vec3::splat(1.0 / 16.0));
                let off = [Vec3::ZERO, Vec3::X * 8.0, Vec3::Y * 8.0, Vec3::Z * 8.0]
                    .map(|p| {
                        theirs
                            .transform_point3(p)
                            .distance(ours.transform_point3(p))
                            * 16.0
                    })
                    .into_iter()
                    .fold(0.0, f32::max);
                let place = format!("{kind} {} tick {}", part.name, tick["tick"]);
                match worst.iter_mut().find(|(_, at)| {
                    at.rsplit_once(" tick").map(|(at, _)| at)
                        == place.rsplit_once(" tick").map(|(at, _)| at)
                }) {
                    Some(seen) if seen.0 < off => *seen = (off, place),
                    Some(_) => {}
                    None => worst.push((off, place)),
                }
            }
        }
    }
    assert!(frames > 50, "{file}: {frames} frames");
    worst.sort_by(|a, b| b.0.total_cmp(&a.0));
    worst.retain(|(off, _)| *off > 0.02);
    assert!(worst.is_empty(), "{file}: pixels off: {worst:#?}");
    Ok(())
}

/// The recorded state does not say that a camel lies; its body is on the ground then.
fn lies(frame: &Value) -> Result<bool> {
    Ok(number(&frame["parts"]["body"][1])? > 20.0)
}

fn perched(frame: &Value) -> Result<bool> {
    Ok(number(&frame["parts"]["body"][1])? > 18.0)
}

#[test]
fn grown_animals_stand_and_walk_like_the_real_ones() -> Result {
    check("01_walk.json")
}

#[test]
fn animals_sit_and_sleep_like_the_real_ones() -> Result {
    check("02_sit.json")
}

#[test]
fn babies_have_the_real_sizes() -> Result {
    check("03_babies.json")
}
