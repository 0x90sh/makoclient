//! The boxes of the ender dragon against the real 1.21.11 client's
//! (`traces/1.21.11-dragon-parts`, scenarios of the same name, oracle run 52326756015).

use std::fs;
use std::path::Path;

use mako_protocol::v774::entities::clientbound::SpawnEntity;
use mako_protocol::v774::metadata::EntityDataValue;
use mako_world_v774::EntityStore;
use mako_world_v774::flight::{Flight, dragon_sits};
use serde_json::Value;

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

/// Ticks of flight before the furthest one the tail looks back to is a recorded one.
const WARM_UP: usize = 20;

fn double(value: &Value) -> Result<f64> {
    let hex = value.as_str().ok_or("double")?;
    Ok(f64::from_bits(u64::from_str_radix(hex, 16)?))
}

fn yaw(value: &Value) -> Result<f32> {
    let hex = value.as_str().ok_or("float")?;
    Ok(f32::from_bits(u32::from_str_radix(hex, 16)?))
}

fn check(name: &str, phase: i32) -> Result {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("traces/1.21.11-dragon-parts")
        .join(name);
    let trace: Value = serde_json::from_slice(&fs::read(path)?)?;
    let ticks = trace["ticks"].as_array().ok_or("ticks")?;
    let mut store = EntityStore::default();
    store.spawn(&SpawnEntity {
        entity_id: 1,
        uuid: 1,
        kind: 0,
        position: [0.0; 3],
        velocity: Default::default(),
        pitch: 0,
        yaw: 0,
        head_yaw: 0,
        data: 0,
    });
    let dragon = store.get_mut(1).ok_or("dragon")?;
    dragon.metadata.insert(16, EntityDataValue::Int(phase));
    let mut flight = Flight::default();
    let mut compared = 0;
    for (tick, pair) in ticks.windows(2).enumerate() {
        let [before, now] = pair else { continue };
        if let (Some(phase), Some(health)) = (now["phase"].as_i64(), now["health"].as_f64()) {
            dragon
                .metadata
                .insert(16, EntityDataValue::Int(phase as i32));
            dragon
                .metadata
                .insert(9, EntityDataValue::Float(health as f32));
        }
        flight.tick(dragon, yaw(&before["yaw"])?, double(&before["y"])?);
        if tick < WARM_UP {
            continue;
        }
        let at = [double(&now["x"])?, double(&now["y"])?, double(&now["z"])?];
        let parts = flight.parts(at, yaw(&now["yaw"])?, dragon_sits(dragon));
        let parts = parts.ok_or("no parts")?;
        let real = now["parts"].as_array().ok_or("parts")?;
        assert_eq!(real.len(), parts.len());
        let dragon_id = now["id"].as_i64().ok_or("id")?;
        for real in real {
            let index = (real["id"].as_i64().ok_or("part id")? - dragon_id - 1) as usize;
            let part = parts[index];
            for (axis, key) in ["x", "y", "z"].into_iter().enumerate() {
                let off = part.feet[axis] - double(&real[key])?;
                assert!(off.abs() < 0.002, "{name} {tick} part {index} {key}: {off}");
            }
            assert_eq!(real["w"].as_f64(), Some(f64::from(part.width)));
            assert_eq!(real["h"].as_f64(), Some(f64::from(part.height)));
        }
        compared += 1;
    }
    assert!(compared > 50, "{name}: {compared}");
    Ok(())
}

#[test]
fn a_hovering_dragons_boxes_are_the_real_ones() -> Result {
    check("01_hover.json", 10)
}

#[test]
fn a_flying_dragons_boxes_are_the_real_ones() -> Result {
    check("02_fly.json", 0)
}

#[test]
fn a_sitting_dragons_boxes_are_the_real_ones() -> Result {
    check("03_sit.json", 7)
}

/// Its boxes rise with it, all as they were when it died. The recording says for each tick in
/// which phase it is and how much health the server has told of.
#[test]
fn a_dying_dragons_boxes_are_the_real_ones() -> Result {
    check("05_dying.json", 10)
}
