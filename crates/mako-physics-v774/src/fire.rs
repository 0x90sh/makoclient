//! Where flint and steel and fire charges light a fire, and which one. Measured with a click on every
//! block of the game (`1.21.11-block-use-probe`, `1.21.11-fire-probe`).

use mako_world_v774::{BlockRegistry, BlockState};

use crate::raycast::Direction;
use crate::support::is_sturdy;

const SIDES: [(&str, [i32; 3]); 5] = [
    ("north", [0, 0, -1]),
    ("south", [0, 0, 1]),
    ("west", [-1, 0, 0]),
    ("east", [1, 0, 0]),
    ("up", [0, 1, 0]),
];

/// The fire that is lit at `at`: on ground that carries it, or on the sides of blocks that burn.
pub fn lit_fire(
    registry: &BlockRegistry,
    block: impl Fn([i32; 3]) -> Option<BlockState>,
    at: [i32; 3],
) -> Option<BlockState> {
    if !registry.is_air(block(at)?) {
        return None;
    }
    let beside = |[dx, dy, dz]: [i32; 3]| block([at[0] + dx, at[1] + dy, at[2] + dz]);
    let ground = beside([0, -1, 0])?;
    if matches!(registry.short_name(ground), Some("soul_sand" | "soul_soil")) {
        return registry.default_state("minecraft:soul_fire");
    }
    let fire = registry.default_state("minecraft:fire")?;
    if is_sturdy(registry, ground, Direction::Up) || burns(registry, ground) {
        return Some(fire);
    }
    let burning = SIDES.map(|(side, step)| {
        let burns = beside(step).is_some_and(|state| burns(registry, state));
        (side, if burns { "true" } else { "false" })
    });
    burning
        .iter()
        .any(|(_, burns)| *burns == "true")
        .then(|| registry.with_properties(fire, &burning))?
}

/// Whether fire holds on to the side of the block.
fn burns(registry: &BlockRegistry, state: BlockState) -> bool {
    registry.property(state, "waterlogged") != Some("true")
        && registry
            .short_name(state)
            .is_some_and(|name| BURNING.contains(&name))
}

const BURNING: [&str; 1] = ["oak_planks"];
