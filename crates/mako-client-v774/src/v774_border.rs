//! What the world border does to the own player (`1.21.11-border`): it is a wall, and blocks beyond
//! it cannot be dug or used. Entities beyond it can be hit.

use mako_physics_v774::Aabb;
use mako_world_v774::WorldBorder;

/// Farther away than any world reaches.
const FAR: f64 = 1.0e9;
/// A player nearer than this to the wall gets its boxes, more than any move of a tick.
const NEAR: f64 = 64.0;

/// Adds the wall as boxes. It stands at whole blocks: with the edge at 5.15 at 6. Around the inside
/// lie eight boxes and not one, so that who comes diagonally from outside stops at the corner
/// (`outside_corner`). Who sticks in a box walks through it, as with any block.
pub fn add_walls(border: &WorldBorder, [x, z]: [f64; 2], boxes: &mut Vec<Aabb>) {
    let [min_x, min_z, max_x, max_z] = border.edges(0.0);
    let (xs, zs) = (
        [-FAR, min_x.floor(), max_x.ceil(), FAR],
        [-FAR, min_z.floor(), max_z.ceil(), FAR],
    );
    let away = |at: f64, side: [f64; 4]| (at - side[1]).abs().min((at - side[2]).abs());
    if away(x, xs) > NEAR && away(z, zs) > NEAR {
        return;
    }
    for column in 0..3 {
        for row in 0..3 {
            if (column, row) != (1, 1) {
                let (from, to) = (
                    [xs[column], -FAR, zs[row]],
                    [xs[column + 1], FAR, zs[row + 1]],
                );
                boxes.push(Aabb::new(from[0], from[1], from[2], to[0], to[1], to[2]));
            }
        }
    }
}

/// Whether the player may dig or use the block: a part of it lies inside.
pub fn holds(border: &WorldBorder, [x, _, z]: [i32; 3]) -> bool {
    let [min_x, min_z, max_x, max_z] = border.edges(0.0);
    let (x, z) = (f64::from(x), f64::from(z));
    x + 1.0 > min_x && x < max_x && z + 1.0 > min_z && z < max_z
}
