//! Sounds of the 1.21.11 client checked against what the real client played in the "Oracle traces"
//! workflow (`scenarios/1.21.11-sound`): the sound group of every block, and the sounds the player
//! makes by walking, jumping, landing and swimming.

use std::error::Error;
use std::fs;
use std::path::Path;

use mako_world_v774::block_sounds::group_of_name;
use serde_json::Value;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

const SET: &str = "1.21.11-sound";

fn read(name: &str) -> Result<Value> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("traces")
        .join(SET)
        .join(name);
    Ok(serde_json::from_str(&fs::read_to_string(path)?)?)
}

fn hex32(v: &Value) -> Result<f32> {
    Ok(f32::from_bits(u32::from_str_radix(
        v.as_str().ok_or("expected hex")?,
        16,
    )?))
}

fn short(id: &Value) -> Result<&str> {
    let id = id.as_str().ok_or("sound id")?;
    Ok(id.strip_prefix("minecraft:").unwrap_or(id))
}

/// Every block of the real game: the volume, pitch and the break, step, place, hit and fall events
/// of its sound group.
#[test]
fn every_block_sound_group_matches_vanilla_1_21_11() -> Result<()> {
    let table = read("block-sounds.json")?;
    let blocks = table.as_object().ok_or("block table")?;
    assert!(blocks.len() > 1000, "{} blocks", blocks.len());
    let mut missing = Vec::new();
    for (name, groups) in blocks {
        let short_name = name.strip_prefix("minecraft:").unwrap_or(name);
        let groups = groups.as_array().ok_or("groups")?;
        let Some(ours) = group_of_name(short_name) else {
            missing.push(short_name.to_string());
            continue;
        };
        let matches = groups.iter().any(|g| {
            let events = ["break", "step", "place", "hit", "fall"]
                .map(|key| short(&g[key]).unwrap_or("?").to_string());
            // Vanilla names the missing events of a silent group `intentionally_empty`.
            let events = events.map(|e| {
                if e == "intentionally_empty" {
                    String::new()
                } else {
                    e
                }
            });
            hex32(&g["volume"]).ok() == Some(ours.volume)
                && hex32(&g["pitch"]).ok() == Some(ours.pitch)
                && events
                    .iter()
                    .zip(ours.events.iter())
                    .all(|(theirs, ours)| theirs == ours)
        });
        assert!(
            matches,
            "{short_name}: ours {ours:?} is none of the vanilla groups {groups:?}"
        );
    }
    assert!(
        missing.is_empty(),
        "blocks without a sound group: {missing:?}"
    );
    Ok(())
}

fn bits64(v: &Value) -> Result<f64> {
    Ok(f64::from_bits(u64::from_str_radix(
        v.as_str().ok_or("expected hex")?,
        16,
    )?))
}

/// The blocks a scenario builds, looked up by position; later boxes replace earlier ones.
struct Stage {
    boxes: Vec<([i32; 3], [i32; 3], String)>,
}

impl Stage {
    fn load(name: &str) -> Result<(Self, Value)> {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("scenarios")
            .join(SET);
        let mut found = None;
        for entry in fs::read_dir(dir)? {
            let path = entry?.path();
            let scenario: Value = serde_json::from_str(&fs::read_to_string(&path)?)?;
            if scenario["name"].as_str() == Some(name) {
                found = Some(scenario);
            }
        }
        let scenario = found.ok_or_else(|| format!("no scenario {name}"))?;
        let int3 = |v: &Value| -> Result<[i32; 3]> {
            let a = v.as_array().ok_or("box corner")?;
            let n = |i: usize| -> Result<i32> {
                Ok(i32::try_from(a[i].as_i64().ok_or("coordinate")?)?)
            };
            Ok([n(0)?, n(1)?, n(2)?])
        };
        let mut boxes = Vec::new();
        for b in scenario["blocks"].as_array().ok_or("blocks")? {
            let state = b["state"].as_str().ok_or("state")?;
            let state = state.strip_prefix("minecraft:").unwrap_or(state);
            let block = state.split('[').next().unwrap_or(state).to_string();
            boxes.push((int3(&b["from"])?, int3(&b["to"])?, block));
        }
        Ok((Self { boxes }, scenario))
    }

    fn block(&self, x: i32, y: i32, z: i32) -> Option<&str> {
        self.boxes
            .iter()
            .rev()
            .find(|(from, to, _)| {
                (from[0]..=to[0]).contains(&x)
                    && (from[1]..=to[1]).contains(&y)
                    && (from[2]..=to[2]).contains(&z)
            })
            .map(|(_, _, name)| name.as_str())
    }
}

/// One sound as the real client started it: event, mixer source, volume and pitch.
#[derive(Debug, Clone, PartialEq)]
struct Heard {
    tick: usize,
    event: String,
    source: String,
    volume: f32,
    pitch: Option<f32>,
    at: [f64; 3],
}

fn heard(trace: &Value) -> Result<Vec<Heard>> {
    let mut out = Vec::new();
    for (i, tick) in trace["ticks"].as_array().ok_or("ticks")?.iter().enumerate() {
        for s in tick["sounds"].as_array().into_iter().flatten() {
            let event = short(&s["id"])?.to_string();
            if event.starts_with("ui.") {
                continue;
            }
            out.push(Heard {
                tick: i,
                event,
                source: s["source"].as_str().ok_or("source")?.to_string(),
                volume: hex32(&s["volume"])?,
                pitch: Some(hex32(&s["pitch"])?),
                at: [bits64(&s["x"])?, bits64(&s["y"])?, bits64(&s["z"])?],
            });
        }
    }
    Ok(out)
}

use mako_client_v774::v774_motion_sounds::{
    Chime, Motion, MotionKind, StepTracker, fall_event, feet_probe,
};
use mako_physics_v774::{Aabb, BlockPhysics, CollisionWorld};
use mako_world_v774::block_sounds::{self, BlockSound};

/// How tall the collision box of a block of the stage is.
fn height(name: &str) -> f64 {
    match name {
        "soul_sand" | "mud" => 0.875,
        "honey_block" => 0.9375,
        "white_carpet" | "red_carpet" | "moss_carpet" => 0.0625,
        "snow" | "water" => 0.0, // neither stops the feet
        _ => 1.0,
    }
}

impl CollisionWorld for Stage {
    fn block_physics(&self, _x: i32, _y: i32, _z: i32) -> BlockPhysics {
        BlockPhysics::AIR
    }

    fn block_boxes(&self, x: i32, y: i32, z: i32, out: &mut Vec<Aabb>) {
        if let Some(name) = self.block(x, y, z) {
            let top = height(name);
            if top > 0.0 {
                out.push(Aabb::new(
                    f64::from(x),
                    f64::from(y),
                    f64::from(z),
                    f64::from(x) + 1.0,
                    f64::from(y) + top,
                    f64::from(z) + 1.0,
                ));
            }
        }
    }

    fn is_loaded(&self, _chunk_x: i32, _chunk_z: i32) -> bool {
        true
    }
}

fn feet_block(stage: &Stage, at: [f64; 3]) -> Option<([i32; 3], &str)> {
    let x = at[0].floor() as i32;
    let z = at[2].floor() as i32;
    let y = (at[1] - 0.2).floor() as i32;
    [y, y - 1]
        .into_iter()
        .find_map(|y| stage.block(x, y, z).map(|name| ([x, y, z], name)))
}

fn expected_step(stage: &Stage, at: [f64; 3]) -> Vec<BlockSound> {
    let Some((pos, name)) = feet_block(stage, at) else {
        return Vec::new();
    };
    let below = block_sounds::group_of_name(name).map(|group| (name, group));
    let upper = stage
        .block(pos[0], pos[1] + 1, pos[2])
        .and_then(|name| block_sounds::group_of_name(name).map(|group| (name, group)));
    block_sounds::step_sounds(below, upper)
        .sounds
        .into_iter()
        .flatten()
        .collect()
}

fn pos_of(tick: &Value) -> Result<[f64; 3]> {
    Ok([
        bits64(&tick["x"])?,
        bits64(&tick["y"])?,
        bits64(&tick["z"])?,
    ])
}

/// What our step tracker makes of the real client's movement, as the sounds it would play.
fn ours(trace: &Value, stage: &Stage, phase: f64) -> Result<Vec<Heard>> {
    let ticks = trace["ticks"].as_array().ok_or("ticks")?;
    let mut tracker = StepTracker::with_phase(phase);
    let mut chime = Chime::default();
    let mut previous = pos_of(&ticks[0])?;
    let mut out = Vec::new();
    let mut kinds = Vec::new();
    // The first recorded tick tells whether the player starts in the water.
    {
        let first = pos_of(&ticks[0])?;
        let (bx, bz) = (first[0].floor() as i32, first[2].floor() as i32);
        let start = Motion {
            in_water: (0..=2).any(|up| {
                let cell = first[1].floor() as i32 + up;
                stage.block(bx, cell, bz) == Some("water")
                    && first[1] < f64::from(cell) + 0.8889
                    && first[1] + 1.8 > f64::from(cell)
            }),
            on_ground: ticks[0]["on_ground"].as_bool().unwrap_or(true),
            ..Motion::default()
        };
        tracker.tick(&start, &mut kinds);
        kinds.clear();
    }
    for (i, tick) in ticks.iter().enumerate().skip(1) {
        let position = pos_of(tick)?;
        let (bx, bz) = (position[0].floor() as i32, position[2].floor() as i32);
        let support_air = stage
            .block(bx, (position[1] - 1e-5).floor() as i32, bz)
            .is_none();
        let motion = Motion {
            moved: [0, 1, 2].map(|axis| position[axis] - previous[axis]),
            // The velocity the move used is the distance it covered.
            velocity: [0, 1, 2].map(|axis| position[axis] - previous[axis]),
            on_ground: tick["on_ground"].as_bool().ok_or("on_ground")?,
            sneaking: tick["sneaking"].as_bool().ok_or("sneaking")?,
            swimming: tick["pose"].as_str() == Some("SWIMMING"),
            in_water: (0..=2).any(|up| {
                let cell = position[1].floor() as i32 + up;
                stage.block(bx, cell, bz) == Some("water")
                    && position[1] < f64::from(cell) + 0.8889
                    && position[1] + 1.8 > f64::from(cell)
            }),
            support_air,
            ..Motion::default()
        };
        kinds.clear();
        tracker.tick(&motion, &mut kinds);
        for kind in &kinds {
            let mut push = |event: &str, volume: f32, pitch: Option<f32>| {
                out.push(Heard {
                    tick: i,
                    event: event.to_string(),
                    source: "player".into(),
                    volume,
                    pitch,
                    at: [0.0; 3],
                });
            };
            match *kind {
                MotionKind::Swim { volume } => push("entity.player.swim", volume, None),
                MotionKind::WaterStep { volume } => {
                    push("entity.player.swim", volume, None);
                    let probe = feet_probe(stage, position, previous);
                    if let Some((_, name)) = feet_block(stage, probe)
                        && let Some(sound) = block_sounds::group_of_name(name)
                            .and_then(|group| group.sound(block_sounds::Role::Muffled))
                    {
                        push(sound.event, sound.volume, Some(sound.pitch));
                    }
                }
                MotionKind::Splash { volume } => push(
                    if volume < 0.25 {
                        "entity.player.splash"
                    } else {
                        "entity.player.splash.high_speed"
                    },
                    volume,
                    None,
                ),
                _ => {}
            }
            if *kind == MotionKind::Step {
                let probe = feet_probe(stage, position, previous);
                for sound in expected_step(stage, probe) {
                    out.push(Heard {
                        tick: i,
                        event: sound.event.to_string(),
                        source: "player".into(),
                        volume: sound.volume,
                        pitch: Some(sound.pitch),
                        at: [0.0; 3],
                    });
                }
                if let Some((_, name)) = feet_block(stage, probe)
                    && block_sounds::is_crystal(name)
                    && let Some((volume, _)) = chime.due(i as u64, 0.5)
                {
                    out.push(Heard {
                        tick: i,
                        event: "block.amethyst_block.chime".into(),
                        source: "player".into(),
                        volume,
                        pitch: None,
                        at: [0.0; 3],
                    });
                }
            }
        }
        previous = position;
    }
    Ok(out)
}

fn same(a: &Heard, b: &Heard) -> bool {
    // The chime builds up over everything the player walked on before the recording.
    let chime = a.event.ends_with(".chime") && b.event.ends_with(".chime");
    a.tick == b.tick
        && a.event == b.event
        && a.source == b.source
        && (chime || (a.volume - b.volume).abs() < 1e-5)
        && match (a.pitch, b.pitch) {
            (Some(x), Some(y)) => (x - y).abs() < 1e-5,
            _ => true,
        }
}

fn line(sounds: &[Heard]) -> String {
    sounds
        .iter()
        .map(|s| format!("{}:{}:{:.3}", s.tick, s.event, s.volume))
        .collect::<Vec<_>>()
        .join(" ")
}

/// A description of the first difference between two sound lists, `None` when they match.
fn difference(name: &str, vanilla: &[Heard], ours: &[Heard]) -> Option<(usize, String)> {
    let at = vanilla
        .iter()
        .zip(ours)
        .position(|(a, b)| !same(a, b))
        .or_else(|| (vanilla.len() != ours.len()).then_some(vanilla.len().min(ours.len())))?;
    let from = at.saturating_sub(2);
    Some((
        at,
        format!(
            "{name}: the sounds differ at number {at} ({} real, {} ours)\n  real: {}\n  ours: {}",
            vanilla.len(),
            ours.len(),
            line(&vanilla[from.min(vanilla.len())..vanilla.len().min(at + 3)]),
            line(&ours[from.min(ours.len())..ours.len().min(at + 3)])
        ),
    ))
}

/// The footsteps of the player over many kinds of floor: which tick each one lands on, its sound
/// event, volume and pitch, sprinting and walking, the muffled step on top of a carpet and the
/// chime of amethyst.
#[test]
fn footsteps_match_vanilla_1_21_11() -> Result<()> {
    let mut failures = Vec::new();
    for name in [
        "walk_materials",
        "walk_slow",
        "walk_more",
        "walk_covered",
        "sneak_walk",
        "jump_stone",
        "swim_pool",
        "wade",
        "splash_drop_2",
        "splash_drop_4",
        "splash_drop_9",
        "splash_drop_25",
        "jump_in_water",
        "sprint_jump",
    ] {
        let (stage, _) = Stage::load(name)?;
        let trace = read(&format!("{name}.json"))?;
        let mut vanilla = heard(&trace)?;
        // Footsteps and the chime only; landings and others have their own checks. Past the
        // end of the walkway the player drops onto whatever earlier recordings left in the
        // world, which the scenario does not describe.
        let end = trace["ticks"]
            .as_array()
            .ok_or("ticks")?
            .iter()
            .position(|t| pos_of(t).is_ok_and(|p| p[2] > 60.6))
            .unwrap_or(usize::MAX);
        vanilla.retain(|s| {
            s.tick < end
                && (s.event.ends_with(".step")
                    || s.event.ends_with(".chime")
                    || s.event.starts_with("entity.player.swim")
                    || s.event.starts_with("entity.player.splash"))
        });
        // The player keeps the distance it walked in the scenario before, so the first step of
        // a recording lands anywhere in its first stretch. Try every starting point.
        let mut best: Option<(usize, String)> = None;
        let mut matched = false;
        for n in 0..200 {
            let mut ours = ours(&trace, &stage, f64::from(n) / 200.0)?;
            ours.retain(|s| s.tick < end);
            match difference(name, &vanilla, &ours) {
                None => {
                    matched = true;
                    break;
                }
                Some(found) if best.as_ref().is_none_or(|(at, _)| found.0 > *at) => {
                    best = Some(found)
                }
                Some(_) => {}
            }
        }
        if !matched {
            failures.extend(best.map(|(_, text)| text));
        }
        assert!(
            matches!(name, "sneak_walk" | "jump_in_water") || vanilla.len() >= 3,
            "{name}: the real client made {} steps",
            vanilla.len()
        );
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    Ok(())
}

fn first_tick(trace: &Value, field: &str) -> Option<usize> {
    trace["ticks"]
        .as_array()?
        .iter()
        .position(|t| t[field].as_bool() == Some(true))
}

fn near(a: [f64; 3], b: [f64; 3]) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-9)
}

fn role_sound(block: &str, role: block_sounds::Role) -> Result<BlockSound> {
    block_sounds::group_of_name(block)
        .and_then(|group| group.sound(role))
        .ok_or_else(|| format!("{block} has no {role:?} sound").into())
}

/// Mining plays the hit sound on the first tick and every fourth tick after it, up to and
/// including the tick the block breaks, which adds the break sound at the block centre. Both come
/// from the block's sound group, in the block mixer category.
#[test]
fn mining_taps_and_breaks_match_vanilla_1_21_11() -> Result<()> {
    for block in ["dirt", "oak_log", "stone", "white_wool", "glass"] {
        let trace = read(&format!("dig_{block}.json"))?;
        let vanilla = heard(&trace)?;
        let start = first_tick(&trace, "destroying").ok_or("never mined")?;
        let hit = role_sound(block, block_sounds::Role::Hit)?;
        let broke = role_sound(block, block_sounds::Role::Break)?;
        let centre = [0.5, 5.5, 3.5];
        let breaks: Vec<_> = vanilla.iter().filter(|s| s.event == broke.event).collect();
        // Stone by hand takes longer than the recording: it taps until the scenario ends.
        let last = match breaks.first() {
            Some(sound) => sound.tick,
            None => {
                assert_eq!(block, "stone", "{block} never broke");
                trace["ticks"].as_array().ok_or("ticks")?.len() - 11
            }
        };
        let taps: Vec<_> = vanilla.iter().filter(|s| s.event == hit.event).collect();
        let expected: Vec<usize> = (start..=last).step_by(4).collect();
        assert_eq!(
            taps.iter().map(|s| s.tick).collect::<Vec<_>>(),
            expected,
            "{block}: tap ticks"
        );
        for sound in &taps {
            assert_eq!(sound.source, "block");
            assert!(
                (sound.volume - hit.volume).abs() < 1e-6,
                "{block} tap volume"
            );
            assert_eq!(sound.pitch, Some(hit.pitch));
            assert!(near(sound.at, centre), "{block}: tap at {:?}", sound.at);
        }
        if let Some(sound) = breaks.first() {
            assert_eq!(breaks.len(), 1, "{block}: one break sound");
            assert_eq!(sound.source, "block");
            assert!((sound.volume - broke.volume).abs() < 1e-6);
            assert_eq!(sound.pitch, Some(broke.pitch));
            assert!(near(sound.at, centre));
        }
        assert_eq!(
            vanilla.len(),
            taps.len() + breaks.len(),
            "{block}: nothing else sounds"
        );
    }
    let trace = read("creative_break.json")?;
    let vanilla = heard(&trace)?;
    let broke = role_sound("glass", block_sounds::Role::Break)?;
    assert_eq!(vanilla.len(), 1);
    assert_eq!(vanilla[0].event, broke.event);
    assert_eq!(vanilla[0].pitch, Some(broke.pitch));
    Ok(())
}

/// Placing a block plays the place sound of the placed block's group once, at its centre.
#[test]
fn placing_blocks_matches_vanilla_1_21_11() -> Result<()> {
    for block in ["oak_planks", "glass", "dirt", "white_wool"] {
        let trace = read(&format!("place_{block}.json"))?;
        let vanilla = heard(&trace)?;
        let place = role_sound(block, block_sounds::Role::Place)?;
        assert_eq!(vanilla.len(), 1, "{block}: {vanilla:#?}");
        let sound = &vanilla[0];
        assert_eq!(sound.event, place.event);
        assert_eq!(sound.source, "block");
        assert!((sound.volume - place.volume).abs() < 1e-6);
        assert_eq!(sound.pitch, Some(place.pitch));
        assert!(
            near(sound.at, [0.5, 4.5, 2.5]),
            "{block}: at {:?}",
            sound.at
        );
    }
    Ok(())
}

/// A hard landing: the fall thud for the damage taken (small up to four health, big above) and the
/// fall sound of the block landed on, both at the feet and in the player mixer category.
#[test]
fn landings_match_vanilla_1_21_11() -> Result<()> {
    for (name, block) in [
        ("fall_small", "stone"),
        ("fall_big", "stone"),
        ("fall_grass", "grass_block"),
    ] {
        let trace = read(&format!("{name}.json"))?;
        let ticks = trace["ticks"].as_array().ok_or("ticks")?;
        let heard = heard(&trace)?;
        let landing: Vec<&Heard> = heard
            .iter()
            .filter(|s| s.event.ends_with("_fall") || s.event.ends_with(".fall"))
            .collect();
        assert_eq!(landing.len(), 2, "{name}: {heard:#?}");
        let tick = landing[0].tick;
        assert_eq!(landing[1].tick, tick);
        let health = |i: usize| ticks[i]["health"].as_f64().ok_or("health");
        let damage = (health(tick - 1)? - health(tick + 2)?) as f32;
        assert!(damage > 1.0, "{name}: took {damage}");
        // Our tracker reports a landing that costs health.
        let mut kinds = Vec::new();
        StepTracker::new().tick(
            &Motion {
                fall_damage: damage,
                ..Motion::default()
            },
            &mut kinds,
        );
        assert_eq!(kinds, [MotionKind::Fall { damage }]);
        assert_eq!(landing[0].event, fall_event(damage), "{name}");
        assert_eq!(landing[0].source, "player");
        assert_eq!((landing[0].volume, landing[0].pitch), (1.0, Some(1.0)));
        let thud = role_sound(block, block_sounds::Role::Fall)?;
        assert_eq!(landing[1].event, thud.event, "{name}");
        assert_eq!(landing[1].source, "player");
        assert!((landing[1].volume - thud.volume).abs() < 1e-6);
        assert_eq!(landing[1].pitch, Some(thud.pitch));
        for sound in &landing {
            assert!(near(sound.at, [0.5, 4.0, 0.5]), "{name}: at {:?}", sound.at);
        }
    }
    Ok(())
}

use mako_client_v774::v774_motion_sounds::consume_due;
use mako_client_v774::v774_sounds::{
    DRINK_EVENT, DRINK_VOLUME, EAT_EVENT, HURT_EVENT, HURT_VOLUME, drink_pitch, eat_volume,
    sound_request, spread_pitch,
};
use mako_protocol::packet::Packet;
use mako_protocol::v774::hud::clientbound::{DamageEvent, Sound};
use mako_world_v774::SoundEventRegistry;

fn bytes(hex: &Value) -> Result<Vec<u8>> {
    let hex = hex.as_str().ok_or("wire")?;
    (0..hex.len())
        .step_by(2)
        .map(|i| Ok(u8::from_str_radix(&hex[i..i + 2], 16)?))
        .collect()
}

/// The packets the real client received with this name, with the tick they arrived on.
fn received<T: Packet>(trace: &Value, name: &str) -> Result<Vec<(usize, T)>> {
    let mut out = Vec::new();
    for p in trace["traffic"].as_array().ok_or("traffic")? {
        if p["dir"] == "clientbound" && p["name"] == name {
            let body = bytes(&p["wire"])?;
            let mut reader = body.as_slice();
            let packet = T::decode_body(&mut reader)?;
            assert!(reader.is_empty(), "{name}: bytes left over");
            out.push((p["tick"].as_u64().ok_or("tick")? as usize, packet));
        }
    }
    Ok(out)
}

/// Eating and drinking: a bite or sip every fourth tick of the last stretch of the use and one
/// more on the tick the item runs out, the event, volume and pitch range of each.
#[test]
fn eating_and_drinking_match_vanilla_1_21_11() -> Result<()> {
    for (name, event) in [("eat_beef", EAT_EVENT), ("drink_bottle", DRINK_EVENT)] {
        let trace = read(&format!("{name}.json"))?;
        let ticks = trace["ticks"].as_array().ok_or("ticks")?;
        let vanilla: Vec<Heard> = heard(&trace)?
            .into_iter()
            .filter(|s| s.event == event && s.source == "player")
            .collect();
        let mut expected = Vec::new();
        for i in 1..ticks.len() {
            let before = &ticks[i - 1];
            if before["using"].as_bool() != Some(true) {
                continue;
            }
            let used = before["use_ticks"].as_u64().ok_or("use_ticks")? as u32;
            // A released key ends the use before the tick; a finished item still gets its last bite.
            let continues = ticks[i]["using"].as_bool() == Some(true) || used >= 32;
            if continues && consume_due(32, used) {
                expected.push(i);
            }
        }
        assert_eq!(
            vanilla.iter().map(|s| s.tick).collect::<Vec<_>>(),
            expected,
            "{name}"
        );
        assert!(expected.len() >= 7, "{name}: {expected:?}");
        for sound in &vanilla {
            let pitch = sound.pitch.ok_or("pitch")?;
            if event == EAT_EVENT {
                let volumes = [eat_volume(0.0), eat_volume(1.0)];
                assert!(volumes.contains(&sound.volume), "{name}: {}", sound.volume);
                assert!((spread_pitch(0.0, 1.0)..=spread_pitch(1.0, 0.0)).contains(&pitch));
            } else {
                assert_eq!(sound.volume, DRINK_VOLUME);
                assert!((drink_pitch(0.0)..=drink_pitch(1.0)).contains(&pitch));
            }
            assert!(
                near(sound.at, pos_of(&ticks[sound.tick - 1])?),
                "{name}: where"
            );
        }
    }
    Ok(())
}

/// The local player's own hurt grunt follows each damage event about the player, once, at the
/// player's feet.
#[test]
fn hurt_sound_follows_damage_events_in_vanilla_1_21_11() -> Result<()> {
    for name in ["hurt_front", "hurt_behind"] {
        let trace = read(&format!("{name}.json"))?;
        let ticks = trace["ticks"].as_array().ok_or("ticks")?;
        let own = i32::try_from(ticks[0]["entity_id"].as_i64().ok_or("entity id")?)?;
        let damage: Vec<usize> = received::<DamageEvent>(&trace, "minecraft:damage_event")?
            .into_iter()
            .filter(|(_, event)| event.entity_id == own)
            .map(|(tick, _)| tick)
            .collect();
        let grunts: Vec<Heard> = heard(&trace)?
            .into_iter()
            .filter(|s| s.event == HURT_EVENT)
            .collect();
        assert_eq!(grunts.len(), damage.len(), "{name}");
        assert!(!damage.is_empty());
        for (grunt, arrived) in grunts.iter().zip(&damage) {
            // The packet arrives between two ticks and is handled by the next one.
            assert!(
                (arrived + 1..=arrived + 3).contains(&grunt.tick),
                "{name}: hurt at {} after the packet at {arrived}",
                grunt.tick
            );
            assert_eq!(grunt.source, "player");
            assert_eq!(grunt.volume, HURT_VOLUME);
            let pitch = grunt.pitch.ok_or("pitch")?;
            assert!((spread_pitch(0.0, 1.0)..=spread_pitch(1.0, 0.0)).contains(&pitch));
            assert!(near(grunt.at, pos_of(&ticks[grunt.tick - 1])?));
        }
    }
    Ok(())
}

/// Sounds the server sends (attacks, a bow's shot, a crossbow loading, the last bite): the Sound
/// packet the real server sent, run through our request builder, is exactly what the real client
/// played, with the right event, mixer category, volume, pitch and position.
#[test]
fn server_sound_packets_play_as_in_vanilla_1_21_11() -> Result<()> {
    let report = fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("traces")
            .join(SET)
            .join("sound-events.json"),
    )?;
    let events = SoundEventRegistry::from_registries_report(&report)?;
    let mut checked = 0;
    for name in [
        "hit_zombie",
        "eat_beef",
        "bow_draw",
        "crossbow_draw",
        "hurt_front",
    ] {
        let trace = read(&format!("{name}.json"))?;
        let vanilla = heard(&trace)?;
        for (arrived, packet) in received::<Sound>(&trace, "minecraft:sound")? {
            let request = sound_request(&events, &packet, 1.0).ok_or("unknown sound event")?;
            let category = format!("{:?}", request.category.ok_or("category")?).to_lowercase();
            let found = vanilla.iter().any(|s| {
                (arrived + 1..=arrived + 3).contains(&s.tick)
                    && s.event
                        == request
                            .event
                            .strip_prefix("minecraft:")
                            .unwrap_or(&request.event)
                    && s.source == category
                    && (s.volume - request.volume).abs() < 1e-6
                    && s.pitch.is_some_and(|p| (p - request.pitch).abs() < 1e-6)
                    && request.at.is_some_and(|at| near(s.at, at))
            });
            assert!(
                found,
                "{name}: {request:?} at {arrived} is not in {vanilla:#?}"
            );
            checked += 1;
        }
    }
    assert!(checked >= 6, "only {checked} sound packets");
    Ok(())
}

/// A jump has no sound of its own: standing jumps on stone are silent from the takeoff to the
/// landing, and the only sounds of a sprinting bunny hop are footsteps on the ticks the player
/// stands on the ground, never on a takeoff or in the air.
#[test]
fn jumping_makes_no_sound_of_its_own_in_vanilla_1_21_11() -> Result<()> {
    let trace = read("jump_stone.json")?;
    let sounds = heard(&trace)?;
    // Two standing jumps in the first 60 ticks, walking jumps after them.
    assert!(sounds.iter().all(|s| s.tick >= 60), "{sounds:?}");
    let ticks = trace["ticks"].as_array().ok_or("ticks")?;
    let airborne = ticks[..60]
        .iter()
        .filter(|t| t["on_ground"].as_bool() == Some(false))
        .count();
    assert!(airborne >= 10, "the jumps never left the ground");
    let trace = read("sprint_jump.json")?;
    let ticks = trace["ticks"].as_array().ok_or("ticks")?;
    let sounds = heard(&trace)?;
    assert!(sounds.len() >= 4);
    for sound in &sounds {
        assert!(sound.event.ends_with(".step"), "{sound:?}");
        assert_eq!(
            ticks[sound.tick]["on_ground"].as_bool(),
            Some(true),
            "{sound:?}"
        );
    }
    Ok(())
}
