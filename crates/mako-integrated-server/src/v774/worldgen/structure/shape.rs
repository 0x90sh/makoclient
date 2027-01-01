//! What the blocks of a template take from their surroundings once the template stands, whatever
//! the template says: water, and the shape of stairs, fences, walls and bars. Many stairs in ships
//! are stored with an old shape, and all fences alone.
//!
//! The shapes come from the rules for placed blocks (`joined.rs`, `placement.rs`). The water was
//! measured on real ships (run 53187994905). With both every block of 127 ships is the real one
//! (run 53206625698).

use mako_protocol::v774::play::BlockPos;
use mako_world_v774::{BlockRegistry, BlockState};

use super::super::super::joined::shaped;
use super::super::super::placement::PlacementWorld;
use super::site::Site;

pub const WATER: &str = "minecraft:water[level=0]";
const DRY: &str = "waterlogged=false";
const FILLED: &str = "waterlogged=true";

struct View<'a, S> {
    registry: &'a BlockRegistry,
    site: &'a S,
}

impl<S: Site> PlacementWorld for View<'_, S> {
    fn block(&mut self, x: i32, y: i32, z: i32) -> Option<BlockState> {
        self.registry.state_by_name(self.site.block([x, y, z])?)
    }
}

fn takes_water(state: &str) -> bool {
    state.contains(DRY) && !state.contains("type=double")
}

/// The text of a block set into a cell that holds `before`.
pub fn soaked(state: String, before: Option<&str>) -> String {
    if before == Some(WATER) && takes_water(&state) {
        state.replace(DRY, FILLED)
    } else {
        state
    }
}

/// Water runs into the placed blocks from above and from the sides, and on from there.
pub fn soak(site: &mut impl Site, placed: &[[i32; 3]]) {
    let mut again = true;
    while again {
        again = false;
        for &at in placed {
            let Some(state) = site.block(at).filter(|s| takes_water(s)) else {
                continue;
            };
            let [x, y, z] = at;
            let wet = [
                [x, y + 1, z],
                [x + 1, y, z],
                [x - 1, y, z],
                [x, y, z + 1],
                [x, y, z - 1],
            ]
            .iter()
            .any(|&from| {
                site.block(from)
                    .is_some_and(|b| b == WATER || b.contains(FILLED))
            });
            if wet {
                let filled = state.replace(DRY, FILLED);
                site.set(at, &filled);
                again = true;
            }
        }
    }
}

/// The lower half of a door goes by the upper one: 65 of 65 doors of real ships (run 53197302393).
fn door(registry: &BlockRegistry, above: Option<BlockState>, lower: BlockState) -> BlockState {
    let same = above.filter(|&a| registry.block_name(a) == registry.block_name(lower));
    let (Some(upper), Some("lower"), Some(_)) = (
        same,
        registry.property(lower, "half"),
        registry.property(lower, "hinge"),
    ) else {
        return lower;
    };
    ["facing", "hinge", "open"]
        .iter()
        .fold(lower, |state, key| {
            registry
                .property(upper, key)
                .and_then(|value| registry.with_property(state, key, value))
                .unwrap_or(state)
        })
}

/// The cells next to these blocks that lie in another chunk.
pub fn across(placed: &[[i32; 3]]) -> Vec<[i32; 3]> {
    let chunk = |[x, _, z]: [i32; 3]| (x >> 4, z >> 4);
    placed
        .iter()
        .flat_map(|&at| {
            let [x, y, z] = at;
            [[x + 1, y, z], [x - 1, y, z], [x, y, z + 1], [x, y, z - 1]]
                .into_iter()
                .filter(move |&other| chunk(other) != chunk(at))
        })
        .collect()
}

/// Gives these blocks the shape their neighbours ask for. Stairs come first: a fence reaches to
/// their back, which an old corner shape would hide.
pub fn join(registry: &BlockRegistry, site: &mut impl Site, cells: &[[i32; 3]]) {
    for stairs in [true, false] {
        for &at in cells {
            let [x, y, z] = at;
            let mut view = View { registry, site };
            let Some(state) = view.block(x, y, z) else {
                continue;
            };
            let is_stairs = registry
                .short_name(state)
                .is_some_and(|name| name.ends_with("_stairs"));
            if is_stairs != stairs {
                continue;
            }
            let new = shaped(registry, &mut view, BlockPos { x, y, z }, state);
            let new = door(registry, view.block(x, y + 1, z), new);
            if new != state
                && let Some(text) = registry.state_name(new)
            {
                site.set(at, &text);
            }
        }
    }
}
