#![allow(warnings, clippy::all)]
use std::sync::atomic::Ordering::Relaxed;
use std::time::Instant;

use super::tests::{Fixture, player, quiet};
use super::zz_flags::{HARM, ON, T, TIMES};
use super::{MobKind, MobOutput};

fn run(scene: &str, times: bool) -> (f64, f64, f64, String) {
    TIMES.0.store(times, Relaxed);
    T.iter().for_each(|t| t.store(0, Relaxed));
    let mut fx = Fixture::new();
    let y = fx.surface();
    let mut mobs = quiet();
    for n in 0..400 {
        let kind = if scene == "hunt" {
            MobKind::Zombie
        } else {
            MobKind::ALL[n as usize % 4]
        };
        let (a, b) = ((n % 20) as f64, (n / 20) as f64);
        let at = match scene {
            "spread" => [a * 8.0 - 79.5, y, b * 8.0 - 79.5],
            "pen" => [a * 0.5 - 4.5, y, b * 0.5 - 4.5],
            _ => [a + 2.0, y, b - 10.0],
        };
        mobs.spawn(kind, at, 0.0);
    }
    if scene == "pen" {
        for i in -6..=6 {
            for h in 0..2 {
                for (x, z) in [(i, -6), (i, 6), (-6, i), (6, i)] {
                    fx.world.set_block(x, y as i32 + h, z, 1);
                }
            }
        }
    }
    let mut who = player(if scene == "pen" {
        [0.5, y + 6.0, 0.5]
    } else {
        [0.5, y, 0.5]
    });
    who.targetable = scene == "hunt";
    who.radius = 12;
    let mut each = Vec::new();
    for tick in 0..500 {
        let mut out = MobOutput::default();
        let t = Instant::now();
        fx.tick(&mut mobs, &[who], 18_000, &mut out);
        if tick >= 100 {
            each.push(t.elapsed().as_secs_f64() * 1e3);
        }
    }
    each.sort_by(f64::total_cmp);
    let t: Vec<u64> = T.iter().map(|t| t.load(Relaxed) / 500).collect();
    (
        each[200],
        each[380],
        each[399],
        format!(
            "gather {} push {} physics {} sync {} ns; in the cells {} close {} overlap {}; {} left",
            t[0],
            t[1],
            t[2],
            t[3],
            t[4],
            t[5],
            t[6],
            mobs.len()
        ),
    )
}

#[test]
fn zz_cost() {
    for round in 0..5 {
        for scene in ["spread", "pen", "hunt"] {
            for (name, on, harm) in [
                ("before", false, false),
                ("push", true, false),
                ("push and hurt", true, true),
            ] {
                ON.0.store(on, Relaxed);
                HARM.0.store(harm, Relaxed);
                let (a, b, c, _) = run(scene, false);
                println!("COST {round} {scene} | {name} | {a:.3} {b:.3} {c:.3}");
                if round == 4 {
                    println!("PARTS {scene} | {name} | {}", run(scene, true).3);
                }
            }
        }
    }
    panic!("look");
}
