//! What lava of 1.8.9 sets on fire, what melts beside a light and when lit ore goes dark again.

use super::common::{Field, Pos, add, record};
use mako_world::BlockState;

const PLOTS: i32 = 9;
const SPACING: i32 = 8;
const PER_TICK: f64 = 3.0 / 4096.0;
const AIR: BlockState = BlockState::AIR;
const STONE: BlockState = BlockState::new(1, 0);
const GLASS: BlockState = BlockState::new(20, 0);
const LAVA: BlockState = BlockState::new(11, 0);
const PLANKS: BlockState = BlockState::new(5, 0);
const GLOWSTONE: BlockState = BlockState::new(89, 0);
const FIRE: u16 = 51;
const ROUNDS: usize = 2;
/// A fire burns for at least 30 ticks, so a look every 20 ticks misses none.
const LOOK: u32 = 20;

fn live(field: &mut Field, ticks: u32) {
    for _ in 0..ticks {
        field.ticks.tick(&mut field.world, [8.5, 8.5], 0);
    }
}

fn middles() -> Vec<Pos> {
    (0..PLOTS * PLOTS)
        .map(|i| {
            let (x, z) = (i % PLOTS - PLOTS / 2, i / PLOTS - PLOTS / 2);
            [x * SPACING + 8, 65, z * SPACING + 8]
        })
        .collect()
}

/// One plank somewhere around lava that stands in glass: where fires come, and how often.
#[test]
fn lava_lights_a_plank_from_the_places_of_the_real_game() {
    let ticks = 8000;
    let each = f64::from(ticks) * PER_TICK;
    let mut wrong = Vec::new();
    for (place, wanted) in record("lava-fires.json") {
        let numbers: Vec<i32> = place.split(',').map(|n| n.parse().unwrap()).collect();
        let plank = [numbers[0], numbers[1], numbers[2]];
        let mut hits = 0;
        for _ in 0..ROUNDS {
            let mut field = Field::new(3);
            for at in middles() {
                for side in [[0, -1, 0], [1, 0, 0], [-1, 0, 0], [0, 0, 1], [0, 0, -1]] {
                    field.set(add(at, side), GLASS);
                }
                field.set(add(at, plank), PLANKS);
                field.set(at, LAVA);
            }
            let mut lit = vec![false; middles().len()];
            for _ in 0..ticks / LOOK {
                live(&mut field, LOOK);
                for (at, lit) in middles().into_iter().zip(&mut lit) {
                    *lit = *lit || burns(&field, at);
                }
            }
            hits += lit.iter().filter(|&&lit| lit).count();
        }
        let count = (middles().len() * ROUNDS) as f64;
        let share = (hits as f64 / count).min(1.0 - 0.5 / count);
        let seen = -(1.0 - share).ln() / each;
        let own = (share * (1.0 - share) / count).sqrt() / (1.0 - share) / each;
        let (chance, error) = (
            wanted["chance"].as_f64().unwrap(),
            wanted["error"].as_f64().unwrap(),
        );
        let allowed = 5.0 * (error * error + own * own).sqrt();
        if (seen - chance).abs() > allowed || (chance > 0.1 && hits == 0) {
            wrong.push(format!(
                "plank at {plank:?}: {seen:.4}, in the real game {chance:.4}, allowed {allowed:.4}"
            ));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

fn burns(field: &Field, at: Pos) -> bool {
    (0..=3).any(|y| (-3..=3).any(|x| (-3..=3).any(|z| field.get(add(at, [x, y, z])).id() == FIRE)))
}

/// A closed corridor with a light at its end. The real game melted snow layers at a light of 12
/// and more, and ice below cells of 12 and more, each on its first random tick.
#[test]
fn ice_and_snow_melt_beside_a_light_and_blocks_of_them_never() {
    let ice = BlockState::new(79, 0);
    for (block, y, melts) in [
        (ice, 69, true),
        (BlockState::new(78, 0), 70, true),
        (BlockState::new(78, 7), 70, true),
        (BlockState::new(80, 0), 69, false),
        (BlockState::new(174, 0), 69, false),
    ] {
        let mut field = Field::new(2);
        for x in -1..=16 {
            for cy in 68..=71 {
                for z in -1..=1 {
                    field.set([x, cy, z], STONE);
                }
            }
        }
        for x in 1..=15 {
            field.set([x, 70, 0], AIR);
        }
        field.set([0, 70, 0], GLOWSTONE);
        for x in 1..=15 {
            field.set([x, y, 0], block);
        }
        live(&mut field, 40_000);
        for x in 1..=15 {
            let state = field.get([x, y, 0]);
            if melts && x <= 3 {
                let gone = if block == ice {
                    matches!(state.id(), 8 | 9)
                } else {
                    state == AIR
                };
                assert!(gone, "{block:?} stays at a light of {}", 15 - x);
            } else {
                assert_eq!(state, block, "at a light of {}", 15 - x);
            }
        }
    }
}

#[test]
fn lit_ore_goes_dark_on_its_first_random_tick() {
    let mut field = Field::new(3);
    let mut dark = 0;
    for at in middles() {
        field.set(at, BlockState::new(74, 0));
    }
    live(&mut field, 1365);
    for at in middles() {
        dark += i32::from(field.get(at) == BlockState::new(73, 0));
    }
    // One random tick on average leaves 1 / e of 81 lit, give or take 4.3.
    assert!((30..=72).contains(&dark), "{dark} of 81 went dark");
}
