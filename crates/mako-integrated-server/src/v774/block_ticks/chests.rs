use mako_physics_v774::Direction;
use mako_world_v774::BlockState;

use super::{Cell, Ground, Kind, supports};
use crate::v774::doubled;

/// Half a chest without the other is a whole one again, whoever took the other away
/// (`1.21.11-double-chests`).
pub(super) struct Chests;

impl Kind for Chests {
    fn covers(&self, name: &str) -> bool {
        doubled::is_chest(name)
    }

    fn shape(
        &self,
        ground: &mut Ground<'_>,
        at: Cell,
        state: BlockState,
        side: Direction,
        beside: BlockState,
    ) -> BlockState {
        if doubled::loses_partner(ground.registry(), state, side, beside) {
            return ground.with(state, "type", "single");
        }
        supports::after_shape(ground, at, state, side)
    }
}
