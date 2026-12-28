//! The loops the real client plays by itself, tick by tick: how loud and high the wind of a glider,
//! a minecart and the loops under water and of the Nether's biomes are.
//!
//! `1.21.11-loop-sounds/table.json` holds every playing sound's volume and pitch out of the Oracle
//! runs 52216232813 (glides, carts, dives) and 52216244073 (places), next to the speed of the
//! glider or the cart and whether the eyes were under water.

use mako_client_v774::v774_loop_sounds::{
    Fade, PLACE_FALL, WATER_FALL, cart_pitch, column_at, rolling, wind,
};
use mako_physics_v774::{Aabb, BlockKind, BlockPhysics, CollisionWorld};
use serde_json::Value;
use std::fs;
use std::path::PathBuf;

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

const CLOSE: f32 = 2e-5;
const COLUMN: std::ops::RangeInclusive<i32> = -8..=3;

fn table() -> Result<Value> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("traces")
        .join("1.21.11-loop-sounds")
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

fn same(ours: f32, real: f64) -> bool {
    (ours - real as f32).abs() < CLOSE
}

#[test]
fn the_wind_of_every_flight_is_as_loud_and_high_as_in_the_real_game() -> Result {
    let table = table()?;
    let mut compared = 0;
    for flight in list(&table["glides"])? {
        for (tick, row) in list(&flight["ticks"])?.iter().enumerate() {
            let row = numbers(row)?;
            let (volume, pitch) = wind(tick as u32 + 1, row[0]);
            assert!(
                same(volume, row[1]) && same(pitch, row[2]),
                "{} tick {tick}: ours {volume} {pitch}, real {row:?}",
                flight["scene"]
            );
            compared += 1;
        }
    }
    assert_eq!(compared, 441);
    Ok(())
}

#[test]
fn a_cart_rolls_as_loud_and_high_as_in_the_real_game() -> Result {
    let table = table()?;
    let mut compared = 0;
    for ride in list(&table["carts"])? {
        let under_water = ride["under_water"].as_bool().ok_or("under_water")?;
        let mut pitch = 0.0;
        for (tick, row) in list(&ride["ticks"])?.iter().enumerate() {
            let row = numbers(row)?;
            let [outside, inside] = rolling(row[0]);
            pitch = cart_pitch(pitch, outside);
            let [dry, wet] = if under_water {
                [0.0, inside]
            } else {
                [inside, 0.0]
            };
            assert!(
                same(outside, row[1])
                    && same(pitch, row[2])
                    && same(dry, row[3])
                    && same(wet, row[4]),
                "{} tick {tick}: ours {outside} {pitch} {dry} {wet}, real {row:?}",
                ride["scene"]
            );
            compared += 1;
        }
    }
    assert_eq!(compared, 367);
    Ok(())
}

/// Compares the volumes of loops that rise while `wanted` holds; a loop that ended stays silent.
fn fades(loops: &Value, wanted: &str, fall: i32) -> Result<usize> {
    let mut compared = 0;
    for (index, entry) in list(loops)?.iter().enumerate() {
        let mut fade = Some(Fade::default());
        let wanted = entry[wanted].as_str().ok_or("wanted")?.chars();
        for (tick, (on, real)) in wanted.zip(numbers(&entry["volumes"])?).enumerate() {
            let volume = fade.as_mut().and_then(|fade| fade.step(on == '1', fall));
            if volume.is_none() {
                fade = None;
            }
            let ours = volume.unwrap_or(0.0);
            assert!(
                same(ours, real),
                "loop {index} tick {tick}: ours {ours}, real {real}"
            );
            compared += 1;
        }
    }
    Ok(compared)
}

#[test]
fn the_loops_under_water_come_and_go_as_in_the_real_game() -> Result {
    assert_eq!(fades(&table()?["dives"], "under", WATER_FALL)?, 1837);
    Ok(())
}

#[test]
fn the_loops_of_the_biomes_come_and_go_as_in_the_real_game() -> Result {
    assert_eq!(fades(&table()?["places"], "here", PLACE_FALL)?, 976);
    Ok(())
}

/// The pool of the recording: a column that goes up at x 2 and one that goes down at x -2.
struct Pool;

impl CollisionWorld for Pool {
    fn is_loaded(&self, _: i32, _: i32) -> bool {
        true
    }

    fn block_physics(&self, x: i32, y: i32, z: i32) -> BlockPhysics {
        let kind = match (x, z) {
            (2, 0) if COLUMN.contains(&y) => BlockKind::BubbleColumnUp,
            (-2, 0) if COLUMN.contains(&y) => BlockKind::BubbleColumnDown,
            _ => BlockKind::Air,
        };
        BlockPhysics {
            kind,
            ..BlockPhysics::AIR
        }
    }

    fn block_boxes(&self, _: i32, _: i32, _: i32, _: &mut Vec<Aabb>) {}
}

#[test]
fn a_bubble_column_is_entered_in_the_tick_it_sounds() -> Result {
    let table = table()?;
    let entries = list(&table["columns"])?;
    let column = |place: &Value| -> Result<Option<bool>> {
        let place = numbers(place)?;
        Ok(column_at(&Pool, [place[0], place[1], place[2]], place[3]))
    };
    for entry in entries {
        assert_eq!(column(&entry["before"])?, None, "{entry}");
        assert_eq!(column(&entry["at"])?, entry["up"].as_bool(), "{entry}");
    }
    assert_eq!(entries.len(), 42);
    Ok(())
}
