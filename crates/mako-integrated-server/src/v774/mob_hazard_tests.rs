//! What hurts mobs, against `1.21.11-mobs-hurt` (run 53168190143).

use super::mob_yard::{Yard, damage_types, place, rows};

fn ground_of(what: &str) -> &'static str {
    match what {
        "fire" => "netherrack",
        "soul_fire" => "soul_soil",
        "magma_block" => "magma_block",
        "cactus_side" | "cactus_top" => "sand",
        _ => "stone",
    }
}

/// The pit of the recording around a mob that stands at `at`: three by three, three deep.
fn pit(what: &str, [x, _, z]: [f64; 3]) -> Yard {
    let block = match what {
        "cactus_side" | "cactus_top" => "cactus",
        "campfire" => "campfire[lit=true]",
        "soul_campfire" => "soul_campfire[lit=true]",
        "magma_block" => "air",
        other => other,
    };
    let lid = "stone_slab[type=top,waterlogged=true]";
    let mut yard = Yard::new([x, 0.0, z], &["air", block, ground_of(what), lid]);
    yard.rooted = true;
    let (x, z) = (x.floor() as i32, z.floor() as i32);
    let mut square = |low: i32, high: i32, name: &str| {
        yard.fill([x - 1, low, z - 1], [x + 1, high, z + 1], name);
    };
    match what {
        "water" => {
            square(-4, -2, block);
            square(-1, -1, lid);
        }
        "lava" | "stone" | "powder_snow" => square(-3, -1, block),
        _ => {
            square(-3, -1, "air");
            square(-4, -4, ground_of(what));
            square(
                -3,
                -3,
                if what.starts_with("cactus") {
                    "air"
                } else {
                    block
                },
            );
        }
    }
    yard
}

#[test]
fn lava_fire_blocks_and_missing_air_hurt_as_on_the_real_server() {
    let mut wrong = Vec::new();
    for row in rows("1.21.11-mobs-hurt/hazards.json") {
        let (kind, what) = (row["kind"].as_str().unwrap(), row["what"].as_str().unwrap());
        if what == "wall" || what.starts_with("in_") {
            continue;
        }
        let at = place(&row["at"]);
        let mut hits: Vec<(i64, f64)> = row["hits"]
            .as_array()
            .unwrap()
            .iter()
            .map(|hit| (hit[0].as_i64().unwrap(), hit[1].as_f64().unwrap()))
            .collect();
        let mut yard = if what.starts_with("cactus") {
            // A hurt animal runs from the one cactus.
            hits.truncate(1);
            let cell = if what == "cactus_top" {
                at[0]
            } else {
                at[0] - 1.0
            };
            let mut yard = pit(what, [cell, 0.0, at[2]]);
            let (x, z) = (cell.floor() as i32, at[2].floor() as i32);
            yard.fill([x - 2, -3, z - 2], [x + 2, -1, z + 2], "air");
            yard.fill([x, -3, z], [x, -3, z], "cactus");
            yard
        } else {
            pit(what, at)
        };
        let id = yard.spawn(kind, at);
        let last = hits.last().map_or(420, |hit| hit.0);
        let mut ours = Vec::new();
        let mut kinds_of_hit = Vec::new();
        for tick in 1..=last {
            let before = yard.mob(id).health;
            let out = yard.tick();
            kinds_of_hit.extend(damage_types(&out, id));
            let after = yard.mob(id).health;
            if after < before {
                ours.push((tick, f64::from(before - after)));
            }
            if tick == 1
                && row
                    .get("fire")
                    .is_some_and(|fire| fire != yard.mob(id).burning)
            {
                wrong.push(format!(
                    "{kind} in {what}: burns for {}",
                    yard.mob(id).burning
                ));
            }
        }
        let kills = yard.mob(id).is_dead();
        let same = ours.len() == hits.len()
            && ours
                .iter()
                .zip(&hits)
                .enumerate()
                .all(|(index, (ours, real))| {
                    // The last blow takes only what is left.
                    let last = kills && index + 1 == hits.len() && ours.1 <= real.1;
                    ours.0 == real.0 && (last || (ours.1 - real.1).abs() < 1.0e-3)
                });
        let typed = kinds_of_hit.iter().all(|found| row["type"] == *found);
        if !same || !typed {
            wrong.push(format!(
                "{kind} in {what}: {ours:?} of type {kinds_of_hit:?}, the real one {hits:?} of type {}",
                row["type"]
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} cases\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

#[test]
fn a_mob_burns_on_after_fire_and_lava_as_on_the_real_server() {
    let mut wrong = Vec::new();
    for row in rows("1.21.11-mobs-hurt/leaving.json") {
        let (kind, what) = (row["kind"].as_str().unwrap(), row["what"].as_str().unwrap());
        let stay = row["stay"].as_i64().unwrap();
        let hits: Vec<_> = row["hits"]
            .as_array()
            .unwrap()
            .iter()
            .map(|hit| hit[0].as_i64())
            .collect();
        // A cow has 10 health: lava and the fire after it leave it time for few hits.
        let count = if kind == "zombie" { 6 } else { 4 };
        let mut yard = pit(what, [0.5, 0.0, 0.5]);
        let id = yard.spawn(kind, [0.5, -3.0, 0.5]);
        let mut ours = Vec::new();
        for tick in 1..=200 {
            let before = yard.mob(id).health;
            yard.tick();
            if yard.mob(id).health < before {
                ours.push(Some(tick));
            }
            if ours.len() == count || yard.mob(id).is_dead() {
                break;
            }
            if tick == stay {
                yard.put(id, [0.5, 1.0, 10.5]);
            }
        }
        if ours.is_empty() || ours != hits[..ours.len().min(hits.len())] {
            wrong.push(format!(
                "{kind}, {stay} ticks in {what}: {ours:?}, the real one {hits:?}"
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} cases\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

#[test]
fn water_puts_a_burning_mob_out() {
    let mut yard = Yard::new([0.5, 0.0, 0.5], &["lava", "water"]);
    yard.fill([-1, -3, -1], [1, -1, 1], "lava");
    yard.fill([-1, -3, 6], [1, -1, 8], "water");
    let id = yard.spawn("zombie", [0.5, -3.0, 0.5]);
    yard.tick();
    assert_eq!(yard.mob(id).burning, 300);
    yard.put(id, [0.5, -3.0, 7.5]);
    yard.tick();
    assert_eq!(yard.mob(id).burning, 0);
}

#[test]
fn only_a_head_in_a_full_block_suffocates() {
    let mut wrong = Vec::new();
    for row in rows("1.21.11-mobs-hurt/hazards.json") {
        let what = row["what"].as_str().unwrap();
        let hurts = !row["hits"].as_array().unwrap().is_empty();
        let at = place(&row["at"]);
        let (x, z) = (at[0].floor() as i32, at[2].floor() as i32);
        let mut yard = if let Some(block) = what.strip_prefix("in_") {
            let mut yard = Yard::new(at, &[block]);
            yard.fill([x - 1, -3, z - 1], [x + 1, -1, z + 1], block);
            yard
        } else if what == "wall" {
            let mut yard = Yard::new(at, &["air"]);
            yard.fill([x, -3, z - 2], [x + 2, -1, z + 2], "air");
            yard
        } else {
            continue;
        };
        let kind = row["kind"].as_str().unwrap();
        let id = yard.spawn(kind, at);
        let found: Vec<_> = (0..12)
            .flat_map(|_| damage_types(&yard.tick(), id))
            .collect();
        if found != if hurts { vec![22, 22] } else { Vec::new() } {
            wrong.push(format!(
                "{kind} {what} {}: {found:?}, hurts: {hurts}",
                row["share"]
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} cases\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

#[test]
fn an_animal_that_dies_in_fire_drops_cooked_meat() {
    for (kind, meat) in [
        ("pig", "minecraft:cooked_porkchop"),
        ("cow", "minecraft:cooked_beef"),
        ("sheep", "minecraft:cooked_mutton"),
        ("chicken", "minecraft:cooked_chicken"),
    ] {
        let mut yard = pit("fire", [0.5, 0.0, 0.5]);
        let id = yard.spawn(kind, [0.5, -3.0, 0.5]);
        let mut dropped = Vec::new();
        // Ten hits, ten ticks apart, and the twenty ticks that a dead body lies there.
        for _ in 0..120 {
            let out = yard.tick();
            dropped.extend(
                out.drops
                    .iter()
                    .map(|drop| yard.item_name(drop.stack.item_id).to_string()),
            );
        }
        assert!(yard.mobs.get(id).is_none(), "the {kind} lives on in fire");
        assert!(
            dropped.iter().any(|name| name == meat),
            "{kind}: {dropped:?}"
        );
    }
}

/// One hit of each of 16 types on twelve animals (run 53170736112, `panic`): all twelve ran from fire, lava,
/// cactus, cold and magma, none from a campfire, a wall, a crowd or missing air.
#[test]
fn a_campfire_does_not_make_a_cow_run_and_magma_does() {
    let mut yard = Yard::new([0.5, 0.0, 0.5], &["campfire[lit=true]", "magma_block"]);
    yard.fill([0, 0, 0], [0, 0, 0], "campfire");
    yard.fill([8, -1, 0], [8, -1, 0], "magma_block");
    let singed = yard.spawn("cow", [0.5, 0.0, 0.5]);
    let chased = yard.spawn("cow", [8.5, 0.0, 0.5]);
    for _ in 0..18 {
        yard.tick();
    }
    let gone = |yard: &Yard, id: i32, x: f64| {
        let [at, _, z] = yard.place(id);
        (at - x).hypot(z - 0.5)
    };
    assert!(yard.mob(singed).health < 10.0);
    assert!(
        gone(&yard, singed, 0.5) < 0.01,
        "the cow ran from the campfire"
    );
    assert!(yard.mob(chased).health < 10.0);
    assert!(gone(&yard, chased, 8.5) > 1.0, "the cow stays on the magma");
}
