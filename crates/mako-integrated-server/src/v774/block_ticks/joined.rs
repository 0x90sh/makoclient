use mako_physics_v774::Direction;
use mako_protocol::v774::play::BlockPos;
use mako_world_v774::BlockState;

use super::{Cell, Ground, Kind, supports};
use crate::v774::joined::{self, Joined};

/// Fences, walls, half chests and the like look at the neighbour that changed (`1.21.11-supports`).
impl Kind for Joined {
    fn covers(&self, name: &str) -> bool {
        Self::of(name) == Some(*self)
    }

    fn shape(
        &self,
        ground: &mut Ground<'_>,
        at: Cell,
        state: BlockState,
        side: Direction,
        _: BlockState,
    ) -> BlockState {
        let held = supports::after_shape(ground, at, state, side);
        if held != state {
            return held;
        }
        let mut boxes = std::mem::take(&mut ground.world.ticks.boxes);
        let look = &mut |BlockPos { x, y, z }| ground.block((x, y, z));
        let (x, y, z) = at;
        let there = (BlockPos { x, y, z }, state);
        let registry = ground.registry();
        let wanted = joined::after_shape(*self, registry, None, look, there, side, &mut boxes);
        ground.world.ticks.boxes = boxes;
        wanted
    }
}
