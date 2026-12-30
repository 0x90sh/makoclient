//! What the own player can reach at the world border: blocks beyond it cannot be dug or used, and
//! entities there cannot be used but hit (`1.21.11-border`, `-border-rule`). Its wall is
//! `mako_physics_v774::WithBorder`.

use mako_world_v774::WorldBorder;

/// Whether the player may dig or use the block or what stands in it: its corner with the lowest x
/// and z lies inside. So a block that the edge cuts counts at the east and south side only
/// (`low_dig_*`).
pub fn holds(border: &WorldBorder, [x, _, z]: [i32; 3]) -> bool {
    let [min_x, min_z, max_x, max_z] = border.edges(0.0);
    let (x, z) = (f64::from(x), f64::from(z));
    x >= min_x && x < max_x && z >= min_z && z < max_z
}
