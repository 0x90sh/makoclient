//! Lily pads and frogspawn, which go on top of the water or ice the player looks at instead of
//! against the clicked block, and buckets and bottles, which take the liquid the player looks at.

use crate::aabb::Aabb;
use crate::collision::{BlockPhysics, CollisionWorld, FluidState, WorldCollider};
use crate::raycast::{BlockHit, raycast_pick_block_in};
use crate::support::has_still_water;
use mako_world_v774::{BlockRegistry, BlockState};

/// Whether the item is placed that way.
pub fn floats(item: &str) -> bool {
    matches!(
        item.strip_prefix("minecraft:").unwrap_or(item),
        "lily_pad" | "frogspawn"
    )
}

/// A world whose still liquids the crosshair hits too.
struct StillLiquid<'a, W, B> {
    world: &'a W,
    registry: &'a BlockRegistry,
    block: B,
    hits: fn(&BlockRegistry, BlockState) -> bool,
}

/// Whether a bucket finds a source here.
fn is_source(registry: &BlockRegistry, state: BlockState) -> bool {
    has_still_water(registry, state)
        || registry.short_name(state) == Some("lava")
            && registry.property(state, "level") == Some("0")
}

impl<W: CollisionWorld, B: Fn([i32; 3]) -> Option<BlockState>> CollisionWorld
    for StillLiquid<'_, W, B>
{
    fn block_physics(&self, x: i32, y: i32, z: i32) -> BlockPhysics {
        self.world.block_physics(x, y, z)
    }

    fn block_boxes(&self, x: i32, y: i32, z: i32, out: &mut Vec<Aabb>) {
        self.world.block_boxes(x, y, z, out);
    }

    fn pick_boxes(&self, x: i32, y: i32, z: i32, out: &mut Vec<Aabb>) {
        self.world.pick_boxes(x, y, z, out);
        let still =
            |y| (self.block)([x, y, z]).is_some_and(|state| (self.hits)(self.registry, state));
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
    let world = StillLiquid {
        world,
        registry: view.registry,
        block: |[x, y, z]: [i32; 3]| view.world.block(x, y, z),
        hits: has_still_water,
    };
    raycast_pick_block_in(&world, origin, direction, max_distance, boxes)
}

/// The block or liquid source the player looks at with a bucket or a bottle. `block` knows what the
/// clicks of this tick already changed (`twice_two`).
pub fn raycast_source(
    world: &impl CollisionWorld,
    registry: &BlockRegistry,
    block: impl Fn([i32; 3]) -> Option<BlockState>,
    origin: [f64; 3],
    direction: [f64; 3],
    max_distance: f64,
    boxes: &mut Vec<Aabb>,
) -> Option<BlockHit> {
    let world = StillLiquid {
        world,
        registry,
        block,
        hits: is_source,
    };
    raycast_pick_block_in(&world, origin, direction, max_distance, boxes)
}
