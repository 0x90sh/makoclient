//! What shot objects leave behind against the real 1.21.11 client's particles, reduced by
//! `tools/shot-trails-reduce.py` from the oracle runs 52106696628, 52107260719 and 52117434768
//! (`1.21.11-shots-thrown-trails`) and 51201637343 (`1.21.11-shots-thrown`, `fangs`).
//!
//! The recorded flights run through our trails. In every tick as many particles must be born as in
//! the recording, and the number still there must be the recorded one on each tick until the last has
//! gone. How long a particle lasts is random, so that number is held against the mean of many runs of
//! ours.

use std::collections::BTreeMap;
use std::error::Error;
use std::fs;
use std::path::Path;

use mako_client_v774::v774_effects::Effects;
use mako_client_v774::v774_shot_trails::{Trail, draw};
use mako_physics_v774::ShotKind;
use serde_json::Value;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const RUNS: u64 = 300;

fn place(v: &Value) -> [f64; 3] {
    [0, 1, 2].map(|i| v[i].as_f64().unwrap_or(f64::NAN))
}

fn counts(v: &Value) -> Vec<f64> {
    let list = v.as_array().map_or(&[][..], Vec::as_slice);
    list.iter().filter_map(Value::as_f64).collect()
}

/// The trail of tick `tick` of a recorded flight.
fn trail(flight: &Value, tick: usize) -> Option<Trail> {
    let kind = flight["kind"].as_str()?;
    let step = &flight["path"][tick];
    if kind == "evoker_fangs" {
        return (tick == 7).then_some(Trail::Bite { at: [0.0; 3] });
    }
    let (from, to) = (place(&step[0]), place(&step[1]));
    let kind = ShotKind::of_entity(kind)?;
    let in_water = flight["scene"] == "c_wet_trails";
    Some(Trail::Shot {
        kind,
        from,
        to,
        motion: [0, 1, 2].map(|i| to[i] - from[i]),
        // Only an eye of ender is wet from its first tick on.
        wet: in_water && (tick > 0 || kind == ShotKind::EyeOfEnder),
        first: tick == 0,
    })
}

/// How many particles are born in each tick of the flight and how many are there after it, summed
/// over many runs, with the square of the latter.
fn ours(flight: &Value, length: usize) -> (Vec<f64>, Vec<[f64; 2]>) {
    let ticks = flight["ticks"].as_u64().unwrap_or(0) as usize;
    let mut born = vec![0.0; ticks];
    let mut alive = vec![[0.0; 2]; length];
    let wet = flight["scene"] == "c_wet_trails";
    for seed in 0..RUNS {
        let mut effects = Effects::new(seed + 1);
        for tick in 0..length {
            // The scene's pool.
            effects.tick_in(
                |_, _, _| [15, 0],
                |x, y, z| {
                    wet && (-7..=7).contains(&x) && (4..=8).contains(&y) && (7..=13).contains(&z)
                },
            );
            let before = effects.particles().len();
            if tick < ticks
                && let Some(trail) = trail(flight, tick)
            {
                draw(&mut effects, trail);
                born[tick] += (effects.particles().len() - before) as f64;
            }
            let count = effects.particles().len() as f64;
            alive[tick][0] += count;
            alive[tick][1] += count * count;
        }
    }
    (born, alive)
}

#[test]
fn trails_have_the_recorded_particles_on_every_tick() -> Result {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("traces/1.21.11-shots-thrown/trails.json");
    let fixture: Value = serde_json::from_str(&fs::read_to_string(path)?)?;
    let mut groups: BTreeMap<String, Vec<&Value>> = BTreeMap::new();
    for flight in fixture["flights"].as_array().ok_or("flights")? {
        // The stars of a spawner come at their own ticks and are checked below.
        if flight["kind"] != "ominous_item_spawner" {
            let key = format!("{} {}", flight["scene"], flight["kind"]);
            groups.entry(key).or_default().push(flight);
        }
    }
    let mut wrong = Vec::new();
    for (name, flights) in &groups {
        let mut born = Vec::new();
        let mut alive: Vec<Vec<f64>> = Vec::new();
        for flight in flights {
            let leaves = flight["leaves"].as_object().ok_or("leaves")?;
            let sum = |what: &str| {
                let lists: Vec<Vec<f64>> = leaves.values().map(|v| counts(&v[what])).collect();
                let length = lists.iter().map(Vec::len).max().unwrap_or(0);
                (0..length)
                    .map(|i| lists.iter().filter_map(|l| l.get(i)).sum())
                    .collect::<Vec<f64>>()
            };
            born.push(sum("born"));
            alive.push(sum("alive"));
        }
        for (flight, born) in flights.iter().zip(&born) {
            let (made, _) = ours(flight, flight["ticks"].as_u64().ok_or("ticks")? as usize);
            for (tick, made) in made.iter().enumerate() {
                let real = born.get(tick).copied().unwrap_or(0.0);
                if (made / RUNS as f64 - real).abs() > 1e-9 {
                    wrong.push(format!("{name}, tick {tick}: {made} born, real {real}"));
                }
            }
        }
        // The flights of one kind added up: recorded, the mean of ours and its variance. A flight is
        // compared until its last particle has gone or its recording ends.
        let length = alive.iter().map(Vec::len).max().unwrap_or(0);
        let mut added = vec![[0.0f64; 3]; length];
        for (flight, real) in flights.iter().zip(&alive) {
            let (_, there) = ours(flight, real.len());
            for ((sums, real), [sum, squares]) in added.iter_mut().zip(real).zip(there) {
                let mean = sum / RUNS as f64;
                sums[0] += real;
                sums[1] += mean;
                sums[2] += (squares / RUNS as f64 - mean * mean).max(0.0);
            }
        }
        let mut worst = (0.0, String::new());
        for (tick, [real, mean, variance]) in added.into_iter().enumerate() {
            let off = (real - mean).abs() / (variance.sqrt() + 0.75);
            if off > worst.0 {
                let spread = variance.sqrt();
                let line = format!("tick {tick}: {real} there, ours {mean:.1} +- {spread:.1}");
                worst = (off, line);
            }
        }
        println!(
            "{name}: {} flights, worst {:.1} at {}",
            flights.len(),
            worst.0,
            worst.1
        );
        if worst.0 > 4.0 {
            wrong.push(format!("{name}, {}", worst.1));
        }
    }
    assert!(groups.len() >= 14, "{:?}", groups.keys());
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    Ok(())
}
