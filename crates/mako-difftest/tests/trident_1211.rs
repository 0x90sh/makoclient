//! A thrown Loyalty trident compared with the real 1.21.11 client's entity, tick by tick.
//!
//! `tools/oracle-1211` records the trident entity in the client world each tick
//! (`projectiles: true` in the scenario): position and motion as raw f64 bits, and the synced
//! entity data (10 in ground, 8 flags with 2 = no-clip, 11 loyalty, 12 glint). The scenarios
//! (`1.21.11-trident`) throw a Loyalty III and a Loyalty I trident at a stone wall 20 blocks
//! away from a player standing at the start. Record again with the `Oracle traces` workflow
//! (`oracle-1211`, scenarios `crates/mako-difftest/scenarios/1.21.11-trident`).
//!
//! What is compared, with the tolerance and why:
//! - Flight to the wall: from the first recorded tick, our `Projectile` must reproduce each
//!   recorded position within 1e-6 blocks (no server correction happens in flight), and stick
//!   at z 20.95 (the wall face at 21 minus 0.05).
//! - Loyalty return: from the tick the trident is first seen in the ground, each tick's position
//!   within 2e-3 blocks. The real client's entity also takes the server's corrections of about
//!   1e-4 blocks, and its tick clock jitters: now and then it steps 0 or 2 times between two
//!   recorded ticks. We try 0, 1 and 2 steps per tick, take the closest (it must be within
//!   the tolerance) and allow at most two such ticks per recording. Measured on regular ticks
//!   the error is 5e-8 blocks after five ticks, so the tolerance only leaves room for the
//!   corrections.

use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};

use mako_physics_v774::{
    Aabb, BlockPhysics, CollisionWorld, Projectile, ProjectileKind, ServerState,
};
use serde_json::Value;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const TOLERANCE: f64 = 2e-3;
const FLIGHT_TOLERANCE: f64 = 1e-6;

fn trace(name: &str) -> Result<Vec<Value>> {
    let path: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("traces")
        .join("1.21.11-trident")
        .join(format!("{name}.json"));
    let text = fs::read_to_string(&path).map_err(|e| format!("{} ({e})", path.display()))?;
    let json: Value = serde_json::from_str(&text)?;
    Ok(json["ticks"].as_array().ok_or("ticks")?[1..].to_vec())
}

fn f64_bits(v: &Value) -> Result<f64> {
    Ok(f64::from_bits(u64::from_str_radix(
        v.as_str().ok_or("expected hex")?,
        16,
    )?))
}

fn f32_bits(v: &Value) -> Result<f32> {
    Ok(f32::from_bits(u32::from_str_radix(
        v.as_str().ok_or("expected hex")?,
        16,
    )?))
}

/// What the recording says about the trident on one tick.
#[derive(Clone, Copy)]
struct Seen {
    position: [f64; 3],
    velocity: [f64; 3],
    in_ground: bool,
    no_clip: bool,
    loyalty: u8,
}

fn trident(tick: &Value) -> Result<Option<Seen>> {
    for p in tick["projectiles"].as_array().into_iter().flatten() {
        if p["type"].as_str() != Some("minecraft:trident") {
            continue;
        }
        let data = &p["data"];
        let flags: i32 = data["8"].as_str().map_or(Ok(0), str::parse)?;
        return Ok(Some(Seen {
            position: [f64_bits(&p["x"])?, f64_bits(&p["y"])?, f64_bits(&p["z"])?],
            velocity: [
                f64_bits(&p["motion_x"])?,
                f64_bits(&p["motion_y"])?,
                f64_bits(&p["motion_z"])?,
            ],
            in_ground: data["10"].as_str() == Some("true"),
            no_clip: flags & 2 != 0,
            loyalty: data["11"].as_str().map_or(Ok(0), str::parse)?,
        }));
    }
    Ok(None)
}

/// The player's eye on one tick.
fn eye(tick: &Value) -> Result<[f64; 3]> {
    Ok([
        f64_bits(&tick["x"])?,
        f64_bits(&tick["y"])? + f64::from(f32_bits(&tick["eye_height"])?),
        f64_bits(&tick["z"])?,
    ])
}

fn state(seen: Seen) -> ServerState {
    ServerState {
        position: seen.position,
        velocity: seen.velocity,
        in_ground: seen.in_ground,
        no_clip: seen.no_clip,
        loyalty: seen.loyalty,
        no_gravity: false,
    }
}

/// The scenario's world: a stone floor at y 3 and a stone wall at z 21 (y 4 to 16).
struct Arena;

impl CollisionWorld for Arena {
    fn block_physics(&self, x: i32, y: i32, z: i32) -> BlockPhysics {
        let floor = y == 3 && (-8..=8).contains(&x) && (-8..=60).contains(&z);
        let wall = z == 21 && (-8..=8).contains(&x) && (4..=16).contains(&y);
        if floor || wall {
            BlockPhysics::SOLID
        } else {
            BlockPhysics::AIR
        }
    }

    fn block_boxes(&self, x: i32, y: i32, z: i32, out: &mut Vec<Aabb>) {
        mako_physics_v774::collision::push_block_boxes(self.block_physics(x, y, z), x, y, z, out);
    }

    fn is_loaded(&self, _: i32, _: i32) -> bool {
        true
    }
}

fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|i| (a[i] - b[i]).abs()).fold(0.0, f64::max)
}

/// The first tick with a trident and the first tick it is in the ground.
fn key_ticks(ticks: &[Value]) -> Result<(usize, usize)> {
    let mut first = None;
    for (i, tick) in ticks.iter().enumerate() {
        if let Some(seen) = trident(tick)? {
            first.get_or_insert(i);
            if seen.in_ground {
                return Ok((first.ok_or("no trident")?, i));
            }
        }
    }
    Err("the trident never stuck".into())
}

fn flight_to_the_wall(name: &str) -> Result {
    let ticks = trace(name)?;
    let (spawn, stuck) = key_ticks(&ticks)?;
    let first = trident(&ticks[spawn])?.ok_or("spawn")?;
    let mut p = Projectile::new(ProjectileKind::Trident, state(first), 0.0, 0.0);
    let mut scratch = Vec::new();
    let mut worst = 0.0_f64;
    for tick in &ticks[spawn + 1..stuck] {
        p.tick(&Arena, Some(eye(tick)?), &mut scratch);
        let seen = trident(tick)?.ok_or("flight tick")?;
        worst = worst.max(distance(p.position(), seen.position));
        assert!(!p.is_stuck(), "{name}: stuck early");
    }
    assert!(worst < FLIGHT_TOLERANCE, "{name}: flight off by {worst}");
    p.tick(&Arena, Some(eye(&ticks[stuck])?), &mut scratch);
    assert!(p.is_stuck(), "{name}: it must stick on the recorded tick");
    let seen = trident(&ticks[stuck])?.ok_or("stuck")?;
    assert!(
        (p.position()[2] - seen.position[2]).abs() < 1e-3,
        "{name}: z {} against {}",
        p.position()[2],
        seen.position[2]
    );
    Ok(())
}

/// What a replay of the return measured.
struct Trip {
    worst: f64,
    compared: usize,
    sounds: usize,
    /// Ticks where the real entity stepped 0 or 2 times instead of once.
    irregular: Vec<(usize, usize)>,
}

/// Replays from the tick the trident is first in the ground to the pickup. `lag` lists ticks
/// where the recording still shows the entity in place while our model has started back.
///
/// The real client's entity sometimes steps 0 or 2 times between two recorded ticks (the
/// headless client's tick clock jitters: a tick with no movement while the server's state
/// arrives, a tick with a double step). Each tick we try 0, 1 and 2 steps and take the
/// closest; the closest must still be within [`TOLERANCE`], and such ticks are counted.
fn return_trip(name: &str, lag: &[usize]) -> Result<Trip> {
    let ticks = trace(name)?;
    let (_, stuck) = key_ticks(&ticks)?;
    let first = trident(&ticks[stuck])?.ok_or("stuck")?;
    let mut p = Projectile::new(ProjectileKind::Trident, state(first), 0.0, 0.0);
    let mut scratch = Vec::new();
    p.tick(&Arena, Some(eye(&ticks[stuck])?), &mut scratch);
    let mut trip = Trip {
        worst: 0.0,
        compared: 0,
        sounds: 0,
        irregular: Vec::new(),
    };
    for (offset, tick) in ticks[stuck + 1..].iter().enumerate() {
        let Some(seen) = trident(tick)? else { break };
        let index = stuck + 1 + offset;
        let eye = eye(tick)?;
        let mut step = |p: &mut Projectile, sounds: &mut usize| {
            p.tick(&Arena, Some(eye), &mut scratch);
            *sounds += usize::from(p.take_return_sound());
        };
        if lag.contains(&index) {
            let mut heard = 0;
            step(&mut p, &mut heard);
            trip.sounds += heard;
            continue;
        }
        // One step first, so a tie (a trident standing in the wall) counts as the usual step.
        let mut best: Option<(f64, usize, Projectile, usize)> = None;
        for steps in [1, 0, 2] {
            let mut candidate = p;
            let mut heard = 0;
            for _ in 0..steps {
                step(&mut candidate, &mut heard);
            }
            let error = distance(candidate.position(), seen.position);
            if best.is_none_or(|(e, ..)| error < e - 1e-9) {
                best = Some((error, steps, candidate, heard));
            }
        }
        let (error, steps, chosen, heard) = best.ok_or("no candidate")?;
        assert!(
            error < TOLERANCE,
            "{name}: tick {index} off by {error} even with 0 to 2 steps: ours {:?}, recorded {:?}",
            chosen.position(),
            seen.position
        );
        p = chosen;
        if steps == 0 {
            // The server's state arrives instead of a step.
            p.sync(state(seen));
        }
        trip.sounds += heard;
        trip.worst = trip.worst.max(error);
        trip.compared += 1;
        if steps != 1 {
            trip.irregular.push((index, steps));
        }
    }
    Ok(trip)
}

#[test]
fn loyalty_3_flies_to_the_wall_like_the_real_client() -> Result {
    flight_to_the_wall("loyalty_3_wall")
}

#[test]
fn loyalty_1_flies_to_the_wall_like_the_real_client() -> Result {
    flight_to_the_wall("loyalty_1_wall")
}

#[test]
fn loyalty_1_return_follows_the_real_client() -> Result {
    let trip = return_trip("loyalty_1_wall", &[])?;
    println!(
        "loyalty 1: {} ticks, worst error {:e}, irregular {:?}",
        trip.compared, trip.worst, trip.irregular
    );
    assert!(trip.compared > 40, "{} ticks compared", trip.compared);
    assert!(trip.irregular.len() <= 2, "{:?}", trip.irregular);
    assert_eq!(trip.sounds, 1, "the return sound plays once");
    Ok(())
}

#[test]
fn loyalty_3_return_follows_the_real_client() -> Result {
    // The recording still shows the trident in the wall on the tick our model starts it back
    // (the entity data and the server's first steps reach the client one tick later); the
    // next tick shows both steps.
    let ticks = trace("loyalty_3_wall")?;
    let (_, stuck) = key_ticks(&ticks)?;
    let trip = return_trip("loyalty_3_wall", &[stuck + 5])?;
    println!(
        "loyalty 3: {} ticks, worst error {:e}, irregular {:?}",
        trip.compared, trip.worst, trip.irregular
    );
    assert!(trip.compared > 15, "{} ticks compared", trip.compared);
    assert!(trip.irregular.len() <= 2, "{:?}", trip.irregular);
    assert_eq!(trip.sounds, 1, "the return sound plays once");
    Ok(())
}
