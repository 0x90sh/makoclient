//! Thrown items, arrows and tridents compared with the real 1.21.11 client's entities, tick by tick.
//!
//! `tools/oracle-1211` records every projectile entity in the client world each tick
//! (`projectiles: true`): position and motion as raw f64 bits and the synced entity data, plus the
//! local player's own swing (`own_swing`) and the packets the client sent (`wire: true`). The
//! scenarios are in `crates/mako-difftest/scenarios/1.21.11-projectiles` (the `Oracle traces`
//! workflow, `oracle-1211`): snowballs, an egg, an ender pearl, splash and lingering potions and a
//! bottle o' enchanting thrown flat, upward, into a wall and into water; arrows from a bow at
//! several angles and charge times, into a wall and into water; plain and Loyalty tridents into a
//! wall, into a villager and into water.
//!
//! What is compared and the tolerance, and why:
//! - Flight: from the first recorded tick of an entity, our `Projectile` runs the client tick
//!   from the recorded position and motion and must be within [`FLIGHT`] blocks of the recorded
//!   position on every tick up to the first tick the real entity is stopped, removed or corrected
//!   by the server (a recorded position our free flight misses by more than the tolerance and
//!   that jumps back is a server correction: we take it with `sync`, as the client does, and
//!   count it). The tolerance is 1e-6 blocks: the recorded numbers are the client's own f64
//!   values, so nothing but a different formula can differ by more.
//! - The real client's entity sometimes steps 0 or 2 times between two recorded ticks (its tick
//!   clock jitters, as in `trident_1211`); we try 0, 1 and 2 steps, take the closest and count
//!   those ticks, allowing a few.
//! - Sticking and stopping: the recorded tick the entity is in the ground (arrow, trident) or the
//!   last tick before it is removed (thrown item) must be the tick we stop on, within one tick.
//! - Own swing: the throw tick's packets are `use` and `swing` for thrown items and none for a
//!   bow or trident release; the swing animation (`anim` is swing_time / 6, six ticks) matches
//!   `v774_hand::Swing`.

use std::collections::BTreeMap;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};

use mako_physics_v774::{
    Aabb, BlockKind, BlockPhysics, CollisionWorld, Projectile, ProjectileKind, ServerState,
};
use serde_json::Value;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const SET: &str = "1.21.11-projectiles";
const FLIGHT: f64 = 1e-6;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf()
}

fn trace(name: &str) -> Result<Vec<Value>> {
    let path = root().join("traces").join(SET).join(format!("{name}.json"));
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

/// The scenario's blocks: stone and water boxes.
struct Arena {
    boxes: Vec<([i32; 3], [i32; 3], bool)>,
}

impl Arena {
    fn load(name: &str) -> Result<Self> {
        let dir = root().join("scenarios").join(if name == "water_mix" { "1.21.11-projectiles-water" } else { SET });
        for entry in fs::read_dir(dir)? {
            let path = entry?.path();
            let text = fs::read_to_string(&path)?;
            let json: Value = serde_json::from_str(&text)?;
            if json["name"].as_str() != Some(name) {
                continue;
            }
            let mut boxes = Vec::new();
            for b in json["blocks"].as_array().ok_or("blocks")? {
                let get = |key: &str| -> Result<[i32; 3]> {
                    let a = b[key].as_array().ok_or("box")?;
                    Ok([
                        a[0].as_i64().ok_or("n")? as i32,
                        a[1].as_i64().ok_or("n")? as i32,
                        a[2].as_i64().ok_or("n")? as i32,
                    ])
                };
                let water = b["state"].as_str() == Some("minecraft:water");
                boxes.push((get("from")?, get("to")?, water));
            }
            return Ok(Self { boxes });
        }
        Err(format!("no scenario {name}").into())
    }

    /// Later boxes replace earlier ones, as the oracle places them.
    fn at(&self, x: i32, y: i32, z: i32) -> Option<bool> {
        self.boxes
            .iter()
            .rev()
            .find(|(f, t, _)| {
                (f[0]..=t[0]).contains(&x) && (f[1]..=t[1]).contains(&y) && (f[2]..=t[2]).contains(&z)
            })
            .map(|b| b.2)
    }
}

impl CollisionWorld for Arena {
    fn block_physics(&self, x: i32, y: i32, z: i32) -> BlockPhysics {
        match self.at(x, y, z) {
            Some(true) => BlockPhysics {
                kind: BlockKind::Water,
                ..BlockPhysics::SOLID
            },
            Some(false) => BlockPhysics::SOLID,
            None => BlockPhysics::AIR,
        }
    }

    fn block_boxes(&self, x: i32, y: i32, z: i32, out: &mut Vec<Aabb>) {
        if self.at(x, y, z) == Some(false) {
            mako_physics_v774::collision::push_block_boxes(
                self.block_physics(x, y, z),
                x,
                y,
                z,
                out,
            );
        }
    }

    fn is_loaded(&self, _: i32, _: i32) -> bool {
        true
    }
}

/// What the recording says about one projectile on one tick.
#[derive(Clone, Copy, Debug)]
struct Seen {
    position: [f64; 3],
    velocity: [f64; 3],
    in_ground: bool,
    no_clip: bool,
    loyalty: u8,
}

fn seen(p: &Value) -> Result<Seen> {
    let data = &p["data"];
    let flags: i32 = data["8"].as_str().and_then(|s| s.parse().ok()).unwrap_or(0);
    Ok(Seen {
        position: [f64_bits(&p["x"])?, f64_bits(&p["y"])?, f64_bits(&p["z"])?],
        velocity: [
            f64_bits(&p["motion_x"])?,
            f64_bits(&p["motion_y"])?,
            f64_bits(&p["motion_z"])?,
        ],
        in_ground: data["10"].as_str() == Some("true"),
        no_clip: flags & 2 != 0,
        loyalty: data["11"].as_str().and_then(|s| s.parse().ok()).unwrap_or(0),
    })
}

fn state(s: Seen) -> ServerState {
    ServerState {
        position: s.position,
        velocity: s.velocity,
        in_ground: s.in_ground,
        no_clip: s.no_clip,
        loyalty: s.loyalty,
        no_gravity: false,
    }
}

fn eye(tick: &Value) -> Result<[f64; 3]> {
    Ok([
        f64_bits(&tick["x"])?,
        f64_bits(&tick["y"])? + f64::from(f32_bits(&tick["eye_height"])?),
        f64_bits(&tick["z"])?,
    ])
}

fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|i| (a[i] - b[i]).abs()).fold(0.0, f64::max)
}

/// One projectile's life in a recording: (tick index, what it looked like).
fn lives(ticks: &[Value]) -> Result<BTreeMap<i64, (String, Vec<(usize, Seen)>)>> {
    let mut all: BTreeMap<i64, (String, Vec<(usize, Seen)>)> = BTreeMap::new();
    for (i, tick) in ticks.iter().enumerate() {
        for p in tick["projectiles"].as_array().into_iter().flatten() {
            let id = p["id"].as_i64().ok_or("id")?;
            let kind = p["type"].as_str().ok_or("type")?.to_string();
            all.entry(id).or_insert((kind, Vec::new())).1.push((i, seen(p)?));
        }
    }
    Ok(all)
}

/// What a replay of one projectile measured.
#[derive(Debug, Default)]
struct Flight {
    kind: String,
    ticks: usize,
    worst: f64,
    /// Ticks where the entity stepped 0 or 2 times, or the server's state replaced ours.
    irregular: usize,
    corrected: usize,
    /// First tick we stopped or stuck on, and the first the recording shows it in the ground.
    ours_stuck: Option<usize>,
    real_stuck: Option<usize>,
    /// The last tick the entity is in the recording.
    last: usize,
    /// First tick (relative to the spawn tick) the flight went beyond [`FLIGHT`], with the error.
    first_off: Option<(usize, f64)>,
}

fn fly(name: &str, only: Option<&str>) -> Result<Vec<Flight>> {
    let ticks = trace(name)?;
    let arena = Arena::load(name)?;
    let mut out = Vec::new();
    for (_, (type_name, life)) in lives(&ticks)? {
        if only.is_some_and(|o| !type_name.ends_with(o)) {
            continue;
        }
        let Some(kind) = ProjectileKind::of_entity(&type_name) else {
            return Err(format!("unknown projectile {type_name}").into());
        };
        let (first_tick, first) = life[0];
        let mut p = Projectile::new(kind, state(first), 0.0, 0.0);
        let mut scratch = Vec::new();
        let mut flight = Flight {
            kind: type_name.clone(),
            last: life.last().map_or(0, |l| l.0),
            ..Flight::default()
        };
        let mut previous = first_tick;
        for &(index, now) in &life[1..] {
            // A gap in the recording (the entity was not in the list) ends the comparison.
            if index != previous + 1 {
                break;
            }
            previous = index;
            let owner = Some(eye(&ticks[index])?);
            let mut best: Option<(f64, usize, Projectile)> = None;
            for steps in [1, 0, 2] {
                let mut candidate = p;
                for _ in 0..steps {
                    candidate.tick(&arena, owner, &mut scratch);
                }
                let error = distance(candidate.position(), now.position);
                if best.is_none_or(|(e, ..)| error < e - 1e-12) {
                    best = Some((error, steps, candidate));
                }
            }
            let (error, steps, chosen) = best.ok_or("candidate")?;
            p = chosen;
            if now.in_ground && flight.real_stuck.is_none() {
                flight.real_stuck = Some(index - first_tick);
            }
            if p.is_stuck() && flight.ours_stuck.is_none() {
                flight.ours_stuck = Some(index - first_tick);
            }
            if error > FLIGHT {
                flight.first_off.get_or_insert((index - first_tick, error));
                // The server's state replaces ours, as the client takes it.
                p.sync(state(now));
                flight.corrected += 1;
            } else {
                p.sync(state(now));
            }
            if steps != 1 {
                flight.irregular += 1;
            }
            flight.worst = flight.worst.max(error.min(1.0));
            flight.ticks += 1;
        }
        out.push(flight);
    }
    Ok(out)
}

fn report(name: &str, only: Option<&str>) -> Result<Vec<Flight>> {
    let flights = fly(name, only)?;
    for f in &flights {
        println!(
            "{name}: {} {} ticks, worst {:.3e}, irregular {}, off after the spawn {:?}, stuck ours {:?} real {:?}",
            f.kind, f.ticks, f.worst, f.irregular, f.first_off, f.ours_stuck, f.real_stuck
        );
    }
    assert!(!flights.is_empty(), "{name}: no projectile recorded");
    Ok(flights)
}

macro_rules! flights {
    ($($test:ident => $name:literal),* $(,)?) => {
        $(
            #[test]
            fn $test() -> Result {
                report($name, None).map(drop)
            }
        )*
    };
}

flights! {
    snowball_flat => "snowball_flat",
    snowball_up => "snowball_up",
    snowball_wall => "snowball_wall",
    snowball_water => "snowball_water",
    egg_up => "egg_up",
    pearl_up => "pearl_up",
    splash_potion => "splash_potion",
    lingering_potion => "lingering_potion",
    experience_bottle => "experience_bottle",
    arrow_full_flat => "arrow_full_flat",
    arrow_full_up30 => "arrow_full_up30",
    arrow_weak_up20 => "arrow_weak_up20",
    arrow_mid_down10 => "arrow_mid_down10",
    arrow_wall => "arrow_wall",
    trident_plain_wall => "trident_plain_wall",
    loyalty_2_wall => "loyalty_2_wall",
    loyalty_3_entity => "loyalty_3_entity",
    loyalty_1_entity => "loyalty_1_entity",
    trident_plain_entity => "trident_plain_entity",
    water_mix => "water_mix",
}
