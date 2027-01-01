//! Recorded scenes of the real server with waiting ticks, played by ours.

use std::cell::Cell as Kept;

use super::block_tests::{Hand, Stage};
use super::*;
use crate::v774::block_ticks::{Block, Cell, Fluid, Ground, Kind, Priority};

const CHANGES: &str = "1.21.11-block-changes";
const BASE: &str = "1.21.11-block-base";
const ORDER: &str = "1.21.11-block-order";

#[test]
fn sand_falls_two_ticks_after_its_support_is_gone() {
    Stage::set(CHANGES, "sand_support").check(&[]);
}

#[test]
fn a_button_comes_out_by_itself_and_not_when_it_is_gone() {
    let hands = [(11, Hand::Use([0, 4, 2])), (26, Hand::Use([-2, 4, 2]))];
    Stage::set(BASE, "button_alone").check(&hands);
}

/// A tick waits for a block at a place. Who asks twice gets one, and another block there gets its own.
#[test]
fn a_tick_waits_for_one_block_at_one_place() {
    Stage::set(BASE, "asked_twice").check(&[]);
}

#[test]
fn commands_tell_the_neighbours_as_in_the_real_game() {
    // Then comes a `/clone`.
    Stage::set(BASE, "commands").until(44).check(&[]);
}

/// Nobody gets round the limit, and what is left runs in the next tick.
#[test]
fn no_more_ticks_run_at_once_than_in_the_real_game() {
    Stage::set(BASE, "flood").check(&[]);
}

/// Asks for its tick when a block of redstone comes beside it, before all that is `normal`.
struct Repeaters;

impl Kind for Repeaters {
    fn covers(&self, name: &str) -> bool {
        name == "repeater"
    }

    fn update(&self, ground: &mut Ground<'_>, at: Cell, state: BlockState, from: Block) {
        if from == ground.block_named("redstone_block") {
            ground.ask(at, state, 2, Priority::High);
        }
    }

    fn tick(&self, ground: &mut Ground<'_>, at: Cell, state: BlockState) {
        let on = ground.with(state, "powered", "true");
        ground.set(at, on, How::SHAPES);
    }
}

/// Goes out four ticks after something changed beside it.
struct Lamps;

impl Kind for Lamps {
    fn covers(&self, name: &str) -> bool {
        name == "redstone_lamp"
    }

    fn update(&self, ground: &mut Ground<'_>, at: Cell, state: BlockState, _: Block) {
        if ground.registry().property(state, "lit") == Some("true") {
            ground.ask(at, state, 4, Priority::Normal);
        }
    }

    fn tick(&self, ground: &mut Ground<'_>, at: Cell, state: BlockState) {
        let out = ground.with(state, "lit", "false");
        ground.set(at, out, How::SHAPES);
    }
}

/// Which ticks run when, and in which order: with two priorities, with ticks left over by the limit and over
/// several chunks. Only the lines of the ticks are compared, each with its game tick.
#[test]
fn due_ticks_run_in_the_order_of_the_real_game() {
    for scene in ["flood_order", "leftover_chunks", "check_ticks"] {
        let stage = Stage::set(ORDER, scene).with(&[&Repeaters, &Lamps]);
        let now = Kept::new(0);
        stage.check_as(&[], |line| {
            if let Some(tick) = line.strip_prefix('@') {
                now.set(tick.parse().unwrap());
            }
            line.contains(" run ")
                .then(|| format!("{}: {line}", now.get()))
        });
    }
}

/// Asks for a tick of water where it stands.
struct Wet;

impl Kind for Wet {
    fn covers(&self, name: &str) -> bool {
        name == "stone"
    }

    fn tick(&self, ground: &mut Ground<'_>, at: Cell, _: BlockState) {
        ground.ask_fluid(at, Fluid::Water, 5);
    }
}

/// Water that is due still waits while the blocks run, so asking again gives it nothing (`fluid_taken`,
/// tick 10). It runs in the same game tick, after them.
#[test]
fn fluids_are_taken_when_the_blocks_have_run() {
    let mut stage = Stage::set(ORDER, "fluid_taken").with(&[&Wet]);
    let world = &mut stage.state.world;
    let at = (0, 4, 4);
    let mut ground = world.ground();
    let stone = ground.block(at).unwrap();
    assert!(ground.is(stone, "stone"));
    ground.ask_fluid(at, Fluid::Water, 1);
    ground.ask(at, stone, 1, Priority::Normal);
    world.log.start([[-2, 2, 3], [3, 6, 7]], true);
    for _ in 0..6 {
        world.log.tick_starts();
        world.tick_blocks(&|_| true, 0);
        world.log.close();
    }
    let lines = [
        "@1",
        "0 tick",
        "1 run 0 4 4 stone",
        "2 ask_fluid 0 4 4 water 5 normal waits",
        "1 run_fluid 0 4 4 water",
    ];
    assert_eq!(world.log.take(), lines);
}

/// A chunk that nobody is near goes out of the memory, but not while something waits in it.
#[test]
fn a_chunk_stays_while_something_waits_in_it() {
    let mut stage = Stage::set(ORDER, "fluid_taken");
    let world = &mut stage.state.world;
    let at = (1000, -61, 1000);
    let grass = world.block(at.0, at.1, at.2).unwrap();
    world.ground().ask(at, grass, 1, Priority::Normal);
    world.evict_far(&[(0, 0)], 4);
    assert!(world.loaded_block(at).is_some());
    world.tick_blocks(&|_| true, 0);
    world.evict_far(&[(0, 0)], 4);
    assert!(world.loaded_block(at).is_none());
}

/// The lower half of a door leaves the item for both, the upper one nothing.
#[test]
fn two_halves_leave_one_item() {
    let mut stage = Stage::set(ORDER, "fluid_taken");
    let door = "facing=north,hinge=left,open=false,powered=false";
    for (half, left) in [("lower", 1), ("upper", 0)] {
        stage.run(&format!(
            "setblock 0 5 5 oak_door[{door},half={half}] strict"
        ));
        let world = &mut stage.state.world;
        assert!(world.ground().break_block((0, 5, 5), true));
        assert_eq!(world.take_happened().drops.len(), left, "{half}");
    }
}
