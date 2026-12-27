use mako_world_v774::{BlockRegistry, BlockState};

use crate::outline::Support;
use crate::raycast::Direction;
use crate::support::holds;

/// The sides a redstone wire in this cell reaches to, from its neighbours
/// (minecraft.wiki/w/Redstone_Dust#Placement): wire beside it, one step up or down, and redstone
/// parts. A wire with no connection across one axis runs straight through on the other.
pub fn wire_state<F>(
    registry: &BlockRegistry,
    mut block_at: F,
    [x, y, z]: [i32; 3],
    power: &str,
) -> Option<BlockState>
where
    F: FnMut(i32, i32, i32) -> Option<BlockState>,
{
    let is_wire = |state: Option<BlockState>| {
        state.is_some_and(|s| registry.short_name(s) == Some("redstone_wire"))
    };
    let roofed = block_at(x, y + 1, z)
        .is_some_and(|above| holds(registry, above, Direction::Down, Support::Full));
    // North, east, south, west.
    let mut sides = [(0, -1), (1, 0), (0, 1), (-1, 0)].map(|(dx, dz)| {
        let beside = block_at(x + dx, y, z + dz);
        if !roofed && is_wire(block_at(x + dx, y + 1, z + dz)) {
            return "up";
        }
        let to = match (dx, dz) {
            (0, -1) => "north",
            (1, 0) => "east",
            (0, 1) => "south",
            _ => "west",
        };
        let joins = beside.is_some_and(|s| wire_joins(registry, s, to));
        let solid = beside.is_some_and(|s| holds(registry, s, Direction::Up, Support::Full));
        if joins || (!solid && is_wire(block_at(x + dx, y - 1, z + dz))) {
            "side"
        } else {
            "none"
        }
    });
    let straight = [0, 1].map(|axis| sides[axis] == "none" && sides[axis + 2] == "none");
    for (index, side) in sides.iter_mut().enumerate() {
        // North and south extend when east and west are empty, and the other way round.
        if *side == "none" && straight[(index + 1) % 2] {
            *side = "side";
        }
    }
    let [north, east, south, west] = sides;
    registry.state_by_name(&format!(
        "minecraft:redstone_wire[east={east},north={north},power={power},south={south},west={west}]"
    ))
}

/// Whether a wire reaches to the block in direction `to` of it (minecraft.wiki/w/Redstone_Dust,
/// not measured: only wire and solid neighbours are in the recordings).
fn wire_joins(registry: &BlockRegistry, state: BlockState, to: &str) -> bool {
    let Some(name) = registry.short_name(state) else {
        return false;
    };
    let facing = registry.property(state, "facing");
    match name {
        "redstone_wire"
        | "redstone_torch"
        | "redstone_wall_torch"
        | "redstone_block"
        | "lever"
        | "comparator"
        | "daylight_detector"
        | "target"
        | "detector_rail"
        | "trapped_chest"
        | "tripwire_hook"
        | "lectern"
        | "sculk_sensor"
        | "calibrated_sculk_sensor"
        | "jukebox" => true,
        "repeater" => {
            facing.is_some_and(|f| matches!(f, "east" | "west") == matches!(to, "east" | "west"))
        }
        // Only the back of an observer puts out a signal, opposite the way it looks.
        "observer" => facing == Some(to),
        _ => {
            name.ends_with("lightning_rod")
                || name.ends_with("_button")
                || name.ends_with("_pressure_plate")
        }
    }
}

/// Snow-on-snow clicks do not always use the generic replaceable-cell rule. Return
/// `Some(true)` when the click stacks into the clicked cell, `Some(false)` when it
/// uses the ordinary face neighbor, and `None` when this is not snow on snow.
/// `stack_snow_layer` pins the top-face stack and `stack_snow_layer_side` pins the
/// side-click neighbor target.
pub fn snow_layer_target_override(
    registry: &BlockRegistry,
    face: Direction,
    clicked: Option<BlockState>,
    placed: BlockState,
) -> Option<bool> {
    let clicked = clicked?;
    if registry.short_name(placed) != Some("snow") || registry.short_name(clicked) != Some("snow") {
        return None;
    }
    let layers = registry
        .property(clicked, "layers")
        .and_then(|layers| layers.parse::<u8>().ok());
    Some(face == Direction::Up && layers.is_some_and(|layers| (1..=7).contains(&layers)))
}

/// The state `current` gets when one more of the same block is placed into it (candles, sea
/// pickles, turtle eggs, petals and leaf litter, up to four). A sneaking player adds nothing.
pub fn one_more(
    registry: &BlockRegistry,
    placed: BlockState,
    current: BlockState,
    sneaking: bool,
) -> Option<BlockState> {
    let name = registry.short_name(placed)?;
    let key = match name {
        "sea_pickle" => "pickles",
        "turtle_egg" => "eggs",
        "leaf_litter" => "segment_amount",
        "pink_petals" | "wildflowers" => "flower_amount",
        _ if name == "candle" || name.ends_with("_candle") => "candles",
        _ => return None,
    };
    if sneaking || registry.short_name(current) != Some(name) {
        return None;
    }
    let count: u8 = registry.property(current, key)?.parse().ok()?;
    if count >= 4 {
        return None;
    }
    registry.with_property(current, key, &(count + 1).to_string())
}

/// Whether a slab click merges into a same-type slab already occupying the
/// target cell. `audit_slab_separated_merge` pins the reachable upward click
/// into a top slab; the downward/bottom pair follows the same missing-half
/// geometry.
pub fn slab_merge_target(
    registry: &BlockRegistry,
    face: Direction,
    placed: BlockState,
    target: Option<BlockState>,
) -> bool {
    let Some(target) = target else {
        return false;
    };
    let Some(short) = registry.short_name(placed) else {
        return false;
    };
    if !short.ends_with("_slab") || registry.block_name(placed) != registry.block_name(target) {
        return false;
    }
    matches!(
        (face, registry.property(target, "type")),
        (Direction::Up, Some("top")) | (Direction::Down, Some("bottom"))
    )
}
