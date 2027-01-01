//! How orbs fly, join and are taken. The orbs of these worlds are in their `mobs.json`.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use mako_integrated_server::GameMode;
use serde_json::{Value, json};

use super::client::{Client, Heard, World, orbs, recording};

fn orb(at: [f64; 3], velocity: [f64; 3], value: i32) -> Value {
    json!({"position": at, "velocity": velocity, "value": value, "age": 0})
}

fn world_with(orbs: Vec<Value>) -> World {
    let world = World::new(GameMode::Survival, 0);
    let mobs = json!({"format": 1, "mobs": [], "populated": [], "orbs": orbs});
    std::fs::write(world.dir().join("mobs.json"), mobs.to_string()).unwrap();
    world
}

fn saved_orbs(world: &World) -> Vec<Value> {
    let mobs = std::fs::read(world.dir().join("mobs.json")).unwrap();
    let mobs: Value = serde_json::from_slice(&mobs).unwrap();
    mobs["orbs"].as_array().cloned().unwrap_or_default()
}

/// Where the client was told each orb is in the end, and how often it was told.
fn told(heard: &[Heard]) -> BTreeMap<i32, ([f64; 3], usize)> {
    let mut told = BTreeMap::new();
    for heard in heard {
        match heard {
            Heard::Orb { id, at, .. } => {
                told.insert(*id, (*at, 0));
            }
            Heard::Placed { id, at } => {
                let (place, times) = told.get_mut(id).unwrap();
                (*place, *times) = (*at, *times + 1);
            }
            Heard::Moved { id, by } => {
                let (place, times) = told.get_mut(id).unwrap();
                for (at, by) in place.iter_mut().zip(by) {
                    *at += f64::from(*by) / 4096.0;
                }
                *times += 1;
            }
            _ => {}
        }
    }
    told
}

struct Thrown {
    from: [f64; 3],
    motion: [f64; 3],
    rest: [f64; 3],
    value: i32,
}

/// Six orbs thrown onto flat ground, far from the player: they bounce, roll and come to rest where
/// the real ones did. The real server names their place every 20 ticks at most.
#[test]
fn thrown_orbs_come_to_rest_where_the_real_ones_did() {
    // The recorded ground is at 200 and the player elsewhere.
    let here = |at: [f64; 3]| [at[0] + 30.0, at[1] - 260.0, at[2]];
    let recording = recording("orbs.json");
    let three = |at: &Value, from: usize| [0, 1, 2].map(|i| at[from + i].as_f64().unwrap());
    let real: Vec<Thrown> = recording["free"]
        .as_array()
        .unwrap()
        .iter()
        .map(|orb| {
            let ticks = orb["ticks"].as_array().unwrap();
            let (first, last) = (&ticks[0], &ticks[ticks.len() - 1]);
            Thrown {
                from: here(three(first, 0)),
                motion: three(first, 3),
                rest: here(three(last, 0)),
                value: orb["value"].as_i64().unwrap() as i32,
            }
        })
        .collect();
    let thrown = real.iter().map(|it| orb(it.from, it.motion, it.value));
    let world = world_with(thrown.collect());
    let server = world.serve();
    let player = Client::join(&server);
    let begun = Instant::now();
    let mut heard = player.listen();
    while begun.elapsed() < Duration::from_millis(5000) {
        heard.extend(player.listen());
    }
    let ticks = begun.elapsed().as_millis() as usize / 50 + 40;
    server.shutdown().unwrap();
    let saved = saved_orbs(&world);
    assert_eq!(saved.len(), real.len(), "{saved:?}");
    for Thrown { rest, value, .. } in real {
        let ours = saved.iter().find(|orb| orb["value"] == value).unwrap();
        let ours = three(&ours["position"], 0);
        let off = [0, 1, 2].map(|i| (ours[i] - rest[i]).abs());
        assert!(
            off.iter().all(|off| *off < 0.01),
            "{value}: {ours:?}, not {rest:?}"
        );
    }
    for (orb, (place, times)) in told(&heard) {
        assert!(times <= ticks / 20 + 1, "{orb} named {times} times");
        let near = saved.iter().any(|saved| {
            let saved = three(&saved["position"], 0);
            [0, 1, 2]
                .iter()
                .all(|i| (saved[*i] - place[*i]).abs() < 0.02)
        });
        assert!(near, "the client was told {place:?}");
    }
}

/// Sixteen orbs at the feet of a player took the real server 31 ticks: one in every second tick,
/// each with its own points.
#[test]
fn a_player_takes_one_orb_after_the_other() {
    let at = [0.5, -60.0, 0.5];
    let world = world_with((0..16).map(|n| orb(at, [0.0; 3], 100 + n)).collect());
    let server = world.serve();
    let player = Client::join(&server);
    let begun = Instant::now();
    let heard = player.listen();
    let time = begun.elapsed();
    server.shutdown().unwrap();
    let worth: BTreeMap<i32, i32> = heard
        .iter()
        .filter_map(|heard| match heard {
            Heard::Value { id, value } => Some((*id, *value)),
            _ => None,
        })
        .collect();
    let (mut total, mut taken) = (0, Vec::new());
    for heard in &heard {
        match heard {
            Heard::Take { id } => taken.push(*id),
            Heard::Points(points) if !taken.is_empty() => {
                // Each take is told to the player before the next one.
                total += worth[taken.last().unwrap()];
                assert_eq!(*points, total, "after {} orbs", taken.len());
            }
            _ => {}
        }
    }
    assert_eq!((taken.len(), total), (16, (100..116).sum::<i32>()));
    // 30 ticks are 1.5 seconds; the last one of `listen` is only waiting.
    assert!(time > Duration::from_millis(1500 + 1000), "{time:?}");
}

/// Of 200 equal orbs at one place the real server made 40, in the first tick: one joins another when
/// their numbers are equal modulo 40. Those of another value stay apart.
#[test]
fn equal_orbs_join_and_no_point_is_lost() {
    let at = [30.5, -60.0, 0.5];
    let mut lying: Vec<Value> = (0..200).map(|_| orb(at, [0.0; 3], 3)).collect();
    lying.extend((0..60).map(|_| orb(at, [0.0; 3], 7)));
    let world = world_with(lying);
    let server = world.serve();
    let player = Client::join(&server);
    player.listen();
    server.shutdown().unwrap();
    let saved = saved_orbs(&world);
    let of = |value: i32| saved.iter().filter(move |orb| orb["value"] == value);
    let pieces = |value| -> i64 {
        of(value)
            .map(|orb| orb["count"].as_i64().unwrap_or(1))
            .sum()
    };
    assert_eq!((of(3).count(), pieces(3)), (40, 200));
    assert_eq!((of(7).count(), pieces(7)), (40, 60));

    // An orb of several pieces comes back with all of them.
    let server = world.serve();
    let heard = Client::join(&server).listen();
    server.shutdown().unwrap();
    assert_eq!(orbs(&heard).len(), 80);
    let pieces: i64 = saved_orbs(&world)
        .iter()
        .map(|orb| orb["count"].as_i64().unwrap_or(1))
        .sum();
    assert_eq!(pieces, 260);
}

/// The real server's orbs fly to a player in Creative too.
#[test]
fn a_player_in_creative_takes_orbs() {
    let world = World::new(GameMode::Creative, 0);
    let mobs = json!({"format": 1, "mobs": [], "populated": [],
        "orbs": [orb([3.5, -60.0, 0.5], [0.0; 3], 100)]});
    std::fs::write(world.dir().join("mobs.json"), mobs.to_string()).unwrap();
    let server = world.serve();
    let heard = Client::join(&server).listen();
    server.shutdown().unwrap();
    assert!(heard.contains(&Heard::Points(100)), "{heard:?}");
}
