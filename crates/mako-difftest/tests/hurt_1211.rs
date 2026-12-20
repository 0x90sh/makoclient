use std::error::Error;
use std::fs;
use std::path::Path;

use mako_physics_v774::hurt::{HURT_TICKS, HurtTimer, source_direction};
use serde_json::Value;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

const SET: &str = "1.21.11-hurt";

fn hex32(v: &Value) -> Result<f32> {
    Ok(f32::from_bits(u32::from_str_radix(
        v.as_str().ok_or("expected hex")?,
        16,
    )?))
}

/// The smallest turn between two angles in degrees.
fn angle_gap(a: f32, b: f32) -> f32 {
    let gap = (a - b).rem_euclid(360.0);
    gap.min(360.0 - gap)
}

/// A server mob hits the player in the real 1.21.11 client: the hurt countdown (`hurt_time`,
/// 10 ticks from the tick after the hit) and the hit direction relative to the view.
#[test]
fn hurt_time_and_direction_match_vanilla_1_21_11() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut names = Vec::new();
    for entry in fs::read_dir(root.join("scenarios").join(SET))? {
        names.push(entry?.path());
    }
    names.sort();
    let mut checked = 0;
    for path in names {
        let scenario: Value = serde_json::from_str(&fs::read_to_string(&path)?)?;
        let name = scenario["name"].as_str().ok_or("name")?;
        if scenario["hurt"].as_bool() != Some(true) {
            continue;
        }
        let trace: Value = serde_json::from_str(&fs::read_to_string(
            root.join("traces").join(SET).join(format!("{name}.json")),
        )?)?;
        let ticks = trace["ticks"].as_array().ok_or("ticks")?;
        let hit_tick = ticks
            .iter()
            .position(|t| t["hurt_time"].as_i64().unwrap_or(0) > 0)
            .ok_or_else(|| format!("{name}: the player was never hurt"))?;
        let mob = &scenario["events"][0]["server_mob"];
        let source = [
            mob["x"].as_f64().ok_or("x")?,
            mob["y"].as_f64().ok_or("y")?,
            mob["z"].as_f64().ok_or("z")?,
        ];
        let start = &scenario["start"];
        let position = [
            start["x"].as_f64().ok_or("x")?,
            start["y"].as_f64().ok_or("y")?,
            start["z"].as_f64().ok_or("z")?,
        ];
        let yaw = hex32(&ticks[hit_tick]["yaw"])?;
        let ours = source_direction(source, position, yaw);
        let theirs = hex32(&ticks[hit_tick]["hurt_dir"])?;
        assert!(
            angle_gap(ours, theirs) < 1e-3,
            "{name}: hit direction ours {ours} vs vanilla {theirs}"
        );
        assert_eq!(ticks[hit_tick]["hurt_duration"].as_i64(), Some(10));
        assert_eq!(HURT_TICKS, 10);
        // The hit lands between two ticks; the countdown has already run once by the first
        // tick that shows it.
        let mut timer = HurtTimer::default();
        timer.hit(ours);
        for (i, tick) in ticks.iter().enumerate().skip(hit_tick) {
            timer.tick();
            assert_eq!(
                i64::from(timer.time()),
                tick["hurt_time"].as_i64().ok_or("hurt_time")?,
                "{name}: hurt_time at tick {i}"
            );
        }
        checked += 1;
    }
    assert!(checked >= 4, "only {checked} hurt scenarios");
    Ok(())
}
