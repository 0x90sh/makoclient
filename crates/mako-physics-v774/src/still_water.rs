//! Lily pads and frogspawn, which go on top of the water or ice the player looks at instead of
//! against the clicked block.

use crate::aabb::Aabb;
use crate::collision::{BlockPhysics, CollisionWorld, FluidState, WorldCollider};
use crate::raycast::{BlockHit, raycast_pick_block_in};
use crate::support::has_still_water;

/// Whether the item is placed that way.
pub fn floats(item: &str) -> bool {
    matches!(
        item.strip_prefix("minecraft:").unwrap_or(item),
        "lily_pad" | "frogspawn"
    )
}

/// A world whose still water the crosshair hits too.
struct StillWater<'a, W> {
    world: &'a W,
    view: WorldCollider<'a>,
}

impl<W: CollisionWorld> CollisionWorld for StillWater<'_, W> {
    fn block_physics(&self, x: i32, y: i32, z: i32) -> BlockPhysics {
        self.world.block_physics(x, y, z)
    }

    fn block_boxes(&self, x: i32, y: i32, z: i32, out: &mut Vec<Aabb>) {
        self.world.block_boxes(x, y, z, out);
    }

    fn pick_boxes(&self, x: i32, y: i32, z: i32, out: &mut Vec<Aabb>) {
        self.world.pick_boxes(x, y, z, out);
        let still = |y| {
            self.view
                .world
                .block(x, y, z)
                .is_some_and(|state| has_still_water(self.view.registry, state))
        };
        if still(y) {
            let height = if still(y + 1) {
                1.0
            } else {
                f64::from(FluidState::SOURCE.own_height())
            };
            let [x, y, z] = [x, y, z].map(f64::from);
            out.push(Aabb::new(x, y, z, x + 1.0, y + height, z + 1.0));
        }
    }

    fn is_loaded(&self, chunk_x: i32, chunk_z: i32) -> bool {
        self.world.is_loaded(chunk_x, chunk_z)
    }

    fn fluid_state(&self, x: i32, y: i32, z: i32) -> FluidState {
        self.world.fluid_state(x, y, z)
    }
}

/// The block or still water the player looks at.
pub fn raycast_still_water(
    world: &impl CollisionWorld,
    view: WorldCollider<'_>,
    origin: [f64; 3],
    direction: [f64; 3],
    max_distance: f64,
    boxes: &mut Vec<Aabb>,
) -> Option<BlockHit> {
    let world = StillWater { world, view };
    raycast_pick_block_in(&world, origin, direction, max_distance, boxes)
}
