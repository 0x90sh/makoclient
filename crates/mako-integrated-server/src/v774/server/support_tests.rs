//! What stays, breaks or looks different when something beside a block changes, for every block of the
//! game, against the real 1.21.11 server (`1.21.11-supports`, tables of `tools/server-probe/supports`).

use std::collections::BTreeMap;

use mako_world_v774::{AIR, BlockRegistry, Dimension};

use super::block_tests::{Stage, config};
use super::hostile_tests::{OWNER, command, joining};
use super::tests::state_with;
use super::*;
use crate::v774::items::Rng;
use crate::v774::session::Distances;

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
            distances: Some(Arc::new(Distances::new(8, 8))),
            blocks: blocks.clone(),
            ..config()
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
    let mut left_out = 0;
    for cases in cases.chunks(AT_ONCE) {
        let mut field = Field::new(blocks);
        for (index, case) in cases.iter().enumerate() {
            let at = place(index);
            for &(offset, state) in &case.around {
                field.put(add(at, offset), state);
            }
            field.put(at, case.block);
        }
        let mut asked = Vec::with_capacity(cases.len());
        let mut bad = vec![false; cases.len()];
        let mut check = |field: &mut Field,
                         ticks,
                         asked: &[bool],
                         wrong: &mut BTreeMap<String, (usize, String)>| {
            for (index, case) in cases.iter().enumerate() {
                if !asked[index] || bad[index] {
                    continue;
                }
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
                    bad[index] = true;
                    wrong.entry(kind).or_insert((0_usize, text)).0 += 1;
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
        // A command settles a block among its neighbours first. Where that gave another one than was asked
        // for, the recording says nothing.
        for (index, case) in cases.iter().enumerate() {
            let beside = add(place(index), AROUND[case.side].1);
            asked.push(field.block(beside) == case.comes);
        }
        check(&mut field, 0, &asked, &mut wrong);
        for ticks in 1..=TICKS {
            field.state.tick();
            check(&mut field, ticks, &asked, &mut wrong);
        }
        left_out += asked.iter().filter(|asked| !**asked).count();
    }
    assert!(left_out * 5 < cases.len(), "{left_out} cases not asked");
    let count: usize = wrong.values().map(|(count, _)| count).sum();
    let first: Vec<&str> = wrong.values().map(|(_, text)| text.as_str()).collect();
    assert!(
        wrong.is_empty(),
        "{} kinds of blocks are not as on the real server ({count} of {} cases, {TABLE}):\n{}",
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
    config().blocks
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
            let most = asked[row[0]].iter().filter(|id| !others.contains_key(id));
            cases.extend(most.chain(others.keys()).map(|comes| Case {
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

/// What the short list of drops gives as the real game does. Chance and the game's own loot tables decide about
/// the others; they are not compared here.
pub(super) const DROPS: &[&str] = &[
    "bamboo",
    "bell",
    "brown_mushroom",
    "cactus",
    "cactus_flower",
    "comparator",
    "ladder",
    "lantern",
    "lever",
    "lily_pad",
    "oak_button",
    "oak_hanging_sign",
    "oak_log",
    "oak_pressure_plate",
    "oak_sign",
    "pointed_dripstone",
    "poppy",
    "powered_rail",
    "rail",
    "repeater",
    "resin_clump",
    "scaffolding",
    "spore_blossom",
    "stone_button",
    "sugar_cane",
    "tripwire_hook",
    "white_banner",
    "white_carpet",
];

/// The line without other drops than these, and with no age of a new tip.
fn sure(line: &str) -> Option<String> {
    let mut words = line.split(' ').skip(5);
    if words.next() == Some("item") {
        let item = words.next()?;
        return (item == "torch" || DROPS.contains(&item)).then(|| line.into());
    }
    let Some((before, after)) = line.split_once("_plant ") else {
        return Some(line.into());
    };
    let Some((tip, rest)) = after.split_once("[age=") else {
        return Some(line.into());
    };
    let rest = rest.trim_start_matches(|c: char| c.is_ascii_digit());
    Some(format!("{before}_plant {tip}[age=?{rest}"))
}

fn scene(name: &str) {
    Stage::set("1.21.11-supports", name).check_as(&[], sure);
}

#[test]
fn halves_go_together() {
    scene("two_halves");
}

#[test]
fn columns_break_one_block_after_the_other() {
    scene("columns");
}

#[test]
fn what_hangs_in_chains_breaks_from_above() {
    scene("hanging");
}

#[test]
fn the_end_of_a_cut_vine_is_a_new_tip() {
    scene("new_tips");
}

#[test]
fn a_chorus_tree_breaks_from_where_it_is_cut() {
    scene("chorus");
}

#[test]
fn plants_and_soil_answer_to_the_ground_above_it_and_light() {
    scene("ground");
}

#[test]
fn parts_on_floors_and_walls_break_with_them() {
    scene("parts");
}

#[test]
fn a_command_over_what_holds_and_what_is_held() {
    scene("whole_boxes");
}

#[test]
fn what_stands_in_the_air_wakes_up_as_in_the_real_game() {
    scene("in_the_air");
}

#[test]
fn what_stood_in_water_leaves_it_behind() {
    scene("in_water");
}

#[test]
fn scaffolding_comes_down_step_by_step() {
    scene("scaffolding");
}

#[test]
fn scaffolding_knows_how_far_it_is_from_the_ground() {
    scene("scaffolding_put");
}

#[test]
fn a_dripstone_breaks_from_below_and_changes_its_point() {
    scene("dripstone");
}

#[test]
fn a_dripstone_grows_thicker_with_its_length() {
    scene("dripstone_put");
}

#[test]
fn what_falls_falls_after_its_time() {
    scene("falling");
}

#[test]
fn rows_answer_to_what_is_left() {
    scene("looks");
}

#[test]
fn commands_look_around_before_they_put_a_block() {
    scene("put_by_command");
}

#[test]
fn chests_and_chorus_join_what_a_command_puts_beside_them() {
    scene("joined_by_command");
}

/// Of coral that stands dry, none dies before 60 and all have died after 99 ticks, and the time is chance:
/// 13,341 in the recording, each of these 40 times about equally often (296 to 369).
#[test]
fn coral_without_water_dies_within_five_seconds() {
    const KINDS: [&str; 5] = ["tube", "brain", "bubble", "fire", "horn"];
    const EACH: usize = 400;
    let blocks = blocks();
    let mut field = Field::new(&blocks);
    let mut corals = Vec::new();
    for (kind, end) in KINDS
        .iter()
        .flat_map(|kind| ["_coral", "_coral_block", "_coral_fan"].map(|end| (kind, end)))
    {
        let wet = named(&blocks, &format!("{kind}{end}"));
        let alive = blocks.with_property(wet, "waterlogged", "false");
        let dead = format!("dead_{kind}{end}");
        corals.push((alive.unwrap_or(wet), dead));
    }
    let places: Vec<Cell> = (0..EACH * corals.len()).map(place).collect();
    let stone = named(&blocks, "stone");
    for (index, &at) in places.iter().enumerate() {
        field.put(add(at, [0, -1, 0]), stone);
        field.put(at, corals[index % corals.len()].0);
    }
    for &at in &places {
        let [x, y, z] = add(at, [1, 0, 0]);
        field.run(&format!("setblock {x} {y} {z} minecraft:cobweb"));
    }
    let mut dead_after = |ticks: u32, before: u32| {
        for _ in before..ticks {
            field.state.tick();
        }
        let is_dead = |(index, &at): (usize, &Cell)| {
            let now = field.block(at);
            blocks.short_name(now) == Some(corals[index % corals.len()].1.as_str())
        };
        places
            .iter()
            .enumerate()
            .map(is_dead)
            .filter(|dead| *dead)
            .count()
    };
    assert_eq!(dead_after(59, 0), 0, "after 59 ticks");
    // Half of them, give or take five standard deviations.
    let half = dead_after(79, 59) as f64 / places.len() as f64;
    assert!((half - 0.5).abs() < 0.033, "after 79 ticks {half}");
    assert_eq!(dead_after(99, 79), places.len(), "after 99 ticks");
}

/// Land that is not there may hold it: nobody knows.
#[test]
fn what_may_hang_on_land_that_is_not_loaded_stays() {
    let blocks = blocks();
    let mut world = ServerWorld::flat(Dimension::OVERWORLD, FlatBlocks::from_registry(&blocks));
    world.set_registry(blocks.clone());
    let vine = blocks.with_property(named(&blocks, "vine"), "east", "true");
    let (edge, inside) = ((15, -40, 5), (5, -40, 5));
    for (x, y, z) in [edge, inside] {
        assert!(world.set_block(x, y, z, vine.unwrap()));
        world.change((x, y + 1, z), named(&blocks, "cobweb"), How::ALL);
    }
    assert_eq!(world.loaded_block(edge), vine);
    assert_eq!(world.loaded_block(inside), Some(AIR));
    assert_eq!(world.loaded_chunks(), 1);
}

/// A torch on a block that a blast takes falls off before its own turn.
#[test]
fn what_a_blast_takes_drops_once() {
    let blocks = blocks();
    let mut field = Field::new(&blocks);
    let (stone, torch) = (named(&blocks, "stone"), named(&blocks, "torch"));
    let (below, above) = ([2, BOTTOM, 2], [2, BOTTOM + 1, 2]);
    field.put(below, stone);
    field.put(above, torch);
    let item = field.state.config.items.index("minecraft:torch").unwrap();
    let stack = Slot {
        count: 1,
        item_id: i32::from(item),
        ..Slot::empty()
    };
    let drop = ItemDrop::out_of((2, BOTTOM + 1, 2), stack, &mut Rng::new(1));
    let out = MobOutput {
        blasted: vec![(below, stone, None), (above, torch, Some(drop))],
        ..MobOutput::default()
    };
    field.state.apply_mob_output(out);
    assert_eq!(field.block(below), AIR);
    assert_eq!(field.block(above), AIR);
    assert_eq!(field.state.items.len(), 1);
}
