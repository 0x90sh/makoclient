//! Recorded chains of block updates, played by ours with stand-ins for the blocks in them: each does only what
//! its recording shows.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};

use mako_physics_v774::Direction;
use mako_world_v774::AIR;

use super::block_tests::{Stage, block_log::What, state_of};
use super::commands::names_of_properties;
use super::*;
use crate::v774::block_ticks::{Block, Cell, Ground, Kind};
use crate::v774::commands::Instead;

const BASE: &str = "1.21.11-block-base";
const ORDER: &str = "1.21.11-block-order";

/// A portal in the plane of x and y goes at a shape update from a side in this plane that has none (`snake`).
struct Portals;

impl Kind for Portals {
    fn covers(&self, name: &str) -> bool {
        name == "nether_portal"
    }

    fn shape(
        &self,
        ground: &mut Ground<'_>,
        _: Cell,
        state: BlockState,
        side: Direction,
        beside: BlockState,
    ) -> BlockState {
        let in_plane = !matches!(side, Direction::North | Direction::South);
        if in_plane && !ground.is(beside, "nether_portal") {
            AIR
        } else {
            state
        }
    }
}

/// A rail in the air goes at any update (`rails`).
struct Rails;

impl Kind for Rails {
    fn covers(&self, name: &str) -> bool {
        name == "rail"
    }

    fn update(&self, ground: &mut Ground<'_>, at @ (x, y, z): Cell, _: BlockState, _: Block) {
        if ground.block((x, y - 1, z)) != Some(STONE) {
            ground.set(at, AIR, How::ALL);
        }
    }
}

/// A powered lever goes at a shape update from below when nothing is there, and tells the neighbours of both
/// cells (`gone`, tick 5).
struct Levers;

impl Kind for Levers {
    fn covers(&self, name: &str) -> bool {
        name == "lever"
    }

    fn gone(
        &self,
        ground: &mut Ground<'_>,
        at @ (x, y, z): Cell,
        state: BlockState,
        _: BlockState,
        _: How,
    ) {
        let lever = ground.block_of(state);
        ground.update_around(at, lever);
        ground.update_around((x, y - 1, z), lever);
    }

    fn shape(
        &self,
        _: &mut Ground<'_>,
        _: Cell,
        state: BlockState,
        side: Direction,
        beside: BlockState,
    ) -> BlockState {
        if side == Direction::Down && beside == AIR {
            AIR
        } else {
            state
        }
    }
}

/// Takes the fourteen waters of `two_changes` away in one step, in the recorded order.
struct Sponges;

impl Kind for Sponges {
    fn covers(&self, name: &str) -> bool {
        name == "sponge"
    }

    fn update(&self, ground: &mut Ground<'_>, at @ (x, y, z): Cell, _: BlockState, _: Block) {
        const PAIRS: [(i32, i32); 7] = [
            (0, -1),
            (-1, 0),
            (-1, -1),
            (-1, 1),
            (-2, 0),
            (-2, -1),
            (-2, 1),
        ];
        for (dx, dz) in PAIRS {
            let other = if dx == 0 { (dx, -dz) } else { (-dx, dz) };
            for (dx, dz) in [(dx, dz), other] {
                ground.set((x + dx, y, z + dz), AIR, How::PLACED);
            }
        }
        let wet = ground.registry().default_state("minecraft:wet_sponge");
        ground.set(at, wet.unwrap(), How::SHAPES);
    }
}

const STONE: BlockState = 1;
const STAND_INS: [&dyn Kind; 4] = [&Portals, &Rails, &Levers, &Sponges];

fn check(folder: &str, scene: &str) {
    Stage::set(folder, scene).with(&STAND_INS).check(&[]);
}

/// What a step causes comes before all that waits (`branches`), change by change (`two_changes`).
#[test]
fn what_a_step_causes_comes_before_what_waits() {
    check(BASE, "branches");
    check(ORDER, "two_changes");
}

/// 513 in a row vanish: the first change and 512 shape updates, one behind the other. A change that an update
/// causes begins the count again, and updates have no such end.
#[test]
fn a_row_of_shape_updates_ends_and_a_row_of_updates_does_not() {
    check(BASE, "chain");
    check(ORDER, "snake");
    for scene in ["one_rail", "snake_rails", "rails"] {
        let mut stage = Stage::set(ORDER, scene).with(&STAND_INS);
        stage.runs = run_half_named;
        stage.check(&[]);
    }
}

/// So many blocks go that no new steps are taken into the line any more. What waits in it still runs, and the
/// next chain begins anew.
#[test]
fn the_longest_chain_stops_asking_where_the_real_one_does() {
    check(ORDER, "million");
}

/// The same with blocks that ask for more updates than shape updates: it ends where six updates at once count
/// as one and six shape updates as six.
#[test]
fn six_updates_count_as_one_step_of_the_longest_chain() {
    check(ORDER, "weights");
}

/// What a family tells without a change: a single block, all but one of six, and a single shape update.
#[test]
fn a_block_can_tell_a_part_of_its_neighbours() {
    let mut stage = Stage::set(BASE, "branches");
    let world = &mut stage.state.world;
    let mut heard = |tell: &dyn Fn(&mut Ground<'_>, Block)| {
        world.log.start([[-9, 3, -9], [9, 9, 9]], true);
        let mut ground = world.ground();
        let stone = ground.block_named("stone");
        tell(&mut ground, stone);
        world.log.take().split_off(1)
    };
    let all = ["-1 5 0", "1 5 0", "0 4 0", "0 6 0", "0 5 -1", "0 5 1"];
    let sides = [
        Direction::West,
        Direction::East,
        Direction::Down,
        Direction::Up,
        Direction::North,
        Direction::South,
    ];
    for (place, side) in sides.into_iter().enumerate() {
        let mut others: Vec<String> = all.map(|at| format!("0 update {at} stone")).into();
        let one = others.remove(place);
        let told = heard(&|ground, stone| ground.update_around_but((0, 5, 0), stone, side));
        assert_eq!(told, others);
        let (x, y, z) = side.offset();
        assert_eq!(
            heard(&|ground, stone| ground.update((x, 5 + y, z), stone)),
            [one]
        );
        let shape = format!("0 shape 0 5 0 {}", format!("{side:?}").to_lowercase());
        let told = heard(&|ground, _| ground.shape_one((0, 5, 0), side, STONE, How::ALL));
        assert_eq!(told, [shape]);
    }
}

/// By place and side.
type Answers = HashMap<([i32; 3], String), VecDeque<Option<BlockState>>>;

thread_local! {
    /// What the blocks of a recording wanted to be after their shape updates.
    static WANTED: RefCell<Answers> = RefCell::default();
}

/// Every block answers a shape update as the real one did in the recording.
struct Recorded;

impl Kind for Recorded {
    fn covers(&self, _: &str) -> bool {
        true
    }

    fn shape(
        &self,
        _: &mut Ground<'_>,
        (x, y, z): Cell,
        state: BlockState,
        side: Direction,
        _: BlockState,
    ) -> BlockState {
        let key = ([x, y, z], format!("{side:?}").to_lowercase());
        let wanted = WANTED.with_borrow_mut(|all| all.get_mut(&key)?.pop_front()?);
        wanted.unwrap_or(state)
    }
}

/// `/setblock` and `/fill` with blocks that name only some properties, which ours cannot read yet.
fn run_half_named(stage: &mut Stage, typed: &str) {
    let words: Vec<&str> = typed.split(' ').collect();
    // Drops are switched off with a game rule that ours does not have; nothing here drops an item it knows.
    if words[0] == "gamerule" {
        return;
    }
    let numbers = if words[0] == "fill" { 6 } else { 3 };
    let corners: Vec<i32> = words[1..=numbers]
        .iter()
        .map(|n| n.parse().unwrap())
        .collect();
    let block = words[numbers + 1];
    let state = state_of(&stage.state.config.blocks, block);
    let named = names_of_properties(block);
    let instead = match words.get(numbers + 2) {
        None => Instead::Replace,
        Some(&"strict") => Instead::Strict,
        Some(&"destroy") => Instead::Destroy,
        Some(&"keep") => Instead::Keep,
        Some(other) => panic!("{other}"),
    };
    let world = &mut stage.state.world;
    let (low, high) = (&corners[..3], &corners[numbers - 3..]);
    if low == high {
        world.command_sets((low[0], low[1], low[2]), state, &named, instead);
        return;
    }
    let mut told = Vec::new();
    for z in low[2]..=high[2] {
        for y in low[1]..=high[1] {
            for x in low[0]..=high[0] {
                if instead == Instead::Strict {
                    world.change((x, y, z), state, How::STRICT);
                } else if world.command_puts((x, y, z), state, &named) {
                    told.push((x, y, z));
                }
            }
        }
    }
    for at in told {
        world.command_tells(at, AIR);
    }
}

/// What a command puts: the neighbours have their say, but not about what the command names.
#[test]
fn a_command_puts_the_state_that_the_real_one_puts() {
    for (scene, answers) in [("setblock_states", 666), ("fill_states", 834)] {
        let mut stage = Stage::set(ORDER, scene).with(&[&Recorded]);
        let blocks = stage.state.config.blocks.clone();
        let mut wanted = Answers::new();
        for entry in &stage.recorded.entries {
            if let What::Shape { pos, side, becomes } = &entry.what {
                let state = becomes.as_ref().map(|name| state_of(&blocks, name));
                wanted
                    .entry((*pos, side.clone()))
                    .or_default()
                    .push_back(state);
            }
        }
        assert_eq!(wanted.values().map(VecDeque::len).sum::<usize>(), answers);
        WANTED.set(wanted);
        stage.runs = run_half_named;
        // Dust that is put down works out its arms and its power by itself.
        let dust = std::cell::Cell::new(false);
        stage.check_as(&[], |line| {
            if line.starts_with("0 ") {
                dust.set(line.contains("redstone_wire") && !line.contains("strict"));
            }
            let puts = line.starts_with("1 set ") && line.ends_with(" 258");
            let counts = line.starts_with("0 ") || !dust.get() || puts;
            (counts && !line.contains(" spawn ")).then(|| line.into())
        });
    }
}

#[test]
fn measure_chains() {
    use super::block_tests::timed;
    for scene in ["million", "weights"] {
        for round in 0..4 {
            let mut stage = Stage::set(ORDER, scene).with(&STAND_INS);
            for y in 5..=100 {
                let block = match (scene, y % 2) { ("weights", 0) => "lever[face=floor,facing=north,powered=true]", _ => "rail" };
                stage.run(&format!("fill -32 {y} 10 31 {y} 41 {block} strict"));
            }
            let world = &mut stage.state.world;
            timed(&format!("{scene} chain alone {round}"), || { world.command_sets((-32, 5, 10), AIR, &[], Instead::Replace); });
            timed(&format!("{scene} sending {round}"), || stage.state.send_happened());
        }
    }
    let mut stage = Stage::set(ORDER, "million").with(&STAND_INS);
    timed("1000000 times nothing to send", || (0..1_000_000).for_each(|_| stage.state.send_happened()));
}
