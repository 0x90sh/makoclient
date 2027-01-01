//! The world of this server as the shared physics of dropped items and orbs sees it.

use std::cell::RefCell;

use mako_physics_v774::collision::push_block_boxes;
use mako_physics_v774::{Aabb, BlockPhysics, BlockPhysicsTable, CollisionWorld, FluidState};
use mako_world_v774::{BlockRegistry, BlockState};

use super::world::ServerWorld;

/// Above and below the world there is air. A column that is missing is made.
pub struct ItemWorld<'a> {
    world: RefCell<&'a mut ServerWorld>,
    blocks: &'a BlockRegistry,
    table: &'a BlockPhysicsTable,
}

impl<'a> ItemWorld<'a> {
    pub fn new(
        world: &'a mut ServerWorld,
        blocks: &'a BlockRegistry,
        table: &'a BlockPhysicsTable,
    ) -> Self {
        Self {
            world: RefCell::new(world),
            blocks,
            table,
        }
    }

    fn block(&self, x: i32, y: i32, z: i32) -> Option<BlockState> {
        self.world.borrow_mut().block(x, y, z)
    }
}

impl CollisionWorld for ItemWorld<'_> {
    fn block_physics(&self, x: i32, y: i32, z: i32) -> BlockPhysics {
        self.block(x, y, z).map_or(BlockPhysics::AIR, |state| {
            self.table.get(self.blocks, state)
        })
    }

    fn block_boxes(&self, x: i32, y: i32, z: i32, out: &mut Vec<Aabb>) {
        self.boxes_of(self.block_physics(x, y, z), x, y, z, out);
    }

    fn boxes_of(&self, physics: BlockPhysics, x: i32, y: i32, z: i32, out: &mut Vec<Aabb>) {
        push_block_boxes(physics, x, y, z, out);
    }

    fn is_loaded(&self, _chunk_x: i32, _chunk_z: i32) -> bool {
        true
    }

    fn fluid_state(&self, x: i32, y: i32, z: i32) -> FluidState {
        self.block(x, y, z).map_or(FluidState::NONE, |state| {
            self.table.fluid(self.blocks, state)
        })
    }

    fn lava_state(&self, x: i32, y: i32, z: i32) -> FluidState {
        self.block(x, y, z).map_or(FluidState::NONE, |state| {
            self.table.lava(self.blocks, state)
        })
    }
}
