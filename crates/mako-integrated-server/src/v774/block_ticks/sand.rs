use mako_physics_v774::Direction;
use mako_world_v774::BlockState;

use super::{Cell, Ground, How, Kind, Priority, beside};

const DELAY: u32 = 2;
/// `1.21.11-supports`, `falling`.
const EGG_DELAY: u32 = 5;

/// Blocks that fall when nothing is below them. They look some ticks after any change beside them
/// (`sand_support`).
pub(super) struct Sand;

fn ask(ground: &mut Ground<'_>, at: Cell, state: BlockState) {
    let egg = ground.is(state, "dragon_egg");
    let delay = if egg { EGG_DELAY } else { DELAY };
    ground.ask(at, state, delay, Priority::Normal);
}

impl Kind for Sand {
    fn covers(&self, name: &str) -> bool {
        matches!(
            name,
            "sand"
                | "red_sand"
                | "gravel"
                | "anvil"
                | "chipped_anvil"
                | "damaged_anvil"
                | "dragon_egg"
        ) || name.ends_with("_concrete_powder")
    }

    fn placed(&self, ground: &mut Ground<'_>, at: Cell, state: BlockState, _: BlockState, _: How) {
        ask(ground, at, state);
    }

    fn shape(
        &self,
        ground: &mut Ground<'_>,
        at: Cell,
        state: BlockState,
        _: Direction,
        _: BlockState,
    ) -> BlockState {
        ask(ground, at, state);
        state
    }

    fn tick(&self, ground: &mut Ground<'_>, at: Cell, state: BlockState) {
        let below = beside(at, Direction::Down);
        let falls = match ground.block(below) {
            Some(below) => ground.registry().is_replaceable(below),
            None => ground.is_below_the_world(below),
        };
        if falls {
            ground.fall(at, state);
        }
    }
}
