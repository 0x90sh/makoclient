//! The F5 camera of 1.21.11 against the real client: per scenario where the third-person camera
//! ends up (`camera_pos` in the oracle trace) for the player's eye, look and the blocks around
//! (`crates/mako-difftest/scenarios/1.21.11-camera`, traces recorded by `tools/oracle-1211`).

use std::collections::HashMap;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};

use mako_client_v774::v774_view::{Perspective, view_for};
use mako_physics_v774::{Aabb, BlockPhysics, CollisionWorld};
use serde_json::Value;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const SET: &str = "1.21.11-camera";
const TRACE_HINT: &str = "record it with tools/oracle-1211 (see docs/17-minecraft-1-21-11.md)";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf()
}

fn double(v: &Value) -> Result<f64> {
    Ok(f64::from_bits(u64::from_str_radix(
        v.as_str().ok_or("expected hex double")?,
        16,
    )?))
}

fn float(v: &Value) -> Result<f32> {
    Ok(f32::from_bits(u32::from_str_radix(
        v.as_str().ok_or("expected hex float")?,
        16,
    )?))
}

/// The boxes of one block shape, in block-local coordinates.
type Shape = Vec<[f64; 6]>;

/// `None` for shapes this test does not model (stairs, doors, open trapdoors, small blocks).
fn shape_of(state: &str) -> Option<Shape> {
    let name = state.split('[').next().unwrap_or(state);
    Some(match name {
        "minecraft:stone" | "minecraft:barrier" | "minecraft:ice" | "minecraft:oak_leaves" => {
            vec![[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]]
        }
        // Glass blocks the player but not the camera.
        "minecraft:glass" | "minecraft:red_stained_glass" | "minecraft:tinted_glass" => vec![],
        // A pane or bars without neighbours is a thin post.
        "minecraft:glass_pane" | "minecraft:iron_bars" => {
            vec![[0.4375, 0.0, 0.4375, 0.5625, 1.0, 0.5625]]
        }
        "minecraft:oak_fence" => {
            vec![[0.375, 0.0, 0.375, 0.625, 1.5, 0.625]]
        }
        "minecraft:oak_fence_gate" if state.contains("open=false") => {
            vec![[0.375, 0.0, 0.375, 0.625, 1.5, 0.625]]
        }
        "minecraft:oak_fence_gate" => vec![],
        "minecraft:cobblestone_wall" => vec![[0.25, 0.0, 0.25, 0.75, 1.5, 0.75]],
        "minecraft:stone_slab" => {
            if state.contains("type=top") {
                vec![[0.0, 0.5, 0.0, 1.0, 1.0, 1.0]]
            } else {
                vec![[0.0, 0.0, 0.0, 1.0, 0.5, 1.0]]
            }
        }
        "minecraft:oak_trapdoor" if state.contains("open=false") => {
            vec![[0.0, 0.0, 0.0, 1.0, 0.1875, 1.0]]
        }
        "minecraft:snow" | "minecraft:white_carpet" | "minecraft:cobweb" => vec![],
        _ => return None,
    })
}

struct Grid {
    cells: HashMap<(i32, i32, i32), Shape>,
}

impl CollisionWorld for Grid {
    fn block_physics(&self, _x: i32, _y: i32, _z: i32) -> BlockPhysics {
        BlockPhysics::AIR
    }

    fn block_boxes(&self, x: i32, y: i32, z: i32, out: &mut Vec<Aabb>) {
        for b in self.cells.get(&(x, y, z)).into_iter().flatten() {
            let (fx, fy, fz) = (f64::from(x), f64::from(y), f64::from(z));
            out.push(Aabb::new(
                fx + b[0],
                fy + b[1],
                fz + b[2],
                fx + b[3],
                fy + b[4],
                fz + b[5],
            ));
        }
    }

    fn is_loaded(&self, _chunk_x: i32, _chunk_z: i32) -> bool {
        true
    }
}

fn grid(scenario: &Value) -> Result<Option<Grid>> {
    let mut cells = HashMap::new();
    for b in scenario["blocks"].as_array().ok_or("blocks")? {
        let corner = |key: &str| -> Result<[i32; 3]> {
            let list = b[key].as_array().ok_or("corner")?;
            let at =
                |i: usize| -> Result<i32> { Ok(i32::try_from(list[i].as_i64().ok_or("int")?)?) };
            Ok([at(0)?, at(1)?, at(2)?])
        };
        let (from, to) = (corner("from")?, corner("to")?);
        let Some(shape) = shape_of(b["state"].as_str().ok_or("state")?) else {
            return Ok(None);
        };
        for x in from[0].min(to[0])..=from[0].max(to[0]) {
            for y in from[1].min(to[1])..=from[1].max(to[1]) {
                for z in from[2].min(to[2])..=from[2].max(to[2]) {
                    cells.insert((x, y, z), shape.clone());
                }
            }
        }
    }
    Ok(Some(Grid { cells }))
}

/// Whether the scenario was checked (`false`: it holds a shape this test does not model).
fn check(name: &str) -> Result<bool> {
    let scenario_path = root()
        .join("scenarios")
        .join(SET)
        .join(format!("{name}.json"));
    let scenario: Value = serde_json::from_str(&fs::read_to_string(&scenario_path)?)?;
    let trace_path = root().join("traces").join(SET).join(format!("{name}.json"));
    let text = fs::read_to_string(&trace_path)
        .map_err(|e| format!("cannot read {}: {e}; {TRACE_HINT}", trace_path.display()))?;
    let trace: Value = serde_json::from_str(&text)?;
    let tick = trace["ticks"]
        .as_array()
        .and_then(|t| t.last())
        .ok_or("ticks")?;
    let eye = [
        double(&tick["x"])?,
        double(&tick["y"])? + f64::from(float(&tick["eye_height"])?),
        double(&tick["z"])?,
    ];
    let (yaw, pitch) = (float(&tick["yaw"])?, float(&tick["pitch"])?);
    let perspective = match tick["camera_type"].as_str().ok_or("camera_type")? {
        "THIRD_PERSON_BACK" => Perspective::Back,
        "THIRD_PERSON_FRONT" => Perspective::Front,
        other => return Err(format!("unexpected camera type {other}").into()),
    };
    let Some(world) = grid(&scenario)? else {
        return Ok(false);
    };
    let mut boxes = Vec::new();
    let view = view_for(perspective, &world, eye, yaw, pitch, &mut boxes);
    let want: Vec<f64> = tick["camera_pos"]
        .as_array()
        .ok_or("camera_pos")?
        .iter()
        .map(double)
        .collect::<Result<_>>()?;
    for axis in 0..3 {
        assert!(
            (view.eye[axis] - want[axis]).abs() < 1e-3,
            "{name}: axis {axis} ours {:?} real {want:?}",
            view.eye
        );
    }
    let want_yaw = float(&tick["camera_yaw"])?;
    let want_pitch = float(&tick["camera_pitch"])?;
    assert!(
        (view.yaw - want_yaw).abs() < 1e-3 && (view.pitch - want_pitch).abs() < 1e-3,
        "{name}: look ours ({}, {}) real ({want_yaw}, {want_pitch})",
        view.yaw,
        view.pitch
    );
    Ok(true)
}

#[test]
fn the_camera_clips_like_the_real_client() -> Result {
    let dir = root().join("traces").join(SET);
    let mut names: Vec<String> = fs::read_dir(&dir)
        .map_err(|e| format!("cannot read {}: {e}; {TRACE_HINT}", dir.display()))?
        .filter_map(|entry| {
            let name = entry.ok()?.file_name().into_string().ok()?;
            name.strip_suffix(".json").map(str::to_string)
        })
        .collect();
    names.sort();
    assert!(names.len() >= 40, "only {} camera traces", names.len());
    let mut checked = 0;
    for name in &names {
        checked += usize::from(check(name)?);
    }
    assert!(
        checked >= 30,
        "only {checked} camera scenarios were checked"
    );
    Ok(())
}
