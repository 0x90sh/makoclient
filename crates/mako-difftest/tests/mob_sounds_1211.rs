//! The loops mobs make on the client alone, tick by tick: the hum of a bee, the beams of a
//! guardian and an elder guardian, the wind on a happy ghast and on a nautilus. And the beats of a
//! warden's heart.
//!
//! `1.21.11-mob-sounds/table.json` holds every loop's volume and pitch out of Oracle runs
//! 52216255206 and 52305178140, next to what the client knew about the mob by then; the hearts are
//! from runs 52309597508 (calm) and 52315750632.

use mako_client_v774::v774_mob_sounds::{Charge, Drift, beam, heart_pause, hum, ride_volume};
use serde_json::Value;
use std::fs;
use std::path::PathBuf;

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

fn table() -> Result<Value> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("traces")
        .join("1.21.11-mob-sounds")
        .join("table.json");
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}

fn list(value: &Value) -> Result<&Vec<Value>> {
    Ok(value.as_array().ok_or("a list")?)
}

fn numbers(value: &Value) -> Result<Vec<f64>> {
    list(value)?
        .iter()
        .map(|v| Ok(v.as_f64().ok_or("a number")?))
        .collect()
}

#[test]
fn a_bee_hums_as_loud_and_high_as_in_the_real_game() -> Result {
    let mut compared = 0;
    for bee in list(&table()?["bees"])? {
        let mut drift = Drift::default();
        for (tick, row) in list(&bee["ticks"])?.iter().enumerate() {
            let row = numbers(row)?;
            let motion = drift.tick(row[0] as u32, row[1] as u32, [row[2], 0.0, row[3]]);
            let (volume, pitch) = hum(motion[0].hypot(motion[2]), false);
            assert!(
                (volume - row[4] as f32).abs() < 2e-4,
                "tick {tick}: ours {volume}, real {row:?}"
            );
            // A bee that has not flown yet has the pitch it started with.
            if row[4] > 0.0 {
                assert!((pitch - row[5] as f32).abs() < 1e-5, "tick {tick}: {pitch}");
            }
            compared += 1;
        }
    }
    assert_eq!(compared, 314);
    Ok(())
}

#[test]
fn a_beam_charges_as_loud_and_high_as_in_the_real_game() -> Result {
    let mut compared = 0;
    for shot in list(&table()?["beams"])? {
        let full = shot["full"].as_u64().ok_or("full")? as u32;
        let mut charge = Charge::default();
        for (tick, row) in list(&shot["ticks"])?.iter().enumerate() {
            let row = numbers(row)?;
            let (volume, pitch) = beam(charge.tick(row[0] as i32, full), full);
            assert!(
                (volume - row[1] as f32).abs() < 1e-5 && (pitch - row[2] as f32).abs() < 1e-5,
                "tick {tick}: ours {volume} {pitch}, real {row:?}"
            );
            compared += 1;
        }
    }
    assert_eq!(compared, 584);
    Ok(())
}

#[test]
fn a_ride_is_as_loud_as_in_the_real_game() -> Result {
    let mut compared = 0;
    for ride in list(&table()?["rides"])? {
        for row in list(ride)? {
            let row = numbers(row)?;
            let volume = ride_volume(row[0]);
            assert!(
                (volume - row[1] as f32).abs() < 1e-4,
                "ours {volume}, real {row:?}"
            );
            compared += 1;
        }
    }
    assert_eq!(compared, 577);
    Ok(())
}

#[test]
fn a_wardens_heart_beats_in_the_ticks_of_the_real_game() -> Result {
    let mut compared = 0;
    for warden in list(&table()?["hearts"])? {
        let beats = numbers(&warden["beats"])?;
        let angers = list(&warden["anger"])?
            .iter()
            .map(numbers)
            .collect::<Result<Vec<_>>>()?;
        let ticks = warden["ticks"].as_u64().ok_or("ticks")? as u32;
        let mut anger = 0;
        for age in 1..=ticks {
            for change in angers.iter().filter(|change| change[0] == f64::from(age)) {
                anger = change[1] as i32;
            }
            assert_eq!(
                age.is_multiple_of(heart_pause(anger)),
                beats.contains(&f64::from(age)),
                "age {age}, anger {anger}"
            );
        }
        compared += beats.len();
    }
    assert_eq!(compared, 465);
    Ok(())
}
