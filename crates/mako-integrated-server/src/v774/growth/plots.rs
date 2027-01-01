//! The plots the real server grew (`traces/1.21.11-growth/plots.json`), for the tests.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use mako_world_v774::light::LightTable;
use mako_world_v774::{AIR, BlockRegistry, BlockState};
use serde_json::Value;

use super::super::items::Rng;
use super::*;

#[path = "../../../../mako-difftest/tests/game_blocks/mod.rs"]
mod game_blocks;

const PLOTS: &str = include_str!("../../../../mako-difftest/traces/1.21.11-growth/plots.json");
/// A plot is a chunk wide and is played several times on top of each other.
const ROOM: i32 = 352;
const ENOUGH: usize = 900;
/// How far something may grow out of the plot.
const MARGIN: i32 = 4;
const WIDTH: i32 = 16 + 2 * MARGIN;

pub(crate) struct Plot {
    pub name: String,
    pub picks: f64,
    pub height: i32,
    pub fill: Vec<([i32; 6], BlockState)>,
    pub cells: Vec<[i32; 3]>,
    seen: BTreeMap<BlockState, f64>,
}

pub(crate) fn blocks() -> &'static BlockRegistry {
    static BLOCKS: OnceLock<BlockRegistry> = OnceLock::new();
    BLOCKS.get_or_init(|| game_blocks::game().unwrap().registry)
}

pub(crate) fn state(text: &str) -> BlockState {
    let (name, properties) = text.split_once('[').unwrap_or((text, ""));
    let mut state = blocks().default_state(name).unwrap();
    for pair in properties.trim_end_matches(']').split(',') {
        if let Some((key, value)) = pair.split_once('=') {
            state = blocks().with_property(state, key, value).unwrap();
        }
    }
    state
}

pub(crate) fn plots(group: &str) -> Vec<Plot> {
    fn numbers<const N: usize>(value: &Value) -> [i32; N] {
        std::array::from_fn(|i| value[i].as_i64().unwrap() as i32)
    }
    let all: Value = serde_json::from_str(PLOTS).unwrap();
    let plots = all["groups"][group].as_array().unwrap().iter();
    let plots = plots.map(|plot| {
        let rows = |key: &str| plot[key].as_array().unwrap().clone();
        let mut seen = BTreeMap::new();
        for (text, count) in plot["seen"].as_object().unwrap() {
            *seen.entry(state(text)).or_default() += count.as_f64().unwrap();
        }
        Plot {
            name: plot["name"].as_str().unwrap().into(),
            picks: plot["picks"].as_f64().unwrap(),
            height: plot["height"].as_i64().unwrap() as i32,
            fill: rows("fill")
                .iter()
                .map(|row| (numbers(row), state(row[6].as_str().unwrap())))
                .collect(),
            cells: rows("cells").iter().map(numbers).collect(),
            seen,
        }
    });
    plots.collect()
}

impl Plot {
    pub fn tiles(&self) -> i32 {
        let wanted = ENOUGH.div_ceil(self.cells.len()) as i32;
        wanted.min(ROOM / self.height)
    }

    /// Every block of the plot, on the ground at `low`.
    pub fn each_block(&self, low: i32, mut put: impl FnMut(Cell, BlockState)) {
        for tile in 0..self.tiles() {
            let low = low + tile * self.height;
            for &([x0, y0, z0, x1, y1, z1], state) in &self.fill {
                for (y, z) in (y0..=y1).flat_map(|y| (z0..=z1).map(move |z| (y, z))) {
                    (x0..=x1).for_each(|x| put(Cell { x, y: low + y, z }, state));
                }
            }
        }
        // No light comes from above, as under the next one.
        let y = low + self.tiles() * self.height;
        let stone = state("stone");
        (0..256).for_each(|i| {
            let (x, z) = (i % 16, i / 16);
            put(Cell { x, y, z }, stone);
        });
    }

    /// How far off the share of each block is from the recorded one, and whether that is more than
    /// five standard deviations of two samples and 1 %, as in `growth_1211.rs`.
    pub fn compare(
        &self,
        low: i32,
        mut found: impl FnMut(Cell) -> BlockState,
    ) -> Result<(), String> {
        let mut ours: BTreeMap<BlockState, f64> = BTreeMap::new();
        for tile in 0..self.tiles() {
            for &[x, y, z] in &self.cells {
                let y = low + tile * self.height + y;
                *ours.entry(found(Cell { x, y, z })).or_default() += 1.0;
            }
        }
        let all = |counts: &BTreeMap<BlockState, f64>| counts.values().sum::<f64>();
        let (our_cells, real_cells) = (all(&ours), all(&self.seen));
        let mut worst = (0.0, 0.0, String::new());
        let mut wrong = Vec::new();
        let states: BTreeSet<_> = ours.keys().chain(self.seen.keys()).collect();
        for state in states {
            let our = ours.get(state).copied().unwrap_or_default();
            let real = self.seen.get(state).copied().unwrap_or_default();
            let share = (our + real) / (our_cells + real_cells);
            let chance = (share * (1.0 - share) * (1.0 / our_cells + 1.0 / real_cells)).sqrt();
            let (our, real) = (our / our_cells, real / real_cells);
            let off = (our - real).abs();
            let line = format!(
                "{} after {} random ticks: {} in {:.1} % of the cells, real {:.1} %",
                self.name,
                self.picks,
                blocks().state_name(*state).unwrap_or_default(),
                our * 100.0,
                real * 100.0
            );
            if off > 5.0 * chance + 0.01 {
                wrong.push(line.clone());
            }
            if off > worst.1 {
                worst = (off / chance.max(1.0e-9), off, line);
            }
        }
        println!("{:4.1} deviations, {}", worst.0, worst.2);
        if wrong.is_empty() {
            return Ok(());
        }
        Err(wrong.join("\n"))
    }
}

/// A small world of its own.
#[derive(Clone)]
pub(super) struct Map {
    height: i32,
    states: Vec<BlockState>,
    light: Vec<u8>,
    pub rain: bool,
    pub broken: Vec<BlockState>,
}

impl Map {
    pub(super) fn new(height: i32) -> Self {
        let cells = (WIDTH * WIDTH * height) as usize;
        Self {
            height,
            states: vec![AIR; cells],
            light: vec![0; cells],
            rain: false,
            broken: Vec::new(),
        }
    }

    pub(super) fn light_everywhere(&mut self, level: u8) {
        self.light.fill(level);
    }

    pub(super) fn set_light(&mut self, at: Cell, level: u8) {
        if let Some(index) = self.index(at) {
            self.light[index] = level;
        }
    }

    /// Works out the light of the lamps. What grows here later takes none away.
    fn light_up(&mut self) {
        let table = LightTable::get();
        let mut lit = Vec::new();
        for (index, &state) in self.states.iter().enumerate() {
            let level = table.profile(state).emission;
            if level > 0 {
                let index = index as i32;
                let (x, z) = (index % WIDTH - MARGIN, index / WIDTH % WIDTH - MARGIN);
                let y = index / (WIDTH * WIDTH);
                lit.push((Cell { x, y, z }, level));
            }
        }
        for &(at, level) in &lit {
            self.set_light(at, level);
        }
        while let Some((at, level)) = lit.pop() {
            let from = self.block(at).unwrap();
            for (dir, [x, y, z]) in [
                [0, -1, 0],
                [0, 1, 0],
                [0, 0, -1],
                [0, 0, 1],
                [-1, 0, 0],
                [1, 0, 0],
            ]
            .into_iter()
            .enumerate()
            {
                let to = at.by(x, y, z);
                let Some(index) = self.index(to) else {
                    continue;
                };
                let taken = table.profile(self.states[index]).dampening.max(1);
                let reaches = level.saturating_sub(taken);
                if reaches > self.light[index] && !table.seals(from, self.states[index], dir) {
                    self.light[index] = reaches;
                    lit.push((to, reaches));
                }
            }
        }
    }

    /// A random tick in which the block gets these numbers and has to ask for all of them.
    #[track_caller]
    pub(super) fn tick(&mut self, at: Cell, numbers: &[f64]) {
        assert_eq!(self.tick_at_most(at, numbers), numbers.len(), "numbers");
    }

    /// The same, for a block that may ask for fewer. How many it were.
    #[track_caller]
    pub(super) fn tick_at_most(&mut self, at: Cell, numbers: &[f64]) -> usize {
        let asked = self.tick_with(at, numbers);
        assert!(asked <= numbers.len(), "asked for {asked} numbers");
        asked
    }

    /// The same; zeros follow after the last number.
    pub(super) fn tick_with(&mut self, at: Cell, numbers: &[f64]) -> usize {
        let mut asked = 0;
        let state = self.block(at).unwrap();
        random_tick(rules(), self, at, state, &mut || {
            asked += 1;
            numbers.get(asked - 1).copied().unwrap_or(0.0)
        });
        asked
    }

    fn index(&self, at: Cell) -> Option<usize> {
        let (x, z) = (at.x + MARGIN, at.z + MARGIN);
        let inside = |v: i32, size: i32| (0..size).contains(&v);
        (inside(x, WIDTH) && inside(z, WIDTH) && inside(at.y, self.height))
            .then(|| ((at.y * WIDTH + z) * WIDTH + x) as usize)
    }
}

impl Ground for Map {
    fn block(&mut self, at: Cell) -> Option<BlockState> {
        Some(self.index(at).map_or(AIR, |index| self.states[index]))
    }

    fn light(&mut self, at: Cell) -> u8 {
        self.index(at).map_or(0, |index| self.light[index])
    }

    fn light_now(&mut self, at: Cell) -> u8 {
        self.light(at)
    }

    fn rain_on(&mut self, _: Cell) -> bool {
        self.rain
    }

    fn set(&mut self, at: Cell, state: BlockState) {
        if let Some(index) = self.index(at) {
            self.states[index] = state;
        }
    }

    fn break_naturally(&mut self, at: Cell) {
        let state = self.block(at);
        self.broken.extend(state);
        self.set(at, AIR);
    }
}

fn rules() -> &'static GrowthBlocks {
    static RULES: OnceLock<GrowthBlocks> = OnceLock::new();
    RULES.get_or_init(|| GrowthBlocks::new(blocks(), &BlockPhysicsTable::new(blocks()), None))
}

/// Lets the plots of a group grow that `wanted` names, and compares what came out.
pub(super) fn compare(group: &str, wanted: impl Fn(&str) -> bool) {
    let mut rng = Rng::new(774);
    let mut wrong = Vec::new();
    let mut played = 0;
    for plot in plots(group).iter().filter(|plot| wanted(&plot.name)) {
        let height = plot.tiles() * plot.height + 1;
        let mut map = Map::new(height);
        plot.each_block(0, |at, state| map.set(at, state));
        map.light_up();
        for _ in 0..(plot.picks * 256.0 * f64::from(height)) as u64 {
            let [x, y, z] = [16, height, 16].map(|size| (rng.unit() * f64::from(size)) as i32);
            let at = Cell { x, y, z };
            if let Some(state) = map.block(at) {
                random_tick(rules(), &mut map, at, state, &mut || rng.unit());
            }
        }
        wrong.extend(plot.compare(0, |at| map.block(at).unwrap()).err());
        played += 1;
    }
    assert!(played > 0);
    assert!(wrong.is_empty(), "{group}:\n{}", wrong.join("\n"));
}
