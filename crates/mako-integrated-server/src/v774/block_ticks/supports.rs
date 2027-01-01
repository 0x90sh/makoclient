//! Blocks that need something to hold them.

use mako_physics_v774::Direction;
use mako_world_v774::BlockState;

use super::{Cell, Ground};

/// What a shape update from `side` does to a block that needs something to hold it: `state` as it is, `AIR`,
/// or the same block with one side less. Every block is asked, also one without a family.
///
/// Only the torches (`torches.rs`) know yet what holds them.
pub(super) fn after_shape(
    _ground: &mut Ground<'_>,
    _at: Cell,
    state: BlockState,
    _side: Direction,
) -> BlockState {
    state
}
