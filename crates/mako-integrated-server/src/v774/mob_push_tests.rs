//! Mobs in one another, against `1.21.11-mobs-pushed` (runs 53168190143 and 53169368915): the real server's
//! mobs had no speed of their own, and ours stand idle for their first 20 ticks.

use super::mob_yard::{Yard, damage_types, place, rows};

const CRAMMING: i32 = 4;

#[test]
fn mobs_push_each_other_and_players_push_mobs_as_on_the_real_server() {
    let mut wrong = Vec::new();
    for row in rows("1.21.11-mobs-pushed/pushed.json") {
        let name = row["name"].as_str().unwrap();
        let at: Vec<_> = row["at"].as_array().unwrap().iter().map(place).collect();
        let blocks = row["blocks"].as_array().unwrap();
        let names: Vec<_> = blocks.iter().map(|b| b[6].as_str().unwrap()).collect();
        let mut yard = Yard::new(at[0], &names);
        for (block, name) in blocks.iter().zip(&names) {
            let corner = |from: usize| {
                std::array::from_fn(|axis| block[from + axis].as_i64().unwrap() as i32)
            };
            yard.fill(corner(0), corner(3), name);
        }
        if let Some(player) = row.get("player") {
            yard.player(place(player), false);
        }
        let kinds = row["kinds"].as_array().unwrap();
        let ids: Vec<_> = kinds
            .iter()
            .zip(&at)
            .map(|(kind, at)| yard.spawn(kind.as_str().unwrap(), *at))
            .collect();
        if name == "the first dies" {
            yard.mobs.end(ids[0]);
        }
        let mut worst = (0.0, 0);
        for tick in 1..=18 {
            yard.tick();
            let allowed = if tick <= 6 { 1.0e-5 } else { 0.01 };
            for (id, track) in ids.iter().zip(row["track"].as_array().unwrap()) {
                if track.is_null() {
                    continue;
                }
                let (ours, real) = (yard.place(*id), place(&track[tick]));
                let off = (ours[0] - real[0]).hypot(ours[2] - real[2]);
                if off > allowed && off / allowed > worst.0 {
                    worst = (off / allowed, tick);
                }
            }
        }
        if worst.0 > 0.0 {
            wrong.push(format!(
                "{name}: {:.1} times too far off in tick {}",
                worst.0, worst.1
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
fn a_mob_with_24_others_in_it_is_crushed_in_every_fourth_tick() {
    let middle = [0.5, 0.0, 0.5];
    let mut yard = Yard::new(middle, &[]);
    let mut crushed = Vec::new();
    for heap in 0..40 {
        let at = [
            f64::from(heap % 8 * 3 - 10) + 0.5,
            0.0,
            f64::from(heap / 8 * 3 - 10) + 0.5,
        ];
        for _ in 0..30 {
            crushed.push(yard.spawn("cow", at));
        }
    }
    let out = yard.tick();
    let hit: Vec<_> = crushed
        .iter()
        .filter(|id| damage_types(&out, **id) == [CRAMMING])
        .collect();
    // 142 of 570 mobs in the first tick and 4257 of 17099 in the first tick that could hurt them again.
    let share = hit.len() as f64 / crushed.len() as f64;
    assert!((0.2..0.3).contains(&share), "{share} of the cows were hit");
    for id in hit {
        assert_eq!(yard.mob(*id).health, 4.0);
    }
}

#[test]
fn cramming_goes_through_armour_and_spares_24_in_one_place() {
    let mut yard = Yard::new([0.5, 0.0, 0.5], &[]);
    let many: Vec<_> = (0..25)
        .map(|_| yard.spawn("zombie", [-7.5, 0.0, 0.5]))
        .collect();
    let fewer: Vec<_> = (0..24)
        .map(|_| yard.spawn("zombie", [7.5, 0.0, 0.5]))
        .collect();
    for _ in 0..10 {
        yard.tick();
    }
    assert!(many.iter().any(|id| yard.mob(*id).health == 14.0));
    assert!(
        many.iter()
            .all(|id| [14.0, 20.0].contains(&yard.mob(*id).health))
    );
    assert!(fewer.iter().all(|id| yard.mob(*id).health == 20.0));
}

/// Ten zombies that were summoned almost in one place hunt a player who stands still (run 53174273961, `packs`).
/// From tick 200 to 399 half of them had nobody closer than 0.57 to 0.60.
#[test]
fn a_pack_on_the_hunt_does_not_melt_into_one_body() {
    let mut yard = Yard::new([18.0, 0.0, 0.5], &[]);
    yard.player([25.5, 0.0, 0.5], true);
    let pack: Vec<_> = (0..10)
        .map(|n| {
            let (x, z) = (f64::from(n % 4) * 0.02, f64::from(n / 4) * 0.02);
            yard.spawn("zombie", [10.5 + x, 0.0, 0.5 + z])
        })
        .collect();
    for tick in 1..=400 {
        yard.tick();
        if tick < 250 || tick % 50 != 0 {
            continue;
        }
        let places: Vec<_> = pack.iter().map(|id| yard.place(*id)).collect();
        let mut nearest: Vec<f64> = places
            .iter()
            .enumerate()
            .map(|(one, a)| {
                let others = places.iter().enumerate().filter(|(other, _)| *other != one);
                others
                    .map(|(_, b)| (a[0] - b[0]).hypot(a[2] - b[2]))
                    .fold(f64::MAX, f64::min)
            })
            .collect();
        nearest.sort_by(f64::total_cmp);
        let middle = nearest[nearest.len() / 2];
        assert!(
            middle > 0.45,
            "tick {tick}: half of the pack has somebody within {middle}"
        );
    }
}
