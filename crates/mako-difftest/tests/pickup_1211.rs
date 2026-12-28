//! What was picked up on the real 1.21.11 client, frame by frame.
//!
//! `tools/oracle-1211` records for every frame where an entity that is not alive was drawn from the
//! camera and how far into the tick that was (`record_draw_frames`). Here the same pickups go through
//! [`Pickup`]. The scenes are `pickup_*` in `scenarios/1.21.11-dropped-items`: an item and an orb
//! taken by a player who stands or walks, by another player and by a zombie, and an arrow.

use std::error::Error;
use std::fs;
use std::path::Path;

use mako_physics_v774::Pickup;
use serde_json::Value;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

/// The recorder rounds to 0.00001.
const EXACT: f64 = 2e-5;
const PLAYER_EYE: f64 = 1.62;
const ZOMBIE_EYE: f64 = 1.74;

fn bits(v: &Value) -> Result<f64> {
    let hex = v.as_str().ok_or("expected hex")?;
    Ok(f64::from_bits(u64::from_str_radix(hex, 16)?))
}

fn place(v: &Value) -> Result<[f64; 3]> {
    Ok([bits(&v["x"])?, bits(&v["y"])?, bits(&v["z"])?])
}

fn removed(tick: &Value) -> Vec<i64> {
    let packets = tick["packets"].as_array().into_iter().flatten();
    packets
        .filter(|packet| packet["type"] == "recv_remove_entities")
        .filter_map(|packet| packet["wire"].as_str())
        // One entity with an id below 128 each.
        .filter(|wire| wire.len() == 4 && wire.starts_with("01"))
        .filter_map(|wire| i64::from_str_radix(&wire[2..], 16).ok())
        .collect()
}

/// Replays every pickup of a scene. `other` says where someone else who picks up stands in a tick
/// and how high their eyes are, and which entities they take.
fn replay(name: &str, other: impl Fn(usize, i64) -> Option<([f64; 3], f64)>) -> Result<usize> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("traces/1.21.11-dropped-items")
        .join(format!("{name}.json"));
    let json: Value = serde_json::from_str(&fs::read_to_string(path)?)?;
    let ticks = &json["ticks"].as_array().ok_or("ticks")?[1..];
    let mut frames = 0;
    for taken in 1..ticks.len() {
        for id in removed(&ticks[taken]) {
            let drawn = ticks.get(taken + 1).map(|tick| &tick["draws"]);
            let mut drawn = drawn.and_then(Value::as_array).into_iter().flatten();
            let Some(drawn) = drawn.find(|draw| draw["id"] == id) else {
                continue;
            };
            let at = |i: usize| drawn["position"][i].as_f64().ok_or("position");
            let from = [at(0)?, at(1)?, at(2)?];
            let target = |tick: usize| -> Result<[f64; 3]> {
                let ([x, y, z], eye) = match other(tick, id) {
                    Some(other) => other,
                    None => (place(&ticks[tick])?, PLAYER_EYE),
                };
                Ok([x, y + eye / 2.0, z])
            };
            let mut flight = Pickup::new(from, target(taken - 1)?);
            for tick in taken..ticks.len() - 1 {
                let flies = flight.tick(target(tick)?);
                // The frames before the next tick show the world after this one.
                let camera = [place(&ticks[tick - 1])?, place(&ticks[tick])?];
                let drawn = ticks[tick + 1]["draw_frames"].as_array();
                for frame in drawn.into_iter().flatten().filter(|f| f["id"] == id) {
                    assert!(flies, "{name}: {id} still flies in tick {tick}");
                    let partial = frame["partial_tick"].as_f64().ok_or("partial tick")?;
                    let ours = flight.position(partial as f32);
                    for axis in 0..3 {
                        let eye = if axis == 1 { PLAYER_EYE } else { 0.0 };
                        let [from, to] = camera.map(|at| at[axis]);
                        let seen = frame["from_camera"][axis].as_f64().ok_or("place")?;
                        let real = seen + from + (to - from) * partial + eye;
                        assert!(
                            (ours[axis] - real).abs() < EXACT,
                            "{name}: {id} in tick {tick}+{partial}: {ours:?}, real {real} on axis {axis}"
                        );
                    }
                    frames += 1;
                }
                if !flies {
                    break;
                }
            }
        }
    }
    Ok(frames)
}

#[test]
fn it_flies_to_the_own_player() -> Result {
    for (name, least) in [
        ("pickup_own", 20),
        ("pickup_arrow", 10),
        ("pickup_sounds", 30),
    ] {
        let frames = replay(name, |_, _| None)?;
        println!("{name}: {frames} frames");
        assert!(frames >= least, "{name}: only {frames} frames");
    }
    Ok(())
}

#[test]
fn it_flies_to_another_player_and_to_a_zombie() -> Result {
    let frames = replay("pickup_other", |tick, _| {
        let x = if tick < 50 { 0.5 } else { 2.0 };
        Some(([x, 4.0, 5.5], PLAYER_EYE))
    })?;
    assert!(frames >= 30, "only {frames} frames");
    let frames = replay("pickup_mob", |_, _| Some(([0.5, 4.0, 5.5], ZOMBIE_EYE)))?;
    assert!(frames >= 10, "only {frames} frames");
    Ok(())
}
