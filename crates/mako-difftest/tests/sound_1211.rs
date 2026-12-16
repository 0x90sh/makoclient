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
    assert!(missing.is_empty(), "blocks without a sound group: {missing:?}");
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
            });
        }
    }
    Ok(out)
}

use mako_client_v774::v774_motion_sounds::{Chime, Motion, MotionKind, StepTracker};
use mako_world_v774::block_sounds::{self, BlockSound};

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
    Ok([bits64(&tick["x"])?, bits64(&tick["y"])?, bits64(&tick["z"])?])
}

fn motion_of(tick: &Value) -> Result<[f64; 3]> {
    Ok([
        bits64(&tick["motion_x"])?,
        bits64(&tick["motion_y"])?,
        bits64(&tick["motion_z"])?,
    ])
}

/// What our step tracker makes of the real client's movement, as the sounds it would play.
fn ours(trace: &Value, stage: &Stage) -> Result<Vec<Heard>> {
    let ticks = trace["ticks"].as_array().ok_or("ticks")?;
    let mut tracker = StepTracker::new();
    let mut chime = Chime::default();
    let mut previous = pos_of(&ticks[0])?;
    let mut previous_motion = motion_of(&ticks[0])?;
    let mut out = Vec::new();
    let mut kinds = Vec::new();
    for (i, tick) in ticks.iter().enumerate().skip(1) {
        let position = pos_of(tick)?;
        let velocity = motion_of(tick)?;
        let (bx, bz) = (position[0].floor() as i32, position[2].floor() as i32);
        let support_air = stage
            .block(bx, (position[1] - 1e-5).floor() as i32, bz)
            .is_none();
        let motion = Motion {
            moved: [0, 1, 2].map(|axis| position[axis] - previous[axis]),
            velocity,
            prior_velocity: previous_motion,
            on_ground: tick["on_ground"].as_bool().ok_or("on_ground")?,
            sneaking: tick["sneaking"].as_bool().ok_or("sneaking")?,
            swimming: tick["pose"].as_str() == Some("SWIMMING"),
            support_air,
            ..Motion::default()
        };
        kinds.clear();
        tracker.tick(&motion, &mut kinds);
        for kind in &kinds {
            if *kind == MotionKind::Step {
                for sound in expected_step(stage, position) {
                    out.push(Heard {
                        tick: i,
                        event: sound.event.to_string(),
                        source: "player".into(),
                        volume: sound.volume,
                        pitch: Some(sound.pitch),
                    });
                }
                if let Some((_, name)) = feet_block(stage, position)
                    && block_sounds::is_crystal(name)
                    && let Some((volume, _)) = chime.due(i as u64, 0.5)
                {
                    out.push(Heard {
                        tick: i,
                        event: "block.amethyst_block.chime".into(),
                        source: "player".into(),
                        volume,
                        pitch: None,
                    });
                }
            }
        }
        previous = position;
        previous_motion = velocity;
    }
    Ok(out)
}

fn same(a: &Heard, b: &Heard) -> bool {
    a.tick == b.tick
        && a.event == b.event
        && a.source == b.source
        && (a.volume - b.volume).abs() < 1e-5
        && match (a.pitch, b.pitch) {
            (Some(x), Some(y)) => (x - y).abs() < 1e-5,
            _ => true,
        }
}

fn compare(name: &str, vanilla: &[Heard], ours: &[Heard]) {
    let ok = vanilla.len() == ours.len() && vanilla.iter().zip(ours).all(|(a, b)| same(a, b));
    assert!(
        ok,
        "{name}: the real client played\n{vanilla:#?}\nours\n{ours:#?}"
    );
}

/// The footsteps of the player over many kinds of floor: which tick each one lands on, its sound
/// event, volume and pitch, sprinting and walking, the muffled step on top of a carpet and the
/// chime of amethyst.
#[test]
fn footsteps_match_vanilla_1_21_11() -> Result<()> {
    for name in [
        "walk_materials",
        "walk_slow",
        "walk_more",
        "walk_covered",
        "sneak_walk",
        "jump_stone",
    ] {
        let (stage, _) = Stage::load(name)?;
        let trace = read(&format!("{name}.json"))?;
        let mut vanilla = heard(&trace)?;
        // Footsteps and the chime only; landings and others have their own checks.
        vanilla.retain(|s| s.event.ends_with(".step") || s.event.ends_with(".chime"));
        let ours = ours(&trace, &stage)?;
        assert!(
            name == "sneak_walk" || vanilla.len() > 5,
            "{name}: the real client made {} steps",
            vanilla.len()
        );
        compare(name, &vanilla, &ours);
    }
    Ok(())
}
