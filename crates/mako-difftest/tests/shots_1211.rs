//! Shot objects compared with the real 1.21.11 client's entities, tick by tick.
//!
//! `tools/oracle-1211` records every packet the client got and, after each tick, the place and the
//! angles of every entity (`remote_motion: true`) as raw bits. The packets go through our decoder
//! and entity store, our [`Shot`] runs the ticks between them, and both ends of every tick must be
//! where the real entity had them. The scenarios are in
//! `crates/mako-difftest/scenarios/1.21.11-shots-thrown-more` (`c_fly`, oracle run 51203850660),
//! `-line` (`a_rockets`, `b_water`, run 51205283107), `-edge` (`b_wall`, `c_water`, run
//! 51206407406), `-long` (run 52104676347, `b_wind_far` 52105841146), `-trails` (`a_power`, run
//! 52107260719) and `-bobber` (run 52107270373).

use std::collections::HashMap;
use std::error::Error;
use std::fs;
use std::path::Path;

use mako_physics_v774::bobber::{Bobber, FLOAT_SHARE, hooked, off_the_surface};
use mako_physics_v774::{
    Aabb, BlockKind, BlockPhysics, CollisionWorld, FluidState, Shot, ShotKind,
};
use mako_protocol::Packet;
use mako_protocol::v774::debug::clientbound::ProjectilePower;
use mako_protocol::v774::entities::clientbound as cb;
use mako_protocol::v774::metadata::clientbound::SetEntityData;
use mako_world_v774::EntityStore;
use serde_json::Value;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

/// The recorded numbers are the client's own, so only rounding may differ.
const PLACE: f64 = 1e-9;
const ANGLE: f32 = 2e-3;

#[derive(Clone, Copy, PartialEq)]
enum Cell {
    /// Stone or glass.
    Solid,
    /// Water with its level.
    Water(u8),
    Lava,
}

impl Cell {
    fn of(state: &str) -> Self {
        let level = |fluid: &str| {
            let level = fluid.trim_matches(['[', ']']).strip_prefix("level=");
            level.and_then(|level| level.parse().ok()).unwrap_or(0)
        };
        if let Some(water) = state.strip_prefix("minecraft:water") {
            Self::Water(level(water))
        } else if state == "minecraft:lava" {
            Self::Lava
        } else {
            Self::Solid
        }
    }
}

/// A scene's boxes of blocks; the last one that holds a cell counts.
struct Arena(Vec<([i32; 3], [i32; 3], Cell)>);

impl Arena {
    fn load(dir: &str, name: &str) -> Result<Self> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("scenarios")
            .join(dir)
            .join(format!("{name}.json"));
        let json: Value = serde_json::from_str(&fs::read_to_string(path)?)?;
        let corner = |v: &Value| [0, 1, 2].map(|i| v[i].as_i64().unwrap_or(0) as i32);
        let blocks = json["blocks"].as_array().ok_or("blocks")?;
        let mut boxes: Vec<_> = blocks
            .iter()
            .map(|b| {
                let cell = Cell::of(b["state"].as_str()?);
                Some((corner(&b["from"]), corner(&b["to"]), cell))
            })
            .collect::<Option<_>>()
            .ok_or("state")?;
        let events = json["events"].as_array().ok_or("events")?;
        let commands = events.iter().filter_map(|e| e["commands"].as_array());
        for command in commands.flatten().filter_map(Value::as_str) {
            if let Some(fill) = command.strip_prefix("fill ") {
                let at: Vec<i32> = fill.split(' ').map_while(|v| v.parse().ok()).collect();
                boxes.push((at[..3].try_into()?, at[3..6].try_into()?, Cell::Solid));
            }
        }
        Ok(Self(boxes))
    }

    /// What is in the cell, `None` for air.
    fn at(&self, cell: [i32; 3]) -> Option<Cell> {
        let holds = |from: &[i32; 3], to: &[i32; 3]| {
            (0..3).all(|axis| (from[axis]..=to[axis]).contains(&cell[axis]))
        };
        let found = self.0.iter().rev().find(|(from, to, _)| holds(from, to));
        found.map(|(.., cell)| *cell)
    }
}

impl CollisionWorld for Arena {
    fn lava_state(&self, x: i32, y: i32, z: i32) -> FluidState {
        match self.at([x, y, z]) {
            Some(Cell::Lava) => FluidState::SOURCE,
            _ => FluidState::NONE,
        }
    }

    fn is_loaded(&self, _: i32, _: i32) -> bool {
        true
    }

    fn block_physics(&self, x: i32, y: i32, z: i32) -> BlockPhysics {
        let kind = match self.at([x, y, z]) {
            Some(Cell::Water(_)) => BlockKind::Water,
            Some(Cell::Lava) => BlockKind::Lava,
            Some(Cell::Solid) => return BlockPhysics::SOLID,
            None => return BlockPhysics::AIR,
        };
        BlockPhysics {
            kind,
            ..BlockPhysics::AIR
        }
    }

    fn block_boxes(&self, x: i32, y: i32, z: i32, out: &mut Vec<Aabb>) {
        if self.at([x, y, z]) == Some(Cell::Solid) {
            mako_physics_v774::collision::push_block_boxes(BlockPhysics::SOLID, x, y, z, out);
        }
    }

    fn fluid_state(&self, x: i32, y: i32, z: i32) -> FluidState {
        match self.at([x, y, z]) {
            Some(Cell::Water(level)) => FluidState::from_level(level),
            Some(Cell::Lava | Cell::Solid) => FluidState::NONE,
            None => {
                // The channel of `c_flow`: its one source, at x 7, runs seven blocks to the west.
                let level = (1..=7).find(|level| {
                    self.0.iter().any(|(at, to, cell)| {
                        *cell == Cell::Water(0)
                            && at == to
                            && [at[0] - level, at[1], at[2]] == [x, y, z]
                    })
                });
                level.map_or(FluidState::NONE, |level| {
                    FluidState::from_level(level as u8)
                })
            }
        }
    }
}

fn double(v: &Value) -> Result<f64> {
    let bits = u64::from_str_radix(v.as_str().ok_or("hex")?, 16)?;
    Ok(f64::from_bits(bits))
}

fn float(v: &Value) -> Result<f32> {
    let bits = u32::from_str_radix(v.as_str().ok_or("hex")?, 16)?;
    Ok(f32::from_bits(bits))
}

fn decode<P: Packet>(wire: &[u8]) -> Result<P> {
    let mut body = wire;
    Ok(P::decode_body(&mut body)?)
}

fn bytes(wire: &str) -> Result<Vec<u8>> {
    Ok((0..wire.len() / 2)
        .map(|i| u8::from_str_radix(&wire[i * 2..i * 2 + 2], 16))
        .collect::<std::result::Result<_, _>>()?)
}

/// The power packet that came in one bundle with each motion packet, by the motion packet's bytes.
/// Only `a_power` recorded what is in the bundles (`received_wire`).
fn powers(trace: &Value) -> Result<HashMap<&str, ProjectilePower>> {
    let traffic = trace["traffic"].as_array().map_or(&[][..], Vec::as_slice);
    let mut out = HashMap::new();
    for pair in traffic.windows(2) {
        if pair[1]["name"] == "minecraft:projectile_power" {
            let motion = pair[0]["wire"].as_str().ok_or("motion")?;
            let power = pair[1]["wire"].as_str().ok_or("power")?;
            out.insert(motion, decode(&bytes(power)?)?);
        }
    }
    Ok(out)
}

fn receive(
    store: &mut EntityStore,
    packet: &Value,
    powers: &HashMap<&str, ProjectilePower>,
) -> Result {
    let Some(text) = packet["wire"].as_str() else {
        return Ok(());
    };
    let wire = bytes(text)?;
    match packet["class"].as_str().unwrap_or("") {
        "ClientboundAddEntityPacket" => store.spawn(&decode::<cb::SpawnEntity>(&wire)?),
        "ClientboundRemoveEntitiesPacket" => {
            store.remove(&decode::<cb::RemoveEntities>(&wire)?);
        }
        "Pos" => {
            store.move_rel(&decode::<cb::MoveEntityPos>(&wire)?);
        }
        "PosRot" => {
            store.move_rel_rot(&decode::<cb::MoveEntityPosRot>(&wire)?);
        }
        "Rot" => {
            store.rotate(&decode::<cb::MoveEntityRot>(&wire)?);
        }
        "ClientboundEntityPositionSyncPacket" => {
            store.sync_position(&decode::<cb::SyncEntityPosition>(&wire)?);
        }
        "ClientboundSetEntityMotionPacket" => {
            let motion = decode::<cb::SetEntityMotion>(&wire)?;
            store.set_velocity(&motion);
            // The scenes without the bundles summon what has the usual power.
            store.set_power(&powers.get(text).copied().unwrap_or(ProjectilePower {
                entity_id: motion.entity_id,
                power: 0.1,
            }));
        }
        "ClientboundSetEntityDataPacket" => {
            store.apply_metadata(&decode::<SetEntityData>(&wire)?);
        }
        _ => {}
    }
    Ok(())
}

/// The frames of a tick are drawn before it runs, after its packets: a frame without packets must show
/// each object where ours is at that age. Returns what does not fit.
fn misdrawn(tick: &Value, shots: &HashMap<i64, Shot>) -> Result<Vec<String>> {
    let mut wrong = Vec::new();
    if !tick["packets"].as_array().is_none_or(Vec::is_empty) {
        return Ok(wrong);
    }
    for drawn in tick["draws"].as_array().into_iter().flatten() {
        let Some(shot) = drawn["id"].as_i64().and_then(|id| shots.get(&id)) else {
            continue;
        };
        let age = drawn["age"].as_f64().ok_or("age")?;
        // Ages are written with two decimals, so 14.997 is 15.
        let part = age - f64::from(shot.sample(0.0).age);
        let pose = shot.sample(part as f32);
        let off = (0..3)
            .map(|i| (pose.position[i] - drawn["position"][i].as_f64().unwrap_or(f64::NAN)).abs())
            .fold(0.0, f64::max);
        if !(0.0..=1.0).contains(&part) || off.is_nan() || off > 0.02 {
            wrong.push(format!(
                "{} {}: drawn at age {age}, ours {}, {off} blocks off",
                tick["tick"], drawn["type"], pose.age
            ));
        }
    }
    Ok(wrong)
}

/// Replays a scene and returns how many ticks of each kind were compared.
fn replay(dir: &str, name: &str) -> Result<HashMap<String, usize>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("traces/1.21.11-shots-thrown")
        .join(format!("{name}.json"));
    let trace: Value = serde_json::from_str(&fs::read_to_string(path)?)?;
    let arena = Arena::load(dir, name)?;
    let powers = powers(&trace)?;
    let mut store = EntityStore::new();
    let mut shots: HashMap<i64, Shot> = HashMap::new();
    let mut scratch = Vec::new();
    let mut compared = HashMap::new();
    let mut wrong = Vec::new();
    for tick in trace["ticks"].as_array().ok_or("ticks")? {
        wrong.append(&mut misdrawn(tick, &shots)?);
        for packet in tick["packets"].as_array().into_iter().flatten() {
            receive(&mut store, packet, &powers)?;
        }
        let seen = tick["remote"].as_array().map_or(&[][..], Vec::as_slice);
        shots.retain(|id, _| seen.iter().any(|e| e["id"].as_i64() == Some(*id)));
        for entity in seen {
            let kind = entity["type"].as_str().ok_or("type")?;
            let Some(shot_kind) = ShotKind::of_entity(kind) else {
                continue;
            };
            let id = entity["id"].as_i64().ok_or("id")?;
            let Some(known) = store.get(i32::try_from(id)?) else {
                wrong.push(format!("{} {kind}: no spawn packet", tick["tick"]));
                continue;
            };
            let shot = shots
                .entry(id)
                .or_insert_with(|| Shot::new(shot_kind, known));
            shot.tick(known, &arena, &mut scratch);
            let (from, to) = (shot.sample(0.0), shot.sample(1.0));
            let mut off = 0.0f64;
            for (ours, keys) in [(from, ["xo", "yo", "zo"]), (to, ["x", "y", "z"])] {
                for (ours, key) in ours.position.into_iter().zip(keys) {
                    off = off.max((ours - double(&entity[key])?).abs());
                }
            }
            let mut turned = 0.0f32;
            for (ours, key) in [
                (from.yaw, "yaw_o"),
                (from.pitch, "pitch_o"),
                (to.yaw, "yaw"),
                (to.pitch, "pitch"),
            ] {
                let gap = (ours - float(&entity[key])?).rem_euclid(360.0);
                turned = turned.max(gap.min(360.0 - gap));
            }
            if off > PLACE || turned > ANGLE {
                wrong.push(format!(
                    "{} {kind}: {off:e} blocks, {turned} degrees",
                    tick["tick"]
                ));
            }
            *compared.entry(kind.to_string()).or_insert(0) += 1;
        }
    }
    assert!(wrong.is_empty(), "{name}\n{}", wrong.join("\n"));
    Ok(compared)
}

#[test]
fn every_object_flies_like_the_real_one() -> Result {
    let compared = replay("1.21.11-shots-thrown-more", "c_fly")?;
    for (kind, ticks) in [
        ("wither_skull", 44),
        ("fireball", 22),
        ("small_fireball", 22),
        ("dragon_fireball", 22),
        ("wind_charge", 22),
        ("breeze_wind_charge", 22),
        ("llama_spit", 13),
        ("shulker_bullet", 13),
        ("eye_of_ender", 22),
    ] {
        let kind = format!("minecraft:{kind}");
        assert_eq!(compared.get(&kind), Some(&ticks), "{kind}");
    }
    Ok(())
}

/// A fireball of power 0.25, a skull of 0.02 and wind charges of 0.1 and none: the client pushes with
/// its own power until the server names one.
#[test]
fn the_server_names_the_power() -> Result {
    let compared = replay("1.21.11-shots-thrown-trails", "a_power")?;
    assert_eq!(compared.get("minecraft:fireball"), Some(&52));
    let trace = fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("traces/1.21.11-shots-thrown/a_power.json"),
    )?;
    let trace: Value = serde_json::from_str(&trace)?;
    assert!(powers(&trace)?.values().any(|p| p.power == 0.25));
    Ok(())
}

/// A thrown wind charge gets no power, and the server's position syncs leave its speed as it was.
#[test]
fn a_thrown_wind_charge_keeps_its_speed() -> Result {
    let compared = replay("1.21.11-shots-thrown-long", "b_wind_far")?;
    assert!(compared["minecraft:wind_charge"] > 30, "{compared:?}");
    Ok(())
}

#[test]
fn rockets_climb_or_go_straight() -> Result {
    let compared = replay("1.21.11-shots-thrown-line", "a_rockets")?;
    assert_eq!(compared.get("minecraft:firework_rocket"), Some(&52));
    replay("1.21.11-shots-thrown-long", "b_rocket_placed")?;
    Ok(())
}

#[test]
fn water_slows_what_pushes_itself() -> Result {
    replay("1.21.11-shots-thrown-line", "b_water")?;
    replay("1.21.11-shots-thrown-edge", "c_water")?;
    replay("1.21.11-shots-thrown-long", "c_flow")?;
    Ok(())
}

#[test]
fn a_wall_stops_a_rocket_and_not_an_eye() -> Result {
    replay("1.21.11-shots-thrown-edge", "b_wall")?;
    replay("1.21.11-shots-thrown-long", "d_hits")?;
    Ok(())
}

/// Where our bobber and the real one are on a tick, and whether ours has met water.
struct Afloat {
    ours: [f64; 3],
    real: [f64; 3],
    landed: bool,
}

/// Our bobber next to the real one on each tick. `seed` changes only the random push in water.
fn bobbers(dir: &str, name: &str, seed: i32) -> Result<Vec<Afloat>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("traces/1.21.11-shots-thrown")
        .join(format!("{name}.json"));
    let trace: Value = serde_json::from_str(&fs::read_to_string(path)?)?;
    let arena = Arena::load(dir, name)?;
    let mut store = EntityStore::new();
    let mut bobbers: HashMap<i64, (Bobber, bool)> = HashMap::new();
    let mut scratch = Vec::new();
    let mut ticks = Vec::new();
    for tick in trace["ticks"].as_array().ok_or("ticks")? {
        for packet in tick["packets"].as_array().into_iter().flatten() {
            receive(&mut store, packet, &HashMap::new())?;
        }
        for seen in tick["remote"].as_array().into_iter().flatten() {
            if seen["type"] != "minecraft:fishing_bobber" {
                continue;
            }
            let id = seen["id"].as_i64().ok_or("id")?;
            let known = store.get(i32::try_from(id)?).ok_or("no spawn packet")?;
            if hooked(known).is_some() {
                continue;
            }
            let (bobber, landed) = bobbers.entry(id).or_insert_with(|| {
                let mut other = known.clone();
                other.id += seed;
                (Bobber::new(&other), false)
            });
            bobber.tick(known, &arena, &mut scratch);
            let ours = bobber.position();
            let cell = arena.at(ours.map(|v| v.floor() as i32));
            *landed |= matches!(cell, Some(Cell::Water(_)));
            ticks.push(Afloat {
                ours,
                real: [
                    double(&seen["x"])?,
                    double(&seen["y"])?,
                    double(&seen["z"])?,
                ],
                landed: *landed,
            });
        }
    }
    Ok(ticks)
}

/// The surface of the water in the scenes with a bobber.
const SURFACE: f64 = 3.0 + 8.0 / 9.0;

/// Where the real bobber is in water, each with the ticks since the server last moved it.
fn afloat(name: &str) -> Result<Vec<([f64; 3], u32)>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("traces/1.21.11-shots-thrown")
        .join(format!("{name}.json"));
    let trace: Value = serde_json::from_str(&fs::read_to_string(path)?)?;
    let (mut places, mut since) = (Vec::new(), 0);
    for tick in trace["ticks"].as_array().ok_or("ticks")? {
        let mut packets = tick["packets"].as_array().into_iter().flatten();
        let moved = packets.any(|packet| {
            matches!(
                packet["type"].as_str(),
                Some("recv_move_entity" | "recv_set_entity_motion" | "recv_entity_position_sync")
            )
        });
        since = if moved { 0 } else { since + 1 };
        let mut near = tick["remote"].as_array().into_iter().flatten();
        if let Some(seen) = near.find(|seen| seen["type"] == "minecraft:fishing_bobber") {
            let place = [
                double(&seen["x"])?,
                double(&seen["y"])?,
                double(&seen["z"])?,
            ];
            if place[1] < 3.99 {
                places.push((place, since));
            }
        }
    }
    Ok(places)
}

/// What each tick takes from the speed of a floating bobber, as a share of the way it is off the
/// surface. Only ticks in which the server's place no longer pulls, nor in the one before.
fn shares(places: &[([f64; 3], u32)]) -> Vec<f64> {
    let free = places.windows(3).skip(2).filter(|w| w[2].1 == 4);
    free.map(|w| {
        let [before, last, now] = [w[0].0[1], w[1].0[1], w[2].0[1]];
        let speed = (last - before) * 0.92;
        let taken = speed - (now - last);
        taken / off_the_surface(last + speed - SURFACE)
    })
    .collect()
}

/// The mean of the values and how far they spread around it.
fn spread(values: &[f64]) -> (f64, f64) {
    let count = values.len() as f64;
    let mean = values.iter().sum::<f64>() / count;
    let square = values.iter().map(|v| (v - mean) * (v - mean)).sum::<f64>();
    (mean, (square / count).sqrt())
}

/// The scenes in which a bobber floats for long, with the folder of their blocks.
const LONG_AFLOAT: [(&str, &str); 3] = [
    ("1.21.11-shots-thrown-bobber", "d_water"),
    ("1.21.11-shots-thrown-line", "f_bot_main"),
    ("1.21.11-shots-thrown-window", "d_third"),
];

/// The push of a floating bobber is random, so not one tick can be the same. But each of the real
/// ones is one that ours can draw, and they reach from nothing to the most.
#[test]
fn a_floating_bobber_is_pushed_as_hard_as_the_real_one() -> Result {
    let mut real = Vec::new();
    for (_, name) in LONG_AFLOAT {
        real.extend(shares(&afloat(name)?));
    }
    assert!(real.len() >= 70, "{}", real.len());
    assert!(
        real.iter().all(|s| (0.0..=FLOAT_SHARE).contains(s)),
        "{real:?}"
    );
    let most = real.iter().copied().fold(0.0, f64::max);
    let least = real.iter().copied().fold(1.0, f64::min);
    assert!(least < 0.01 && most > 0.19, "{least} {most}");
    Ok(())
}

/// With the same packets ours goes up and down as far as the real one, and is no further from it
/// than from itself with other random pushes.
#[test]
fn a_floating_bobber_goes_up_and_down_as_far_as_the_real_one() -> Result {
    const SEEDS: i32 = 40;
    for (dir, name) in LONG_AFLOAT {
        let runs = (0..SEEDS)
            .map(|seed| bobbers(dir, name, seed))
            .collect::<Result<Vec<_>>>()?;
        let floats = runs[0].iter().position(|at| at.landed).ok_or("no water")? + 25;
        let wide = |heights: Vec<f64>| spread(&heights).1;
        let real = wide(runs[0][floats..].iter().map(|at| at.real[1]).collect());
        let mut ours: Vec<f64> = runs
            .iter()
            .map(|run| wide(run[floats..].iter().map(|at| at.ours[1]).collect()))
            .collect();
        ours.sort_by(f64::total_cmp);
        let (least, most) = (ours[0], ours[ours.len() - 1]);
        assert!(
            (least..=most).contains(&real),
            "{name}: {real} and ours {least} to {most}"
        );
        let (mut from_real, mut from_ours) = (0.0, 0.0);
        for pair in runs.windows(2) {
            for (a, b) in pair[0][floats..].iter().zip(&pair[1][floats..]) {
                from_real += (a.ours[1] - a.real[1]).abs();
                from_ours += (a.ours[1] - b.ours[1]).abs();
            }
        }
        assert!(
            from_real < from_ours * 1.3,
            "{name}: {from_real} from the real one, {from_ours} from itself"
        );
    }
    Ok(())
}

/// Flowing water pushes a floating bobber while its lower side is a thousandth of a block below the
/// surface of a cell it touches: in the ticks without a server place, the real one gets 0.0126 more
/// or nothing (0.0002 and 0.0008 below, two ticks get nothing). The stone at the end stops it.
#[test]
fn flowing_water_pushes_what_is_below_its_surface() -> Result {
    let (mut pushed, mut left) = (0, 0);
    for (name, along) in [("g_flow_side", 0), ("g_flow_away", 2)] {
        let arena = Arena::load("1.21.11-shots-thrown-flow", name)?;
        for w in afloat(name)?.windows(3).skip(2).filter(|w| w[2].1 == 4) {
            let [before, last, now] = [w[0].0, w[1].0, w[2].0];
            let reach = |v: f64| [v - 0.124, v + 0.124].map(|v| v.floor() as i32);
            let deep = reach(last[0]).into_iter().any(|x| {
                reach(last[2]).into_iter().any(|z| {
                    let Some(Cell::Water(level)) = arena.at([x, 3, z]) else {
                        return false;
                    };
                    last[1] + 0.001 < 3.0 + (8.0 - f64::from(level)) / 9.0
                })
            });
            if now[along] == last[along] {
                continue;
            }
            let kept = (last[along] - before[along]) * 0.92 * 0.9;
            let more = now[along] - last[along] - kept;
            let real = if deep { 0.014 * 0.9 } else { 0.0 };
            assert!(
                (more - real).abs() < 1e-6,
                "{name}: {more}, {real}, {last:?}"
            );
            if deep { pushed += 1 } else { left += 1 }
        }
    }
    assert!(pushed >= 10 && left >= 3, "{pushed} pushed, {left} not");
    Ok(())
}

/// With the same packets the water takes ours along as far as the real one, which is no further from
/// ours than ours from itself with other random ups and downs.
#[test]
fn flowing_water_takes_a_bobber_along() -> Result {
    const SEEDS: i32 = 40;
    for (name, along) in [("g_flow_side", 0), ("g_flow_away", 2)] {
        let runs = (0..SEEDS)
            .map(|seed| bobbers("1.21.11-shots-thrown-flow", name, seed))
            .collect::<Result<Vec<_>>>()?;
        let across = 2 - along;
        let (mut from_real, mut from_ours) = (0.0, 0.0);
        for pair in runs.windows(2) {
            for (a, b) in pair[0].iter().zip(&pair[1]) {
                from_real += (a.ours[along] - a.real[along]).abs();
                from_ours += (a.ours[along] - b.ours[along]).abs();
                let gap = (a.ours[across] - a.real[across]).abs();
                assert!(gap < PLACE, "{name}: {gap} across");
            }
        }
        assert!(
            from_real < from_ours * 1.3,
            "{name}: {from_real} from the real one, {from_ours} from itself"
        );
    }
    Ok(())
}

/// In water the push is random and only up and down (see above), all else is the same.
#[test]
fn a_bobber_flies_and_drifts_like_the_real_one() -> Result {
    let scenes = ["b_floor", "c_wall", "d_water"].map(|name| ("1.21.11-shots-thrown-bobber", name));
    for (dir, name) in scenes
        .into_iter()
        .chain([("1.21.11-shots-thrown-flow", "g_lava")])
    {
        let ticks = bobbers(dir, name, 0)?;
        let gaps = |at: &Afloat| [0, 1, 2].map(|axis| (at.ours[axis] - at.real[axis]).abs());
        let air = ticks.iter().filter(|at| !at.landed);
        assert!(air.clone().count() >= 4, "{name}");
        for at in air {
            assert!(
                gaps(at).iter().all(|gap| *gap < PLACE),
                "{name}: {:?}",
                gaps(at)
            );
        }
        for at in ticks.iter().filter(|at| at.landed) {
            let [x, y, z] = gaps(at);
            assert!(x < PLACE && z < PLACE, "{name}: {x} {z}");
            assert!(y < 0.2, "{name}: {y}");
        }
    }
    Ok(())
}
