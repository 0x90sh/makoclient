#![allow(warnings, clippy::all)]
use std::time::Instant;
use super::tests::{Fixture, player, quiet};
use super::*;
#[test]
fn zz_cost() {
    for (name, apart, up, speed) in [("lying apart", 2.0, 0.0, 0.0), ("lying close", 0.3, 0.0, 0.0), ("flying", 0.3, 40.0, 0.2)] {
        let mut fx = Fixture::new();
        let ground = f64::from(fx.world.surface_y());
        let list: Vec<serde_json::Value> = (0..4096).map(|n| serde_json::json!({"position": [f64::from(n % 64) * apart - 32.0 * apart, ground + up, f64::from(n / 64) * apart - 32.0 * apart], "velocity": [speed, speed, -speed], "value": 1 + n % 7, "age": 0})).collect();
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("mobs.json"), serde_json::json!({"format": 1, "mobs": [], "populated": [], "orbs": list}).to_string()).unwrap();
        let saved = crate::v774::save::read_mobs(dir.path()).unwrap();
        let mut mobs = quiet();
        let items = mako_world_v774::ItemRegistry::from_items_report(b"{}").unwrap();
        mobs.restore(&saved, &items);
        let players = [player([0.5, ground + 90.0, 0.5])];
        let mut out = MobOutput::default();
        let (mut all, mut longest) = (std::time::Duration::ZERO, std::time::Duration::ZERO);
        for tick in 0..100 {
            let t = Instant::now();
            fx.tick(&mut mobs, &players, 6000, &mut out);
            let t = t.elapsed();
            if tick > 0 { all += t; longest = longest.max(t); } else { println!("{name}: first {t:?}"); }
        }
        println!("{name}: mean {:?}, longest {longest:?}, {} left, {} packets", all / 99, mobs.orb_count(), out.broadcast.len());
    }
}
