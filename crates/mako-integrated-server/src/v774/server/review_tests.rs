use mako_physics_v774::Direction;
use mako_world_v774::AIR;

use super::block_tests::{Stage, state_of};
use super::*;
use crate::v774::block_ticks::{Cell, Ground, Kind};
use crate::v774::items::Rng;

fn known(line: &str) -> bool {
    !line.contains(" spawn ") || line.contains("item torch ")
}

/// `/fill` as a player types it, in the scene of the package for supports.
#[test]
fn review_whole_boxes() {
    Stage::set("1.21.11-supports", "whole_boxes").check_lines(&[], known);
}

/// The ways of `/setblock` and a `/fill` as a player types them, before the sand comes.
#[test]
fn review_commands() {
    Stage::set("1.21.11-block-base", "commands")
        .until(19)
        .check_lines(&[], known);
}

fn stage() -> Stage {
    Stage::set("1.21.11-block-base", "commands")
}

fn torches(state: &State) -> i32 {
    let torch = state.config.items.index("minecraft:torch").unwrap();
    let all = state.items.iter().map(|item| &item.stack);
    all.filter(|stack| stack.item_id == i32::from(torch))
        .map(|stack| stack.count)
        .sum()
}

/// The blast has rolled an item for the torch, as `Mobs::explode` does for every block it takes.
#[test]
fn review_a_blast_gives_one_torch_for_one_torch() {
    let mut state = stage().state;
    let blocks = state.config.blocks.clone();
    let (stone, torch) = (state_of(&blocks, "stone"), state_of(&blocks, "torch"));
    assert!(state.world.set_block(3, 10, 3, stone) && state.world.set_block(3, 11, 3, torch));
    let item = state.config.items.index("minecraft:torch").unwrap();
    let stack = Slot {
        count: 1,
        item_id: i32::from(item),
        ..Slot::empty()
    };
    let drop = ItemDrop::out_of((3, 11, 3), stack, &mut Rng::new(1));
    state.apply_mob_output(MobOutput {
        blocks: vec![([3, 10, 3], AIR), ([3, 11, 3], AIR)],
        drops: vec![drop],
        ..MobOutput::default()
    });
    assert_eq!(torches(&state), 1);
}

#[test]
fn review_fill_with_air_destroy_takes_water_away() {
    let mut stage = stage();
    let water = state_of(&stage.state.config.blocks.clone(), "water");
    for (at, command) in [
        (3, "setblock 3 10 3 air destroy"),
        (5, "fill 5 10 3 5 10 3 air destroy"),
    ] {
        assert!(stage.state.world.set_block(at, 10, 3, water));
        stage.run(command);
        assert_eq!(stage.state.world.block(at, 10, 3), Some(AIR), "{command}");
    }
}

struct Halves;

impl Kind for Halves {
    fn covers(&self, name: &str) -> bool {
        name == "oak_door"
    }

    fn shape(
        &self,
        ground: &mut Ground<'_>,
        _: Cell,
        state: BlockState,
        side: Direction,
        beside: BlockState,
    ) -> BlockState {
        let lower = ground.registry().property(state, "half") == Some("lower");
        let other = if lower {
            Direction::Up
        } else {
            Direction::Down
        };
        if side == Direction::Down && beside == AIR
            || side == other && !ground.is(beside, "oak_door") && !lower
        {
            AIR
        } else {
            state
        }
    }
}

/// What the package for supports wants to build with the base.
#[test]
fn review_a_door_without_ground_gives_one_door() {
    let mut state = stage().with(&[&Halves]).state;
    let blocks = state.config.blocks.clone();
    for (y, name) in [
        (10, "stone"),
        (11, "oak_door[half=lower]"),
        (12, "oak_door[half=upper]"),
    ] {
        assert!(state.world.set_block(3, y, 3, state_of(&blocks, name)));
    }
    state.set_block(BlockPos { x: 3, y: 10, z: 3 }, AIR);
    assert_eq!(state.world.block(3, 12, 3), Some(AIR));
    let doors: i32 = state.items.iter().map(|item| item.stack.count).sum();
    assert_eq!(doors, 1);
}
