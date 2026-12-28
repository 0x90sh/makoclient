//! The world border as a wall (`1.21.11-border`, `-border-more`, `-border-rule` and
//! `-border-side`).

use crate::aabb::Aabb;
use crate::collision::{BlockPhysics, CollisionWorld, FluidState, WorldCollider};

/// Farther away than any world reaches.
const FAR: f64 = 1.0e9;

/// A world with the wall of the world border around it.
pub struct WithBorder<'a, W> {
    pub world: &'a W,
    /// The smallest x and z and the largest x and z inside.
    pub edges: [f64; 4],
}

impl<W: CollisionWorld> CollisionWorld for WithBorder<'_, W> {
    /// The wall stands at whole blocks: with the edge at 5.15 at 6. Around the inside lie eight
    /// boxes and not one, so that who comes diagonally from outside stops at the corner
    /// (`outside_corner`). Who sticks in a box walks through it, as with any block.
    ///
    /// There is no wall for a body whose middle is farther outside than the longer side of the
    /// space its move takes up, or than a block if that is less (`pose_scale_*`, `cross_*`). How far
    /// it falls does not count (`fall_cross_0`).
    fn border_walls(&self, body: &Aabb, motion: [f64; 3], out: &mut Vec<Aabb>) {
        self.world.border_walls(body, motion, out);
        let [min_x, min_z, max_x, max_z] = self.edges;
        let (x, z) = (
            (body.min_x + body.max_x) / 2.0,
            (body.min_z + body.max_z) / 2.0,
        );
        let inside = (x - min_x).min(max_x - x).min(z - min_z).min(max_z - z);
        let moved = body.expand_towards(motion[0], motion[1], motion[2]);
        let reach = (moved.max_x - moved.min_x)
            .max(moved.max_z - moved.min_z)
            .max(1.0);
        if inside > reach || -inside >= reach {
            return;
        }
        let xs = [-FAR, min_x.floor(), max_x.ceil(), FAR];
        let zs = [-FAR, min_z.floor(), max_z.ceil(), FAR];
        for column in 0..3 {
            for row in 0..3 {
                if (column, row) != (1, 1) {
                    out.push(Aabb::new(
                        xs[column],
                        -FAR,
                        zs[row],
                        xs[column + 1],
                        FAR,
                        zs[row + 1],
                    ));
                }
            }
        }
    }

    fn block_physics(&self, x: i32, y: i32, z: i32) -> BlockPhysics {
        self.world.block_physics(x, y, z)
    }

    fn block_boxes(&self, x: i32, y: i32, z: i32, out: &mut Vec<Aabb>) {
        self.world.block_boxes(x, y, z, out);
    }

    fn boxes_of(&self, physics: BlockPhysics, x: i32, y: i32, z: i32, out: &mut Vec<Aabb>) {
        self.world.boxes_of(physics, x, y, z, out);
    }

    fn pick_boxes(&self, x: i32, y: i32, z: i32, out: &mut Vec<Aabb>) {
        self.world.pick_boxes(x, y, z, out);
    }

    fn suffocates(&self, x: i32, y: i32, z: i32) -> bool {
        self.world.suffocates(x, y, z)
    }

    fn is_loaded(&self, chunk_x: i32, chunk_z: i32) -> bool {
        self.world.is_loaded(chunk_x, chunk_z)
    }

    fn fluid_state(&self, x: i32, y: i32, z: i32) -> FluidState {
        self.world.fluid_state(x, y, z)
    }

    fn has_water(&self, x: i32, y: i32, z: i32) -> bool {
        self.world.has_water(x, y, z)
    }

    fn lava_state(&self, x: i32, y: i32, z: i32) -> FluidState {
        self.world.lava_state(x, y, z)
    }

    fn dig_world(&self) -> Option<WorldCollider<'_>> {
        self.world.dig_world()
    }
}
