//! Lamps, doors, trapdoors and gates placed next to redstone power are on at once
//! (`placed_around_1211.rs`).

use mako_physics_v774::Direction;
use mako_protocol::v774::play::BlockPos;
use mako_world_v774::{BlockRegistry, BlockState};

use super::around;
use super::placement::{PlacementWorld, beside};

/// In the order of the bits of the power table.
const SIDES: [Direction; 6] = [
    Direction::Down,
    Direction::Up,
    Direction::North,
    Direction::South,
    Direction::West,
    Direction::East,
];

fn read(world: &mut dyn PlacementWorld, at: BlockPos) -> Option<BlockState> {
    world.block(at.x, at.y, at.z)
}

/// Whether something around the cell powers it.
pub(super) fn signal(world: &mut dyn PlacementWorld, at: BlockPos) -> bool {
    SIDES.into_iter().enumerate().any(|(bit, side)| {
        let there = beside(at, side);
        let Some(state) = read(world, there) else {
            return false;
        };
        if around::weak_power(state) & (1 << bit) != 0 {
            return true;
        }
        around::conducts(state)
            && SIDES.into_iter().enumerate().any(|(bit, beyond)| {
                read(world, beside(there, beyond))
                    .is_some_and(|state| around::strong_power(state) & (1 << bit) != 0)
            })
    })
}

pub(super) fn power(
    registry: &BlockRegistry,
    world: &mut dyn PlacementWorld,
    cells: &mut [(BlockPos, BlockState)],
) {
    let Some(&(_, first)) = cells.first() else {
        return;
    };
    let Some(name) = registry.short_name(first) else {
        return;
    };
    let changes: &[(&str, &str)] = if name == "redstone_lamp" {
        &[("lit", "true")]
    } else if ["_door", "_trapdoor", "_fence_gate"]
        .iter()
        .any(|end| name.ends_with(end))
    {
        &[("powered", "true"), ("open", "true")]
    } else {
        return;
    };
    // Either half of a door feels the power.
    if !cells.iter().any(|&(at, _)| signal(world, at)) {
        return;
    }
    for (_, state) in cells {
        if let Some(on) = registry.with_properties(*state, changes) {
            *state = on;
        }
    }
}
