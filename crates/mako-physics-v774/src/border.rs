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
    /// it falls does not count (`fall_cross_0`). From inside it is there from twice that on: it
    /// stops nobody yet, but no step below the epsilon is made any more (run 52327558739, fitted as
    /// `a * size + b`: `a` 1.98 to 2.03, `b` -0.08 to 0.04, and at least 2.0 to 2.05 blocks).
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
        if inside >= 2.0 * reach || -inside >= reach {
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

#[cfg(test)]
mod tests {
    use super::*;

    struct Empty;

    impl CollisionWorld for Empty {
        fn block_physics(&self, _x: i32, _y: i32, _z: i32) -> BlockPhysics {
            BlockPhysics::AIR
        }

        fn block_boxes(&self, _x: i32, _y: i32, _z: i32, _out: &mut Vec<Aabb>) {}

        fn is_loaded(&self, _chunk_x: i32, _chunk_z: i32) -> bool {
            true
        }
    }

    fn walls(edges: [f64; 4], width: f64, z: f64, motion: [f64; 3]) -> Vec<Aabb> {
        let half = width / 2.0;
        let body = Aabb::new(0.5 - half, 4.0, z - half, 0.5 + half, 5.8, z + half);
        let mut out = Vec::new();
        WithBorder {
            world: &Empty,
            edges,
        }
        .border_walls(&body, motion, &mut out);
        out
    }

    #[test]
    fn whoever_is_far_enough_outside_has_no_wall() {
        let edges = [-3.0, -3.0, 4.0, 4.0];
        // `pose_scale_half`, `_1`, `_2` and `_3`: the last place with and the first without a wall.
        for (width, with, without) in [
            (0.3, 4.99, 5.01),
            (0.6, 4.98, 5.02),
            (1.2, 5.19, 5.21),
            (1.8, 5.79, 5.81),
        ] {
            assert!(!walls(edges, width, with, [0.0; 3]).is_empty(), "{width}");
            assert!(walls(edges, width, without, [0.0; 3]).is_empty(), "{width}");
        }
        // A move makes the body longer (`cross_*`), a fall does not (`fall_cross_0`).
        assert!(!walls(edges, 0.6, 5.3, [0.0, 0.0, -1.0]).is_empty());
        assert!(walls(edges, 0.6, 5.7, [0.0, 0.0, -1.0]).is_empty());
        assert!(walls(edges, 0.6, 5.31, [0.0, -3.0, -0.5]).is_empty());
    }

    /// Bodies that fly along an edge which comes closer by 0.05 a tick, at a yaw whose sine is not
    /// quite zero (run 52327558739): width, step, and the distance inside at the last tick with
    /// the tiny step to the side and at the first one without it.
    #[test]
    fn from_inside_the_wall_is_there_at_twice_the_distance() {
        for (width, step, without, with) in [
            (0.6, 0.2178, 2.0490, 1.9990),
            (1.2, 0.2178, 2.8490, 2.7990),
            (1.8, 0.2178, 4.0490, 3.9990),
            (0.6, 0.5444, 2.2990, 2.2490),
            (1.8, 0.5444, 4.6990, 4.6490),
            (0.3, 1.0889, 2.7990, 2.7490),
            (0.6, 1.0889, 3.3990, 3.3490),
            (1.8, 1.0887, 5.7990, 5.7490),
        ] {
            let motion = [6.7e-17, 0.0, -step];
            let edges = |inside: f64| [0.5 - inside, -100.0, 300.0, 100.0];
            assert!(walls(edges(without), width, 0.5, motion).is_empty());
            assert!(!walls(edges(with), width, 0.5, motion).is_empty());
        }
    }

    #[test]
    fn the_wall_stands_at_whole_blocks_and_has_corners() {
        let out = walls([-3.2, -3.2, 4.15, 4.15], 0.6, 4.0, [0.0, 0.0, 1.0]);
        assert_eq!(out.len(), 8);
        let inside = Aabb::new(-4.0, -500.0, -4.0, 5.0, 500.0, 5.0);
        assert!(out.iter().all(|wall| !wall.intersects(&inside)));
        let corner = Aabb::new(5.1, 4.0, 5.1, 5.2, 5.8, 5.2);
        assert!(out.iter().any(|wall| wall.intersects(&corner)));
    }

    #[test]
    fn a_border_that_is_no_number_does_no_harm() {
        for edges in [[f64::NAN; 4], [f64::INFINITY; 4], [f64::MAX; 4]] {
            assert!(walls(edges, 0.6, 0.5, [0.1; 3]).len() <= 8);
        }
    }
}
