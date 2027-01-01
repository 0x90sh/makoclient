use mako_physics_v774::{Direction, Spot};
use mako_world_v774::{AIR, BlockState};

use super::{Cell, Ground, Kind, beside, side_named, supports};

/// Torches of all kinds. They look only when something changes on the side that holds them.
pub(super) struct Torches;

impl Kind for Torches {
    fn covers(&self, name: &str) -> bool {
        name == "torch" || name.ends_with("_torch")
    }

    fn shape(
        &self,
        ground: &mut Ground<'_>,
        at: Cell,
        state: BlockState,
        side: Direction,
        _: BlockState,
    ) -> BlockState {
        let facing = ground.registry().property(state, "facing");
        let held_on = facing
            .and_then(side_named)
            .map_or(Direction::Down, Direction::opposite);
        // Nobody knows what stands in land that is not loaded.
        let unknown = ground.block(beside(at, side)).is_none() && !super::fault(63);
        let side = if super::fault(62) { held_on } else { side };
        if side != held_on || unknown {
            return supports::after_shape(ground, at, state, side);
        }
        let mut spot = Spot {
            registry: ground.registry(),
            tags: None,
            block_at: |x, y, z| ground.block((x, y, z)),
            at: [at.0, at.1, at.2],
            light: 0..=15,
            face: side,
        };
        if spot.held_from(state, side) {
            state
        } else {
            AIR
        }
    }
}
