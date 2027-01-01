//! How often plants of 1.8.9 grow, against chances measured on a real server.

use super::common::{Field, Pos, add, record, state};
use mako_world::BlockState;
use serde_json::{Map, Value};

const AIR: BlockState = BlockState::AIR;
const STONE: BlockState = BlockState::new(1, 0);
const DIRT: BlockState = BlockState::new(3, 0);
const WET: BlockState = BlockState::new(60, 7);
const WATER: BlockState = BlockState::new(9, 0);
const SIDES: [Pos; 4] = [[0, 0, -1], [0, 0, 1], [-1, 0, 0], [1, 0, 0]];
const CORNERS: [Pos; 4] = [[1, 0, 1], [1, 0, -1], [-1, 0, 1], [-1, 0, -1]];
const SPACING: i32 = 8;
/// The random ticks reach two chunks around the player, and three cells of 4096 get one.
const PLOTS: i32 = 9;
const PER_TICK: f64 = 3.0 / 4096.0;
const DAY: u8 = 0;
const NIGHT: u8 = 11;

type Plot = Vec<(Pos, BlockState)>;

struct Farm {
    field: Field,
    plots: Vec<Pos>,
}

impl Farm {
    /// The middle of each plot is at y 64, the stone floor at y 63.
    fn new(plot: impl Fn(usize) -> Plot) -> Self {
        let mut field = Field::new(3);
        let mut plots = Vec::new();
        for i in 0..PLOTS * PLOTS {
            let (x, z) = (i % PLOTS - PLOTS / 2, i / PLOTS - PLOTS / 2);
            plots.push([x * SPACING + 8, 64, z * SPACING + 8]);
        }
        for (n, &at) in plots.iter().enumerate() {
            for (offset, block) in plot(n) {
                field.set(add(at, offset), block);
            }
        }
        field.pass(1);
        Self { field, plots }
    }

    fn live(&mut self, ticks: u32, dim: u8) {
        for _ in 0..ticks {
            let around = [8.5, 8.5];
            self.field.ticks.tick(&mut self.field.world, around, dim);
        }
    }

    fn count(&self, hit: impl Fn(&Field, Pos) -> bool) -> u32 {
        let hits = self.plots.iter().filter(|&&at| hit(&self.field, at));
        hits.count() as u32
    }
}

/// The chance per random tick, and its error, from how many of the plots were hit at least once.
fn chance(
    plot: impl Fn(usize) -> Plot,
    ticks: u32,
    rounds: u32,
    dim: u8,
    hit: impl Fn(&Field, Pos) -> bool,
) -> (f64, f64) {
    let mut hits = 0;
    for _ in 0..rounds {
        let mut farm = Farm::new(&plot);
        assert_eq!(farm.count(&hit), 0, "hit before it began");
        farm.live(ticks, dim);
        hits += farm.count(&hit);
    }
    let count = f64::from(PLOTS * PLOTS) * f64::from(rounds);
    let share = (f64::from(hits) / count).min(1.0 - 0.5 / count);
    let each = f64::from(ticks) * PER_TICK;
    let error = (share * (1.0 - share) / count).sqrt() / (1.0 - share) / each;
    (-(1.0 - share).ln() / each, error)
}

fn assert_like(name: &str, wanted: &Value, seen: (f64, f64)) {
    let (chance, error) = (
        wanted["chance"].as_f64().unwrap(),
        wanted["error"].as_f64().unwrap(),
    );
    let allowed = 5.0 * (error * error + seen.1 * seen.1).sqrt();
    assert!(
        (seen.0 - chance).abs() < allowed,
        "{name}: {:.4} per random tick, in the real game {chance:.4}, allowed {allowed:.4}",
        seen.0
    );
}

fn stem(kind: u16, age: u8, around: &[(Pos, BlockState)]) -> Plot {
    let mut plot = vec![([0, -1, 0], WET), ([3, -1, 0], WATER)];
    plot.extend(around.iter().map(|&(at, b)| ([at[0], -1, at[2]], b)));
    plot.push(([0, 0, 0], BlockState::new(kind, age)));
    plot
}

fn field_of(block: BlockState) -> Vec<(Pos, BlockState)> {
    SIDES
        .iter()
        .chain(&CORNERS)
        .map(|&at| (at, block))
        .collect()
}

fn grown(age: u8) -> impl Fn(&Field, Pos) -> bool {
    move |field, at| field.get(at).meta() != age
}

fn fruit(kind: u16) -> impl Fn(&Field, Pos) -> bool {
    move |field, at| {
        SIDES
            .iter()
            .any(|&side| field.get(add(at, side)).id() == kind)
    }
}

fn growth() -> Map<String, Value> {
    record("growth.json")
}

#[test]
fn stems_grow_as_fast_as_in_the_real_game() {
    let record = growth();
    for (name, kind) in [("pumpkin", 104), ("melon", 105)] {
        let alone = chance(|_| stem(kind, 0, &[]), 9000, 5, DAY, grown(0));
        assert_like(name, &record[&format!("{name} stem alone")], alone);
        let wet = field_of(WET);
        let wet = chance(|_| stem(kind, 0, &wet), 5000, 5, DAY, grown(0));
        assert_like(name, &record[&format!("{name} stem in a wet field")], wet);
    }
}

#[test]
fn ripe_stems_bear_one_fruit_on_earth_beside_them() {
    let record = growth();
    for (name, kind, lies) in [("pumpkin", 104, 86), ("melon", 105, 103)] {
        let four: Vec<_> = SIDES.iter().map(|&at| (at, DIRT)).collect();
        let seen = chance(|_| stem(kind, 7, &four), 8000, 5, DAY, fruit(lies));
        assert_like(name, &record[&format!("{name} ripe, four dirt")], seen);
        let seen = chance(|_| stem(kind, 7, &four[..1]), 20_000, 5, DAY, fruit(lies));
        assert_like(name, &record[&format!("{name} ripe, one dirt")], seen);
        let mut wet = field_of(WET);
        wet[0].1 = DIRT;
        let seen = chance(|_| stem(kind, 7, &wet), 4000, 5, DAY, fruit(lies));
        let wanted = &record[&format!("{name} ripe, one dirt, wet field")];
        assert_like(name, wanted, seen);
    }
    let mut farm = Farm::new(|_| stem(104, 7, &SIDES.map(|at| (at, DIRT))));
    farm.live(60_000, DAY);
    for &at in &farm.plots {
        let fruits = SIDES
            .iter()
            .filter(|&&side| farm.field.get(add(at, side)).id() == 86)
            .count();
        assert_eq!(fruits, 1, "at {at:?}");
        assert_eq!(farm.field.get(at), BlockState::new(104, 7));
    }
}

#[test]
fn fruit_lies_on_the_grounds_of_the_real_game_and_in_air_only() {
    let record = growth();
    let list = |key: &str| -> Vec<BlockState> {
        let list = record[key].as_array().unwrap().iter();
        list.map(|b| state(&b[0], &b[1])).collect()
    };
    let (yes, no) = (list("fruit lies on"), list("fruit does not lie on"));
    let grounds: Vec<_> = yes.iter().chain(&no).copied().collect();
    let mut farm = Farm::new(|n| stem(104, 7, &SIDES.map(|at| (at, grounds[n % grounds.len()]))));
    farm.live(100_000, DAY);
    for (n, &at) in farm.plots.iter().enumerate() {
        let ground = grounds[n % grounds.len()];
        assert_eq!(
            fruit(86)(&farm.field, at),
            yes.contains(&ground),
            "{ground:?}"
        );
    }
    let taken = [
        BlockState::new(31, 1),
        BlockState::new(78, 0),
        BlockState::new(20, 0),
        BlockState::new(171, 0),
    ];
    let mut farm = Farm::new(|n| {
        let mut plot = stem(104, 7, &SIDES.map(|at| (at, DIRT)));
        plot.extend(SIDES.map(|at| (at, taken[n % taken.len()])));
        plot
    });
    farm.live(30_000, DAY);
    assert_eq!(farm.count(fruit(86)), 0);
}

#[test]
fn stems_stand_still_at_night() {
    let wet = field_of(WET);
    let mut farm = Farm::new(|_| stem(104, 3, &wet));
    farm.live(8000, NIGHT);
    assert_eq!(farm.count(grown(3)), 0);
}

#[test]
fn nether_wart_and_cocoa_ripen_at_any_hour() {
    let record = growth();
    let wart = |_| {
        vec![
            ([0, -1, 0], BlockState::new(88, 0)),
            ([0, 0, 0], BlockState::new(115, 0)),
        ]
    };
    assert_like(
        "wart",
        &record["nether wart"],
        chance(wart, 12_000, 6, DAY, grown(0)),
    );
    let night = chance(wart, 12_000, 6, NIGHT, grown(0));
    assert_like("wart at night", &record["nether wart at night"], night);
    let log = BlockState::new(17, 3);
    let cocoa = |_| vec![([0, 1, 1], log), ([0, 1, 0], BlockState::new(127, 0))];
    let pod = |field: &Field, at: Pos| field.get(add(at, [0, 1, 0])).meta() != 0;
    assert_like("cocoa", &record["cocoa"], chance(cocoa, 6000, 6, DAY, pod));
    let mut farm = Farm::new(cocoa);
    farm.live(60_000, DAY);
    let ripe = BlockState::new(127, 8);
    assert!(farm.count(|f, at| f.get(add(at, [0, 1, 0])) == ripe) == farm.plots.len() as u32);
    let mut farm = Farm::new(wart);
    farm.live(150_000, NIGHT);
    let ripe = BlockState::new(115, 3);
    assert!(farm.count(|f, at| f.get(at) == ripe) == farm.plots.len() as u32);
}

#[test]
fn mycelium_spreads_like_grass_and_dies_under_what_keeps_the_light_out() {
    let record = growth();
    let rows = &record["mycelium spreads to dirt beside, one of three"];
    let mycelium = BlockState::new(110, 0);
    for (side, x, y) in [("level", -1, -1), ("two lower", 1, -3)] {
        let line = [-1, 0, 1].map(|z| [x, y, z]);
        let plot = |_| {
            let mut plot: Plot = line.iter().map(|&at| (at, DIRT)).collect();
            if y == -3 {
                plot.extend((-1..=1).flat_map(|z| [([1, -1, z], AIR), ([1, -2, z], AIR)]));
            }
            plot.push(([0, -1, 0], mycelium));
            plot
        };
        let hit = |field: &Field, at: Pos| line.iter().any(|&d| field.get(add(at, d)) == mycelium);
        assert_like(side, &rows[side], chance(plot, 4000, 6, DAY, hit));
    }
    for (cover, dim, dies) in [
        (STONE, DAY, true),
        (STONE, NIGHT, true),
        (WATER, NIGHT, true),
        (WATER, DAY, false),
        (BlockState::new(79, 0), NIGHT, true),
        (BlockState::new(20, 0), NIGHT, false),
        (BlockState::new(18, 4), NIGHT, false),
        (BlockState::new(44, 0), NIGHT, false),
        (BlockState::new(78, 7), NIGHT, false),
    ] {
        let mut farm = Farm::new(|_| vec![([0, -1, 0], mycelium), ([0, 0, 0], cover)]);
        farm.live(20_000, dim);
        let dead = farm.count(|field, at| field.get(add(at, [0, -1, 0])) == DIRT);
        let wanted = if dies { farm.plots.len() as u32 } else { 0 };
        assert_eq!(dead, wanted, "under {cover:?}, dimmed by {dim}");
    }
}

const MUSHROOM: BlockState = BlockState::new(39, 0);

/// Every mushroom of the farm, the old and the new ones.
fn mushrooms(field: &Field) -> Vec<Pos> {
    let side = -32..48;
    let cells = side
        .clone()
        .flat_map(|x| side.clone().map(move |z| [x, 64, z]));
    cells.filter(|&at| field.get(at) == MUSHROOM).collect()
}

#[test]
fn mushrooms_spread_in_the_dark_until_five_stand_close() {
    let wanted = &growth()["mushroom"];
    let ticks = 12_000;
    let each = f64::from(ticks) * PER_TICK;
    let (mut seeds, mut all) = (0.0, 0.0);
    for _ in 0..40 {
        let mut farm = Farm::new(|n| {
            let (x, z) = (n as i32 % PLOTS, n as i32 / PLOTS);
            let one = x % 2 == 0 && z % 2 == 0;
            one.then_some(([0, 0, 0], MUSHROOM)).into_iter().collect()
        });
        let before = mushrooms(&farm.field);
        farm.live(ticks, NIGHT);
        let after = mushrooms(&farm.field);
        seeds += before.len() as f64;
        all += after.len() as f64;
        for at in after {
            let near = before
                .iter()
                .any(|seed| (0..3).all(|i| (seed[i] - at[i]).abs() <= 8));
            assert!(near, "{at:?} is too far from any other");
        }
    }
    // New ones spread as well, so the number grows like interest.
    let seen = (
        f64::ln(all / seeds) / each,
        (all - seeds).sqrt() / seeds / each,
    );
    assert!(all > seeds, "no mushroom ever spread");
    assert_like("mushroom", wanted, seen);

    let five: Plot = [[0, 0, 0], [1, 0, 0], [0, 0, 1], [-1, 0, 0], [0, 0, -1]]
        .map(|at| (at, MUSHROOM))
        .to_vec();
    let mut farm = Farm::new(|n| {
        if n % 4 == 0 {
            five.clone()
        } else {
            Plot::new()
        }
    });
    let before = mushrooms(&farm.field).len();
    farm.live(60_000, NIGHT);
    assert_eq!(mushrooms(&farm.field).len(), before);
}

#[test]
fn a_vine_on_a_wall_gets_another_beside_above_or_below_it() {
    let vine = BlockState::new(106, 1);
    let wall = |_| {
        let side = (-2..=2).flat_map(|x| (0..=4).map(move |y| ([x, y, 1], STONE)));
        side.chain([([0, 2, 0], vine)]).collect()
    };
    let new = |field: &Field, at: Pos| {
        [[-1, 2, 0], [1, 2, 0], [0, 1, 0], [0, 3, 0]]
            .iter()
            .any(|&d| field.get(add(at, d)) == vine)
    };
    let seen = chance(wall, 2000, 20, DAY, new);
    assert_like("vine", &growth()["vine on a wall gets another"], seen);
}
