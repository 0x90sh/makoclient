//! What a placed block does to the blocks beside it. Only the two cases that the recorded clicks on
//! blocks that answer show (`1.21.11-block-answers`); all others are still missing.

use mako_physics_v774::{Direction, is_sturdy, wire_is_alone, wire_state};
use mako_protocol::v774::play::BlockPos;
use mako_world_v774::{AIR, BlockState};

use super::{Output, Session, SessionError};
use crate::v774::placement::{PlacementWorld, beside};
use crate::v774::powered::signal;
use crate::v774::world::ServerWorld;

const WALLS: [(&str, Direction); 4] = [
    ("north", Direction::North),
    ("south", Direction::South),
    ("west", Direction::West),
    ("east", Direction::East),
];

/// The world without one block, so that dust does not find its own power around it.
struct Without<'a> {
    world: &'a mut ServerWorld,
    at: BlockPos,
}

impl PlacementWorld for Without<'_> {
    fn block(&mut self, x: i32, y: i32, z: i32) -> Option<BlockState> {
        if (BlockPos { x, y, z }) == self.at {
            return Some(AIR);
        }
        self.world.block(x, y, z)
    }
}

impl Session {
    pub(super) fn settle_beside(
        &mut self,
        placed: BlockPos,
        state: BlockState,
        world: &mut ServerWorld,
        out: &mut Output,
    ) -> Result<(), SessionError> {
        if !mako_physics_v774::rv::on(29) {
            self.settle_dust(beside(placed, Direction::Down), world, out)?;
        }
        for (facing, side) in WALLS {
            let at = beside(placed, side);
            self.settle_bell(at, facing, side, state, world, out)?;
        }
        Ok(())
    }

    /// Dust under a placed block takes its shape again and loses power that comes from nowhere.
    fn settle_dust(
        &mut self,
        pos: BlockPos,
        world: &mut ServerWorld,
        out: &mut Output,
    ) -> Result<(), SessionError> {
        let blocks = self.config.blocks.clone();
        let Some(state) = world.block(pos.x, pos.y, pos.z) else {
            return Ok(());
        };
        let dot = WALLS
            .iter()
            .all(|(side, _)| blocks.property(state, side) == Some("none"));
        if blocks.short_name(state) != Some("redstone_wire") || dot {
            return Ok(());
        }
        let at = [pos.x, pos.y, pos.z];
        let alone = wire_is_alone(&blocks, |x, y, z| world.block(x, y, z), at);
        let power = if alone
            && !mako_physics_v774::rv::on(11)
            && (mako_physics_v774::rv::on(10)
                || !signal(
                    &mut Without {
                        world: &mut *world,
                        at: pos,
                    },
                    pos,
                )) {
            "0"
        } else {
            blocks.property(state, "power").unwrap_or("0")
        };
        match wire_state(&blocks, |x, y, z| world.block(x, y, z), at, power) {
            Some(settled) if settled != state => self.change_block(pos, settled, world, out),
            _ => Ok(()),
        }
    }

    /// A bell on one wall hangs between two when the other side gets one as well.
    fn settle_bell(
        &mut self,
        pos: BlockPos,
        facing: &str,
        side: Direction,
        placed: BlockState,
        world: &mut ServerWorld,
        out: &mut Output,
    ) -> Result<(), SessionError> {
        let blocks = self.config.blocks.clone();
        let Some(state) = world.block(pos.x, pos.y, pos.z) else {
            return Ok(());
        };
        let between = blocks.short_name(state) == Some("bell")
            && blocks.property(state, "attachment") == Some("single_wall")
            && (blocks.property(state, "facing") == Some(facing) || mako_physics_v774::rv::on(13))
            && (is_sturdy(&blocks, placed, side) || mako_physics_v774::rv::on(12));
        match blocks.with_property(state, "attachment", "double_wall") {
            Some(hung) if between => self.change_block(pos, hung, world, out),
            _ => Ok(()),
        }
    }
}
