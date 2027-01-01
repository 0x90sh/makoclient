//! What a liquid does to the block in the cell it comes into. Asked with a water and a lava bucket on
//! every block of the real server (`1.21.11-buckets`, run 53168905284). Blocks the crosshair hits
//! itself were not asked: for them stands the rule that a block that is not solid breaks.

use mako_world_v774::{BlockRegistry, BlockState};

use crate::support::{is_solid, is_wet};

/// Whether water goes into the block, which stays. Barriers refuse it.
pub fn holds_water(registry: &BlockRegistry, state: BlockState) -> bool {
    registry.short_name(state) != Some("barrier")
        && (registry.property(state, "waterlogged").is_some()
            || (is_wet(registry, state)
                && !matches!(registry.short_name(state), Some("water" | "bubble_column"))))
}

/// Whether the block breaks when a liquid comes into its cell. What [`holds_water`] does not break in
/// water, only in lava.
pub fn breaks_in_liquid(registry: &BlockRegistry, state: BlockState) -> bool {
    let Some(name) = registry.short_name(state) else {
        return false;
    };
    let stays = matches!(name, "conduit" | "end_portal" | "moving_piston")
        || ["_door", "_banner", "_sign", "_shelf"]
            .iter()
            .any(|end| name.ends_with(end))
        || (name.starts_with("dead_") && name.ends_with("_wall_fan"));
    !stays && !is_solid(registry, state)
}
