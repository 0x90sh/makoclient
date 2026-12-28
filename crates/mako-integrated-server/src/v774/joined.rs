//! Fences, panes and bars reach to the blocks beside them as soon as they or their neighbour are
//! placed (`placed_joins_1211.rs`, the real client's answers next to every block state).

use mako_physics_v774::{Direction, is_sturdy};
use mako_protocol::v774::play::BlockPos;
use mako_world_v774::{BlockRegistry, BlockState};

use super::placement::{PlacementWorld, beside};

const SIDES: [(Direction, &str); 4] = [
    (Direction::North, "north"),
    (Direction::East, "east"),
    (Direction::South, "south"),
    (Direction::West, "west"),
];

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    WoodenFence,
    NetherBrickFence,
    Pane,
}

fn kind(name: &str) -> Option<Kind> {
    if name == "nether_brick_fence" {
        Some(Kind::NetherBrickFence)
    } else if name.ends_with("_fence") {
        Some(Kind::WoodenFence)
    } else if name.ends_with("glass_pane") || name.ends_with("_bars") {
        Some(Kind::Pane)
    } else {
        None
    }
}

/// These do not take a fence or a pane although their sides are full.
fn never_joins(name: &str) -> bool {
    matches!(
        name,
        "barrier" | "carved_pumpkin" | "jack_o_lantern" | "melon" | "pumpkin"
    ) || name.ends_with("shulker_box")
}

/// Whether a fence or pane reaches to `other`, whose `face` looks at it.
fn reaches(registry: &BlockRegistry, own: Kind, other: BlockState, face: Direction) -> bool {
    let Some(name) = registry.short_name(other) else {
        return false;
    };
    if kind(name) == Some(own) {
        return true;
    }
    if own == Kind::Pane {
        if name.ends_with("_wall") {
            return true;
        }
    } else if name.ends_with("_fence_gate") {
        let across = matches!(face, Direction::North | Direction::South);
        return registry
            .property(other, "facing")
            .is_some_and(|facing| matches!(facing, "north" | "south") != across);
    }
    !never_joins(name) && is_sturdy(registry, other, face)
}

/// Joins the placed cells to their neighbours and the neighbours to them.
pub(super) fn join(
    registry: &BlockRegistry,
    world: &mut dyn PlacementWorld,
    cells: &mut Vec<(BlockPos, BlockState)>,
) {
    for index in 0..cells.len() {
        let (at, mut state) = cells[index];
        let own = registry.short_name(state).and_then(kind);
        for (side, key) in SIDES {
            let there = beside(at, side);
            let known = cells.iter().position(|(cell, _)| *cell == there);
            let Some(other) = known
                .map(|known| cells[known].1)
                .or_else(|| world.block(there.x, there.y, there.z))
            else {
                continue;
            };
            if let Some(own) = own {
                let joined = reaches(registry, own, other, side.opposite());
                let value = if joined { "true" } else { "false" };
                state = registry.with_property(state, key, value).unwrap_or(state);
            }
        }
        cells[index].1 = state;
        for (side, _) in SIDES {
            let there = beside(at, side);
            if cells.iter().any(|(cell, _)| *cell == there) {
                continue;
            }
            let Some(other) = world.block(there.x, there.y, there.z) else {
                continue;
            };
            let Some(kind) = registry.short_name(other).and_then(kind) else {
                continue;
            };
            let joined = reaches(registry, kind, state, side);
            let back = SIDES
                .iter()
                .find(|(direction, _)| *direction == side.opposite())
                .map_or("north", |(_, key)| key);
            let value = if joined { "true" } else { "false" };
            if registry.property(other, back) != Some(value)
                && let Some(changed) = registry.with_property(other, back, value)
            {
                cells.push((there, changed));
            }
        }
    }
}
