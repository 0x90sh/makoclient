//! Chest and shulker box lids against the real 1.21.11 client (`traces/1.21.11-lids`, scenario
//! `1.21.11-entity-shots/39_lids.json`).
//!
//! The oracle's integrated server queues a Block Event (event 1) for each block without anyone
//! opening a screen, first with one viewer, later with none. Every tick the real client's block
//! entity is asked for its lid openness at partial tick 0 and 1 (float bits). Our
//! `LidAnimation` is fed the same event at the tick the real lid started to move and must
//! produce the same bits at every tick, for a chest, an ender chest, a trapped chest, both
//! halves of a double chest and two shulker boxes.

use std::error::Error;
use std::fs;
use std::path::Path;

use mako_world_v774::lid::LidAnimation;
use serde_json::Value;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn bits(v: &Value) -> Result<u32> {
    Ok(u32::from_str_radix(v.as_str().ok_or("expected hex")?, 16)?)
}

fn trace() -> Result<Value> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("traces/1.21.11-lids/lids.json");
    Ok(serde_json::from_str(&fs::read_to_string(path)?)?)
}

#[test]
fn every_lid_moves_like_the_real_one() -> Result {
    let trace = trace()?;
    let ticks = trace["ticks"].as_array().ok_or("no ticks")?;
    let count = ticks[0]["lids"].as_array().ok_or("no lids")?.len();
    assert_eq!(
        count, 7,
        "three chests, a double chest and two shulker boxes"
    );
    let first = |f: &dyn Fn(f32, f32) -> bool| -> Result<i64> {
        for t in ticks {
            let lid = &t["lids"][0];
            if lid["open_0"].is_null() {
                continue;
            }
            let (a, b) = (
                f32::from_bits(bits(&lid["open_0"])?),
                f32::from_bits(bits(&lid["open_1"])?),
            );
            if f(a, b) {
                return Ok(t["tick"].as_i64().ok_or("tick")?);
            }
        }
        Err("never".into())
    };
    // The tick the real lid first moved up, and first moved down.
    let opens = first(&|_, new| new > 0.0)?;
    let shuts = first(&|old, new| old == 1.0 && new < 1.0)?;
    assert!(opens < shuts);

    let mut lids = vec![LidAnimation::new(); count];
    let mut compared = 0;
    for t in ticks {
        let tick = t["tick"].as_i64().ok_or("tick")?;
        for (i, real) in t["lids"].as_array().ok_or("lids")?.iter().enumerate() {
            if real["open_0"].is_null() {
                // The block is not placed yet.
                continue;
            }
            let lid = &mut lids[i];
            if tick == opens {
                lid.set_users(1);
            }
            if tick == shuts {
                lid.set_users(0);
            }
            lid.tick();
            let (old, new) = (bits(&real["open_0"])?, bits(&real["open_1"])?);
            assert_eq!(
                lid.openness(0.0).to_bits(),
                old,
                "lid {i} tick {tick} at partial 0: ours {} real {}",
                lid.openness(0.0),
                f32::from_bits(old)
            );
            assert_eq!(
                lid.openness(1.0).to_bits(),
                new,
                "lid {i} tick {tick} at partial 1: ours {} real {}",
                lid.openness(1.0),
                f32::from_bits(new)
            );
            compared += 2;
        }
    }
    assert!(lids.iter().all(LidAnimation::at_rest));
    assert!(compared > 700, "{compared}");
    Ok(())
}
