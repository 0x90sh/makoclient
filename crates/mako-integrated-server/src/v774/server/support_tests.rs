//! What stays, breaks or looks different when something beside a block changes, for every block of the
//! game, against the real 1.21.11 server (`1.21.11-supports`, tables of `tools/server-probe/supports`).

use std::collections::BTreeMap;

use mako_world_v774::{BlockRegistry, Dimension};

use super::hostile_tests::{OWNER, command, joining};
use super::tests::state_with;
use super::*;
use crate::save::GameMode;
use crate::v774::session::Distances;

#[allow(dead_code)]
#[path = "../../../../mako-difftest/tests/game_blocks/mod.rs"]
mod game_blocks;

const TABLE: &str = "../../../../mako-difftest/traces/1.21.11-supports";
const SIDES: &str = include_str!("../../../../mako-difftest/traces/1.21.11-supports/sides.txt");
const NEIGHBOURS: &str =
    include_str!("../../../../mako-difftest/traces/1.21.11-supports/neighbours.txt");

type Cell = [i32; 3];

/// In the order of the tables.
const AROUND: [(&str, Cell); 6] = [
    ("down", [0, -1, 0]),
    ("up", [0, 1, 0]),
    ("north", [0, 0, -1]),
    ("south", [0, 0, 1]),
    ("west", [-1, 0, 0]),
    ("east", [1, 0, 0]),
];
/// The blocks stand this far apart, above the ground of a flat world and around the player.
const STEP: i32 = 4;
const WIDE: i32 = 24;
const BOTTOM: i32 = -52;
const HIGH: i32 = 88;
/// So many in one world: what breaks leaves items behind.
const AT_ONCE: usize = 4_000;
/// Longer than any of them waits.
const TICKS: u32 = 12;

/// What the real server did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Outcome {
    Nothing,
    /// The block is gone after so many ticks.
    Gone(u32),
    /// The block is in this state after so many ticks.
    Becomes(u32, BlockState),
}

/// `None` for what was not asked.
fn outcome(word: &str) -> Option<Outcome> {
    if let Some((ticks, state)) = word.split_once('=') {
        let ticks = if ticks.is_empty() { "0" } else { ticks };
        return Some(Outcome::Becomes(
            ticks.parse().unwrap(),
            state.parse().unwrap(),
        ));
    }
    match word {
        "?" => None,
        "-" => Some(Outcome::Nothing),
        ticks => Some(Outcome::Gone(ticks.trim_end_matches('f').parse().unwrap())),
    }
}

fn numbers(ranges: &str) -> impl Iterator<Item = BlockState> + '_ {
    ranges.split(',').flat_map(|range| {
        let (first, last) = range.split_once('-').unwrap_or((range, range));
        first.parse::<u32>().unwrap()..=last.parse::<u32>().unwrap()
    })
}

fn rows(table: &'static str) -> impl Iterator<Item = Vec<&'static str>> {
    let lines = table.lines().filter(|line| !line.starts_with('#'));
    lines.map(|line| line.split('|').collect())
}

fn add(a: Cell, b: Cell) -> Cell {
    std::array::from_fn(|i| a[i] + b[i])
}

/// A block, what stands around it, and what then comes to one side.
struct Case {
    block: BlockState,
    around: Vec<(Cell, BlockState)>,
    side: usize,
    comes: BlockState,
    then: Outcome,
}

struct Field {
    state: State,
    _owner: Receiver<Vec<u8>>,
}

impl Field {
    fn new(blocks: &Arc<BlockRegistry>) -> Self {
        let config = ServerConfig {
            game_mode: GameMode::Creative,
            commands: true,
            distances: Some(Arc::new(Distances::new(8, 8))),
            blocks: blocks.clone(),
            ..Default::default()
        };
        let mut world = ServerWorld::flat(Dimension::OVERWORLD, FlatBlocks::from_registry(blocks));
        world.set_registry(blocks.clone());
        let mut state = state_with(config, world);
        state.time_of_day = 6_000;
        let (tx, owner) = crossbeam_channel::unbounded();
        state.handle(Inbound::Open(OWNER, Outlet::new(tx, None), None));
        for payload in joining("Owner", 7) {
            state.handle(Inbound::Packet(OWNER, payload));
        }
        let mut field = Self {
            state,
            _owner: owner,
        };
        field.run("difficulty peaceful");
        field
    }

    fn run(&mut self, typed: &str) {
        let payload = command(typed).encode().unwrap();
        self.state.handle(Inbound::Packet(OWNER, payload));
    }

    fn block(&mut self, [x, y, z]: Cell) -> BlockState {
        self.state.world.block(x, y, z).unwrap()
    }

    /// Puts a block there without telling anybody.
    fn put(&mut self, [x, y, z]: Cell, state: BlockState) {
        assert!(self.state.world.set_block(x, y, z, state));
    }
}

fn place(index: usize) -> Cell {
    let index = index as i32;
    let (x, z, y) = (
        index % WIDE,
        index / WIDE % WIDE,
        index / (WIDE * WIDE) % HIGH,
    );
    [
        (x - WIDE / 2) * STEP,
        BOTTOM + y * STEP,
        (z - WIDE / 2) * STEP,
    ]
}

/// The age of a new tip is chance.
fn ageless(blocks: &BlockRegistry, state: BlockState) -> BlockState {
    let name = blocks.short_name(state).unwrap_or_default();
    let tip = ["weeping_vines", "twisting_vines", "cave_vines", "kelp"].contains(&name);
    let young = tip.then(|| blocks.with_property(state, "age", "0"));
    young.flatten().unwrap_or(state)
}

/// Plays all cases and compares what `wanted` picks; `same` says whether a block is as it should be.
fn play(
    blocks: &Arc<BlockRegistry>,
    cases: &[Case],
    same: fn(&BlockRegistry, BlockState, &Case, bool) -> bool,
) {
    let name = |state: BlockState| {
        let name = blocks.state_name(state).unwrap_or_default();
        name.replace("minecraft:", "")
    };
    let mut wrong: BTreeMap<String, (usize, String)> = BTreeMap::new();
    for cases in cases.chunks(AT_ONCE) {
        let mut field = Field::new(blocks);
        for (index, case) in cases.iter().enumerate() {
            let at = place(index);
            for &(offset, state) in &case.around {
                field.put(add(at, offset), state);
            }
            field.put(at, case.block);
        }
        let check = |field: &mut Field, ticks, wrong: &mut BTreeMap<_, (usize, String)>| {
            for (index, case) in cases.iter().enumerate() {
                let over = match case.then {
                    Outcome::Nothing => ticks == TICKS,
                    Outcome::Gone(after) | Outcome::Becomes(after, _) => ticks >= after,
                };
                let now = field.block(place(index));
                if !same(blocks, now, case, over) {
                    let (side, kind) = (AROUND[case.side].0, blocks.short_name(case.block));
                    let real = match case.then {
                        Outcome::Nothing => "nothing".into(),
                        Outcome::Gone(after) => format!("gone after {after}"),
                        Outcome::Becomes(after, state) => {
                            format!("{} after {after}", name(state))
                        }
                    };
                    let text = format!(
                        "{}: {side} becomes {}, after {ticks} ticks ours is {}, real: {real}",
                        name(case.block),
                        name(case.comes),
                        name(now),
                    );
                    let kind = kind.unwrap_or_default().to_string();
                    wrong.entry(kind).or_insert((0, text)).0 += 1;
                }
            }
        };
        // Nothing happens to a block that nobody touches, however it stands.
        for _ in 0..3 {
            field.state.tick();
        }
        for (index, case) in cases.iter().enumerate() {
            let at = place(index);
            assert_eq!(field.block(at), case.block, "{}", name(case.block));
        }
        for (index, case) in cases.iter().enumerate() {
            let [x, y, z] = add(place(index), AROUND[case.side].1);
            let comes = blocks.state_name(case.comes).unwrap();
            field.run(&format!("setblock {x} {y} {z} {comes}"));
        }
        check(&mut field, 0, &mut wrong);
        for ticks in 1..=TICKS {
            field.state.tick();
            check(&mut field, ticks, &mut wrong);
        }
    }
    let count: usize = wrong.values().map(|(count, _)| count).sum();
    let first: Vec<&str> = wrong.values().map(|(_, text)| text.as_str()).collect();
    assert!(
        wrong.is_empty(),
        "{} kinds of blocks are not as on the real server ({count} answers, {} cases, {TABLE}):\n{}",
        wrong.len(),
        cases.len(),
        first[..first.len().min(40)].join("\n")
    );
}

/// Whether the block is there or gone, at the right time. What it looks like is asked elsewhere.
fn stands(blocks: &BlockRegistry, now: BlockState, case: &Case, over: bool) -> bool {
    let gone = matches!(case.then, Outcome::Gone(_)) && over;
    (blocks.short_name(now) != blocks.short_name(case.block)) == gone
        || matches!(case.then, Outcome::Becomes(..))
}

/// Whether a block that stays has the right state at the right time.
fn looks(blocks: &BlockRegistry, now: BlockState, case: &Case, over: bool) -> bool {
    match case.then {
        Outcome::Gone(_) => true,
        Outcome::Becomes(_, state) if over => ageless(blocks, now) == ageless(blocks, state),
        _ => now == case.block,
    }
}

fn blocks() -> Arc<BlockRegistry> {
    Arc::new(game_blocks::game().unwrap().registry)
}

fn named(blocks: &BlockRegistry, name: &str) -> BlockState {
    blocks.default_state(&format!("minecraft:{name}")).unwrap()
}

/// Glass on every side and what it grows on below; then one of them goes.
fn held(blocks: &BlockRegistry) -> Vec<Case> {
    let glass = named(blocks, "glass");
    let light = blocks.state_by_name("minecraft:light[level=12,waterlogged=false]");
    let mut cases = Vec::new();
    for row in rows(SIDES) {
        let below = named(blocks, row[0]);
        for (side, word) in row[1].split(' ').enumerate() {
            let mut around = AROUND.map(|(_, offset)| (offset, glass)).to_vec();
            around[0].1 = below;
            let free = if AROUND[side].0 == "east" { -1 } else { 1 };
            around.push(([free, 0, 1], light.unwrap()));
            cases.extend(numbers(row[3]).map(|block| Case {
                block,
                around: around.clone(),
                side,
                comes: AIR,
                then: outcome(word).unwrap(),
            }));
        }
    }
    cases
}

/// Nothing on any side, as blocks stand in worlds from before; then a cobweb comes, which holds nothing.
fn alone(blocks: &BlockRegistry) -> Vec<Case> {
    let cobweb = named(blocks, "cobweb");
    let light = blocks.state_by_name("minecraft:light[level=12,waterlogged=false]");
    let mut cases = Vec::new();
    for row in rows(SIDES) {
        for (side, word) in row[2].split(' ').enumerate() {
            let Some(then) = outcome(word) else {
                continue;
            };
            cases.extend(numbers(row[3]).map(|block| Case {
                block,
                around: vec![([1, 0, 1], light.unwrap())],
                side,
                comes: cobweb,
                then,
            }));
        }
    }
    cases
}

/// Every kind of block beside about 1,300 others.
fn beside(blocks: &BlockRegistry) -> Vec<Case> {
    let (stone, light) = (
        named(blocks, "stone"),
        blocks.state_by_name("minecraft:light[level=12,waterlogged=false]"),
    );
    let mut asked: BTreeMap<&str, Vec<BlockState>> = BTreeMap::new();
    let mut cases = Vec::new();
    for row in rows(NEIGHBOURS) {
        let at = AROUND.iter().position(|(name, _)| *name == row[0]).unwrap();
        if let [side, ids] = row[..] {
            asked.insert(side, numbers(ids).collect());
            continue;
        }
        let common = outcome(row[3]).unwrap();
        let mut others = BTreeMap::new();
        for other in row[4].split(';').filter(|other| !other.is_empty()) {
            let (word, ids) = other.split_once(':').unwrap();
            others.extend(numbers(ids).map(|id| (id, outcome(word).unwrap())));
        }
        for block in numbers(row[2]) {
            let mut around = vec![([1, 1, 0], light.unwrap())];
            // The neighbour stands on a floor.
            let floor = add(AROUND[at].1, [0, -1, 0]);
            if floor != [0; 3] {
                around.push((floor, stone));
            }
            around.push((AROUND[at].1, named(blocks, row[1])));
            if row[0] == "north" {
                around.push(([0, -1, 0], stone));
            }
            // What fills two cells has its upper half.
            if blocks.property(block, "half") == Some("lower") {
                let upper = blocks.with_property(block, "half", "upper");
                around.push(([0, 1, 0], upper.unwrap()));
            }
            cases.extend(asked[row[0]].iter().map(|comes| Case {
                block,
                around: around.clone(),
                side: at,
                comes: *comes,
                then: others.get(comes).copied().unwrap_or(common),
            }));
        }
    }
    // The block that stood there before changes nothing when it comes again.
    cases.retain(|case| case.around.iter().all(|(_, state)| *state != case.comes));
    cases
}

#[test]
fn a_block_breaks_when_what_holds_it_goes() {
    let blocks = blocks();
    play(&blocks, &held(&blocks), stands);
}

#[test]
fn a_block_in_the_air_stays_until_something_beside_it_changes() {
    let blocks = blocks();
    play(&blocks, &alone(&blocks), stands);
}

#[test]
fn a_block_stays_beside_the_same_blocks_as_on_the_real_server() {
    let blocks = blocks();
    play(&blocks, &beside(&blocks), stands);
}

#[test]
fn a_block_takes_its_look_from_what_is_left_beside_it() {
    let blocks = blocks();
    let mut cases = held(&blocks);
    cases.extend(alone(&blocks));
    play(&blocks, &cases, looks);
}

#[test]
fn a_block_looks_the_same_beside_every_block_as_on_the_real_server() {
    let blocks = blocks();
    play(&blocks, &beside(&blocks), looks);
}
