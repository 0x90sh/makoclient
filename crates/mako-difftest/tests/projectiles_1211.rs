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
    Aabb, BlockKind, BlockPhysics, CollisionWorld, FluidState, Projectile, ProjectileKind,
    ServerState,
};
use mako_protocol::Packet;
use mako_protocol::v774::entities::clientbound::{
    MoveEntityPos, MoveEntityPosRot, SetEntityMotion, SpawnEntity, SyncEntityPosition,
};
use mako_world_v774::EntityStore;
use mako_world_v774::registry::holds_water;
use serde_json::Value;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const SET: &str = "1.21.11-projectiles";
const PLANT_SET: &str = "1.21.11-projectiles-plants";
const PLANTS: &[&str] = &["throw_kelp", "throw_wet", "under_kelp", "under_water"];

/// An arrow and a snowball in free fall that the server teleports three times, and two summoned
/// arrows whose turn has nothing to do with their flight.
const SYNC_SET: &str = "1.21.11-projectile-sync";
const VERBOSE: bool = false;
/// A flight between server corrections: the numbers are the client's own f64 values and the same
/// formulas, so only rounding can differ.
const FLIGHT: f64 = 1e-8;
/// A returning (no-clip) trident, as in `trident_1211`: the real entity also takes the server's
/// small corrections.
const RETURN: f64 = 2e-3;
/// The most the server's position sync moves a projectile in flight (its own run and the
/// client's differ by the client's quantised spawn velocity), outside a hit.
const SYNC: f64 = 2e-3;
/// The same when the projectile has just stuck in a block.
const STUCK_SYNC: f64 = 6e-2;
/// The most an arrow may be turned away from the real one, in degrees. Most are within 0.0001;
/// `arrow_full_up30` drifts by 0.0024 in 37 ticks.
const TURN: f32 = 5e-3;
/// Ticks after a hit during which the server moves the projectile by more.
const AFTER_HIT: usize = 3;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf()
}

fn trace(name: &str) -> Result<Vec<Value>> {
    let set = if PLANTS.contains(&name) {
        PLANT_SET
    } else if name.ends_with("_sync") {
        SYNC_SET
    } else {
        SET
    };
    let path = root().join("traces").join(set).join(format!("{name}.json"));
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

/// What fills a box of a scenario.
#[derive(Clone, Copy, PartialEq)]
enum Cell {
    Stone,
    Water,
    /// Holds water and lets everything through: kelp, a waterlogged light block.
    Wet,
    WetSlab,
}

impl Cell {
    fn of(state: &str) -> Result<Self> {
        let (name, props) = state.split_once('[').unwrap_or((state, ""));
        let props: Vec<(Box<str>, Box<str>)> = props
            .trim_end_matches(']')
            .split(',')
            .filter_map(|p| p.split_once('='))
            .map(|(k, v)| (k.into(), v.into()))
            .collect();
        let short = name.trim_start_matches("minecraft:");
        Ok(match (short, holds_water(short, &props)) {
            ("water", _) => Self::Water,
            ("kelp" | "kelp_plant" | "light", true) => Self::Wet,
            ("stone_slab", true) => Self::WetSlab,
            ("stone", _) => Self::Stone,
            _ => return Err(format!("unsupported block state {state}").into()),
        })
    }
}

/// The scenario's blocks.
struct Arena {
    boxes: Vec<([i32; 3], [i32; 3], Cell)>,
}

impl Arena {
    fn load(name: &str) -> Result<Self> {
        let dir = root().join("scenarios").join(match name {
            "water_mix" => "1.21.11-projectiles-water",
            _ if PLANTS.contains(&name) => PLANT_SET,
            _ if name.ends_with("_sync") => SYNC_SET,
            _ => SET,
        });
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
                let cell = Cell::of(b["state"].as_str().ok_or("state")?)?;
                boxes.push((get("from")?, get("to")?, cell));
            }
            return Ok(Self { boxes });
        }
        Err(format!("no scenario {name}").into())
    }

    /// Later boxes replace earlier ones, as the oracle places them.
    fn at(&self, x: i32, y: i32, z: i32) -> Option<Cell> {
        self.boxes
            .iter()
            .rev()
            .find(|(f, t, _)| {
                (f[0]..=t[0]).contains(&x)
                    && (f[1]..=t[1]).contains(&y)
                    && (f[2]..=t[2]).contains(&z)
            })
            .map(|b| b.2)
    }
}

impl CollisionWorld for Arena {
    fn block_physics(&self, x: i32, y: i32, z: i32) -> BlockPhysics {
        match self.at(x, y, z) {
            Some(Cell::Water) => BlockPhysics {
                kind: BlockKind::Water,
                ..BlockPhysics::SOLID
            },
            Some(Cell::Wet) => BlockPhysics {
                kind: BlockKind::Passable,
                ..BlockPhysics::AIR
            },
            Some(Cell::WetSlab) => BlockPhysics {
                kind: BlockKind::SlabBottom,
                ..BlockPhysics::SOLID
            },
            Some(Cell::Stone) => BlockPhysics::SOLID,
            None => BlockPhysics::AIR,
        }
    }

    fn block_boxes(&self, x: i32, y: i32, z: i32, out: &mut Vec<Aabb>) {
        if matches!(self.at(x, y, z), Some(Cell::Stone | Cell::WetSlab)) {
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

    /// Water the real server let spread: a source spreads over a solid floor, one level less deep
    /// per block, up to 7 blocks (`level` 1 to 7); the recorded potion, snowball and arrow were
    /// pushed by that flowing water where the pool meets the floor.
    fn fluid_state(&self, x: i32, y: i32, z: i32) -> FluidState {
        match self.at(x, y, z) {
            Some(Cell::Stone) => return FluidState::NONE,
            Some(_) => return FluidState::SOURCE,
            None => {}
        }
        if self.at(x, y - 1, z) != Some(Cell::Stone) {
            return FluidState::NONE;
        }
        let mut level = 8;
        for (f, t, cell) in &self.boxes {
            if *cell != Cell::Water || y < f[1] || y > t[1] {
                continue;
            }
            let out = |v: i32, lo: i32, hi: i32| (lo - v).max(v - hi).max(0);
            let distance = out(x, f[0], t[0]) + out(z, f[2], t[2]);
            level = level.min(distance);
        }
        if (1..=7).contains(&level) {
            FluidState::from_level(level as u8)
        } else {
            FluidState::NONE
        }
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
        loyalty: data["11"]
            .as_str()
            .and_then(|s| s.parse().ok())
            .unwrap_or(0),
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

type Life = (String, Vec<(usize, Seen)>);

/// One projectile's life in a recording: (tick index, what it looked like).
fn lives(ticks: &[Value]) -> Result<BTreeMap<i64, Life>> {
    let mut all: BTreeMap<i64, Life> = BTreeMap::new();
    for (i, tick) in ticks.iter().enumerate() {
        for p in tick["projectiles"].as_array().into_iter().flatten() {
            let id = p["id"].as_i64().ok_or("id")?;
            let kind = p["type"].as_str().ok_or("type")?.to_string();
            all.entry(id)
                .or_insert((kind, Vec::new()))
                .1
                .push((i, seen(p)?));
        }
    }
    Ok(all)
}

/// What a replay of one projectile measured.
#[derive(Debug, Default)]
struct Flight {
    kind: String,
    ticks: usize,
    /// Worst error on ticks the server sent nothing about the entity.
    worst_free: f64,
    /// Largest server position sync (our run against the position the server put it at), and the
    /// largest one not within [`AFTER_HIT`] ticks of a hit.
    worst_sync: f64,
    worst_sync_in_flight: f64,
    /// Worst error of a returning (no-clip) trident.
    worst_return: f64,
    /// Ticks where the entity stepped 0 or 2 times instead of once.
    irregular: usize,
    /// Ticks the server's position replaced ours.
    synced: Vec<usize>,
    /// First tick (relative to the spawn tick) we stopped or stuck on, and the real one.
    ours_stuck: Option<usize>,
    real_stuck: Option<usize>,
    /// Ticks over their tolerance: (tick, error, tolerance).
    failures: Vec<(usize, f64, f64)>,
}

/// Packets that tell the client where an entity is or that it was hit.
const CORRECTIONS: [&str; 3] = [
    "recv_move_entity",
    "recv_entity_position_sync",
    "recv_entity_velocity",
];
/// Packets of a hit or a removal: the server decides what happens to the projectile.
const EVENTS: [&str; 2] = ["recv_damage_event", "recv_remove_entities"];

fn fly(name: &str) -> Result<Vec<Flight>> {
    let ticks = trace(name)?;
    let arena = Arena::load(name)?;
    let mut out = Vec::new();
    for (_, (type_name, life)) in lives(&ticks)? {
        let Some(kind) = ProjectileKind::of_entity(&type_name) else {
            return Err(format!("unknown projectile {type_name}").into());
        };
        let (first_tick, first) = life[0];
        let mut p = Projectile::new(kind, state(first), 0.0, 0.0);
        let mut scratch = Vec::new();
        let mut flight = Flight {
            kind: type_name.clone(),
            ..Flight::default()
        };
        let mut previous = first_tick;
        let mut last = first;
        let mut hit_at: Option<usize> = None;
        for &(index, now) in &life[1..] {
            // A gap in the recording (the entity was not in the list) ends the comparison.
            if index != previous + 1 {
                break;
            }
            previous = index;
            let relative = index - first_tick;
            let owner = Some(eye(&ticks[index])?);
            let packets: Vec<&str> = ticks[index]["packets"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|p| p["type"].as_str())
                .collect();
            let corrected = packets.iter().any(|t| CORRECTIONS.contains(t));
            let hit_now = packets.iter().any(|t| EVENTS.contains(t));
            if hit_now {
                hit_at = Some(relative);
            }
            let flags_changed = now.in_ground != last.in_ground || now.no_clip != last.no_clip;
            // The return runs on the client from the flag; the real entity also takes the
            // server's small corrections during it, so it gets [`RETURN`].
            let returning = p.is_no_clip();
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
                flight.real_stuck = Some(relative);
            }
            if p.is_stuck() && flight.ours_stuck.is_none() {
                flight.ours_stuck = Some(relative);
            }
            if VERBOSE {
                println!(
                    "{name} {type_name} tick {relative}: error {error:.3e} steps {steps} packets {packets:?} stuck {} ours {:?} real {:?}",
                    p.is_stuck(),
                    p.position(),
                    now.position
                );
            }
            if (corrected || hit_now) && error > FLIGHT && !returning {
                // The server's position sync: the client's entity takes it exactly (the next
                // ticks must then follow the recording to 1e-8); how far it moved is measured.
                flight.worst_sync = flight.worst_sync.max(error);
                if hit_at.is_none_or(|h| relative > h + AFTER_HIT) {
                    flight.worst_sync_in_flight = flight.worst_sync_in_flight.max(error);
                    // Into the ground the server's stick position differs more (it is 0.05 on
                    // each axis of the motion from the hit, as ours, but from its own hit point).
                    let limit = if now.in_ground { STUCK_SYNC } else { SYNC };
                    if error > limit {
                        flight.failures.push((relative, error, limit));
                    }
                }
                flight.synced.push(relative);
                p.sync(state(now));
            } else {
                let tolerance = if returning { RETURN } else { FLIGHT };
                if error > tolerance {
                    flight.failures.push((relative, error, tolerance));
                } else if returning {
                    flight.worst_return = flight.worst_return.max(error);
                } else if !corrected {
                    flight.worst_free = flight.worst_free.max(error);
                }
                if flags_changed || steps == 0 || (corrected && returning) {
                    p.sync(state(now));
                }
            }
            if steps != 1 {
                flight.irregular += 1;
            }
            flight.ticks += 1;
            last = now;
        }
        out.push(flight);
    }
    Ok(out)
}

fn report(name: &str) -> Result<Vec<Flight>> {
    let flights = fly(name)?;
    for f in &flights {
        println!(
            "{name}: {} {} ticks, free {:.2e}, sync {:.2e} (in flight {:.2e}) at {:?}, return {:.2e}, irregular {}, stuck ours {:?} real {:?}, over tolerance {:?}",
            f.kind,
            f.ticks,
            f.worst_free,
            f.worst_sync,
            f.worst_sync_in_flight,
            f.synced,
            f.worst_return,
            f.irregular,
            f.ours_stuck,
            f.real_stuck,
            f.failures
        );
    }
    assert!(!flights.is_empty(), "{name}: no projectile recorded");
    for f in &flights {
        assert!(
            f.failures.is_empty(),
            "{name}: {} over tolerance: {:?}",
            f.kind,
            f.failures
        );
        assert!(
            f.irregular <= 2,
            "{name}: {} stepped irregularly {} times",
            f.kind,
            f.irregular
        );
        if let (Some(ours), Some(real)) = (f.ours_stuck, f.real_stuck) {
            assert_eq!(ours, real, "{name}: {} sticks on another tick", f.kind);
        }
        assert!(f.ticks > 0, "{name}: {} compared no tick", f.kind);
    }
    Ok(flights)
}

macro_rules! flights {
    ($($test:ident => $name:literal),* $(,)?) => {
        $(
            #[test]
            fn $test() -> Result {
                report($name).map(drop)
            }
        )*
    };
}

flights! {
    snowball_flat => "snowball_flat",
    snowball_up => "snowball_up",
    snowball_wall => "snowball_wall",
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
    throw_kelp => "throw_kelp",
    throw_wet => "throw_wet",
    under_kelp => "under_kelp",
    under_water => "under_water",
}

/// The packets of a recording through the client's entity store, as `Projectiles::advance` reads it:
/// the server's position and motion first, then the step of the same tick. Every tick from the
/// spawn on is within [`FLIGHT`] of the real client. Returns the ticks the server moved the
/// projectile while it flew.
fn server_moves(name: &str) -> Result<Vec<usize>> {
    let arena = Arena::load(name)?;
    let mut store = EntityStore::default();
    let mut flown: Option<Projectile> = None;
    let mut scratch = Vec::new();
    let mut moves = Vec::new();
    for (index, tick) in trace(name)?.iter().enumerate() {
        let mut moved = false;
        for packet in tick["packets"].as_array().into_iter().flatten() {
            let (Some(kind), Some(wire)) = (packet["type"].as_str(), packet["wire"].as_str())
            else {
                continue;
            };
            let body = hex_bytes(wire)?;
            let mut r = body.as_slice();
            match (kind, packet["class"].as_str().unwrap_or("")) {
                ("recv_add_entity", _) => store.spawn(&SpawnEntity::decode_body(&mut r)?),
                ("recv_move_entity", "Pos") => {
                    moved |= store.move_rel(&MoveEntityPos::decode_body(&mut r)?);
                }
                ("recv_move_entity", "PosRot") => {
                    moved |= store.move_rel_rot(&MoveEntityPosRot::decode_body(&mut r)?);
                }
                ("recv_entity_position_sync", _) => {
                    moved |= store.sync_position(&SyncEntityPosition::decode_body(&mut r)?);
                }
                ("recv_set_entity_motion", _) => {
                    store.set_velocity(&SetEntityMotion::decode_body(&mut r)?);
                }
                _ => {}
            }
        }
        let Some(real) = tick["projectiles"].as_array().and_then(|all| all.first()) else {
            continue;
        };
        let id = real["id"].as_i64().ok_or("id")? as i32;
        let entity = store.get(id).ok_or("no spawn packet")?;
        let server = ServerState {
            position: entity.position,
            velocity: entity.velocity,
            in_ground: false,
            no_clip: false,
            no_gravity: false,
            loyalty: 0,
        };
        let kind = real["type"].as_str().and_then(ProjectileKind::of_entity);
        let spawned = flown.is_none();
        let p = flown.get_or_insert(Projectile::new(kind.ok_or("type")?, server, 0.0, 0.0));
        p.sync(server);
        p.tick(&arena, None, &mut scratch);
        let real = seen(real)?;
        let error = distance(p.position(), real.position);
        assert!(error < FLIGHT, "{name} tick {index}: {error:e} blocks off");
        let error = distance(p.velocity(), real.velocity);
        assert!(error < FLIGHT, "{name} tick {index}: motion {error:e} off");
        if moved && !spawned {
            // Taking the position after the step would leave the entity right on it.
            assert!(distance(server.position, real.position) > 0.05);
            moves.push(index);
        }
    }
    Ok(moves)
}

#[test]
fn an_arrow_takes_the_servers_position_and_then_steps() -> Result {
    assert_eq!(server_moves("arrow_sync")?, [26, 46]);
    Ok(())
}

#[test]
fn a_snowball_takes_the_servers_position_and_then_steps() -> Result {
    assert_eq!(server_moves("snowball_sync")?, [15, 25, 36, 46]);
    Ok(())
}

/// The most degrees an arrow or a trident is turned away from the real one, and in how many ticks,
/// until it hits something that lives (the server throws it back then).
fn turns(name: &str) -> Result<(f32, usize)> {
    let arena = Arena::load(name)?;
    let mut store = EntityStore::default();
    let mut flown: BTreeMap<i32, (Projectile, u32)> = BTreeMap::new();
    let mut scratch = Vec::new();
    let (mut worst, mut compared) = (0.0f32, 0);
    for (index, tick) in trace(name)?.iter().enumerate() {
        for packet in tick["packets"].as_array().into_iter().flatten() {
            let (Some(kind), Some(wire)) = (packet["type"].as_str(), packet["wire"].as_str())
            else {
                continue;
            };
            let body = hex_bytes(wire)?;
            let mut r = body.as_slice();
            match (kind, packet["class"].as_str().unwrap_or("")) {
                ("recv_add_entity", _) => store.spawn(&SpawnEntity::decode_body(&mut r)?),
                ("recv_move_entity", "Pos") => {
                    store.move_rel(&MoveEntityPos::decode_body(&mut r)?);
                }
                ("recv_move_entity", "PosRot") => {
                    store.move_rel_rot(&MoveEntityPosRot::decode_body(&mut r)?);
                }
                ("recv_entity_position_sync", _) => {
                    store.sync_position(&SyncEntityPosition::decode_body(&mut r)?);
                }
                ("recv_set_entity_motion", _) => {
                    store.set_velocity(&SetEntityMotion::decode_body(&mut r)?);
                }
                _ => {}
            }
        }
        for real in tick["projectiles"].as_array().into_iter().flatten() {
            let kind = real["type"].as_str().and_then(ProjectileKind::of_entity);
            let kind = kind.ok_or("type")?;
            if kind.is_item() {
                continue;
            }
            let id = real["id"].as_i64().ok_or("id")? as i32;
            let entity = store.get(id).ok_or("no spawn packet")?;
            let now = seen(real)?;
            let server = ServerState {
                position: entity.position,
                velocity: entity.velocity,
                ..state(now)
            };
            let (p, places) = flown.entry(id).or_insert_with(|| {
                let p = Projectile::new(kind, server, entity.yaw, entity.pitch);
                (p, entity.places)
            });
            p.sync(ServerState {
                in_ground: false,
                ..server
            });
            if std::mem::replace(places, entity.places) != entity.places {
                p.turn(entity.yaw, entity.pitch);
            }
            p.tick(&arena, None, &mut scratch);
            let ours = p.sample(1.0);
            let wrap = |degrees: f32| (degrees + 540.0).rem_euclid(360.0) - 180.0;
            let off = wrap(ours.yaw - f32_bits(&real["yaw"])?)
                .abs()
                .max(wrap(ours.pitch - f32_bits(&real["pitch"])?).abs());
            if VERBOSE || off > TURN {
                println!("{name} {id} tick {index}: {off} degrees off");
            }
            worst = worst.max(off);
            compared += 1;
        }
    }
    Ok((worst, compared))
}

#[test]
fn arrows_and_tridents_turn_into_their_flight() -> Result {
    for (name, least) in [
        ("arrow_turn_sync", 100),
        ("arrow_sync", 40),
        ("arrow_full_flat", 5),
        ("arrow_full_up30", 30),
        ("arrow_mid_down10", 4),
        ("arrow_weak_up20", 14),
        ("trident_plain_wall", 8),
    ] {
        let (worst, ticks) = turns(name)?;
        println!("{name}: {ticks} ticks, at most {worst} degrees off");
        assert!(worst < TURN, "{name}: {worst} degrees off");
        assert!(ticks >= least, "{name}: only {ticks} ticks");
    }
    Ok(())
}

fn hex_bytes(hex: &str) -> Result<Vec<u8>> {
    (0..hex.len())
        .step_by(2)
        .map(|i| {
            let byte = hex.get(i..i + 2).ok_or("hex")?;
            Ok(u8::from_str_radix(byte, 16)?)
        })
        .collect()
}

/// The throw tick: `use` and `swing` in one tick for a thrown item, `use` alone for a bow or a
/// trident (their release is a `dig` packet later). The real client's own swing then counts
/// `swing_time` 1 to 5 with `anim` = swing_time / 6, which `v774_hand::Swing` reproduces when it
/// is triggered by the swing packet.
fn swing_of(name: &str, thrown_item: &str, swings: bool) -> Result {
    use mako_client_v774::v774_hand::{Blow, Swing};
    let ticks = trace(name)?;
    let mut used = None;
    for (i, tick) in ticks.iter().enumerate() {
        let packets: Vec<&str> = tick["packets"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|p| p["type"].as_str())
            .filter(|t| !t.starts_with("recv"))
            .collect();
        if packets.contains(&"use") {
            assert_eq!(packets.contains(&"swing"), swings, "{name}: {packets:?}");
            used = Some(i);
            break;
        }
    }
    let used = used.ok_or("no use packet")?;
    assert_eq!(
        mako_client_v774::v774_item_use::works_at_once(thrown_item),
        swings,
        "{thrown_item}"
    );
    if !swings {
        for tick in &ticks[used..used + 8] {
            assert_eq!(tick["own_swing"]["swinging"], false, "{name}");
        }
        return Ok(());
    }
    // The tick of the packet has swinging true and anim 0; then anim = k / 6 for k = 1 to 5, and
    // the swing is over after the sixth.
    let blow = Blow {
        ticks: 6,
        stabs: false,
    };
    let mut swing = Swing::default();
    swing.trigger(false, blow);
    swing.tick(|_| blow);
    for (k, tick) in ticks[used..used + 8].iter().enumerate() {
        let own = &tick["own_swing"];
        let anim = f32_bits(&own["anim"])?;
        // Where a tick has brought it is where the next one starts.
        swing.tick(|_| blow);
        let ours = swing.progress(false, 0.0);
        assert!(
            (anim - ours).abs() < 1e-6,
            "{name}: swing tick {k}: real {anim}, ours {ours}"
        );
        if k < 6 {
            assert_eq!(own["arm"], "MAIN_HAND", "{name}");
        }
    }
    Ok(())
}

macro_rules! swings {
    ($($test:ident => ($name:literal, $item:literal, $swings:literal)),* $(,)?) => {
        $(
            #[test]
            fn $test() -> Result {
                swing_of($name, $item, $swings)
            }
        )*
    };
}

swings! {
    a_snowball_swings => ("snowball_flat", "minecraft:snowball", true),
    an_egg_swings => ("egg_up", "minecraft:egg", true),
    a_pearl_swings => ("pearl_up", "minecraft:ender_pearl", true),
    a_splash_potion_swings => ("splash_potion", "minecraft:splash_potion", true),
    a_lingering_potion_swings => ("lingering_potion", "minecraft:lingering_potion", true),
    a_bottle_o_enchanting_swings => ("experience_bottle", "minecraft:experience_bottle", true),
    a_bow_does_not_swing => ("arrow_wall", "minecraft:bow", false),
    a_trident_does_not_swing => ("trident_plain_wall", "minecraft:trident", false),
}
