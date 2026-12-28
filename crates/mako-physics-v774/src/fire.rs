//! Where flint and steel and fire charges light a fire, and which one. Measured with a click on every
//! block of the game (`1.21.11-block-use-probe`, `1.21.11-fire-probe`).

use mako_world_v774::{BlockRegistry, BlockState};

use crate::raycast::Direction;
use crate::support::is_sturdy;

const SIDES: [(&str, [i32; 3]); 5] = [
    ("north", [0, 0, -1]),
    ("south", [0, 0, 1]),
    ("west", [-1, 0, 0]),
    ("east", [1, 0, 0]),
    ("up", [0, 1, 0]),
];

/// The fire that is lit at `at`: on ground that carries it, or on the sides of blocks that burn.
pub fn lit_fire(
    registry: &BlockRegistry,
    block: impl Fn([i32; 3]) -> Option<BlockState>,
    at: [i32; 3],
) -> Option<BlockState> {
    if !registry.is_air(block(at)?) {
        return None;
    }
    let beside = |[dx, dy, dz]: [i32; 3]| block([at[0] + dx, at[1] + dy, at[2] + dz]);
    let ground = beside([0, -1, 0])?;
    if matches!(registry.short_name(ground), Some("soul_sand" | "soul_soil")) {
        return registry.default_state("minecraft:soul_fire");
    }
    let fire = registry.default_state("minecraft:fire")?;
    if is_sturdy(registry, ground, Direction::Up) || burns(registry, ground) {
        return Some(fire);
    }
    let burning = SIDES.map(|(side, step)| {
        let burns = beside(step).is_some_and(|state| burns(registry, state));
        (side, if burns { "true" } else { "false" })
    });
    burning
        .iter()
        .any(|(_, burns)| *burns == "true")
        .then(|| registry.with_properties(fire, &burning))?
}

/// Whether fire holds on to the side of the block.
fn burns(registry: &BlockRegistry, state: BlockState) -> bool {
    registry.property(state, "waterlogged") != Some("true")
        && registry
            .short_name(state)
            .is_some_and(|name| BURNING.binary_search(&name).is_ok())
}

/// In the order of the alphabet. A dry block is lit on its side by a click there; gates, lecterns and TNT,
/// which take that click themselves, by a click beside them.
const BURNING: [&str; 206] = [
    "acacia_fence",
    "acacia_fence_gate",
    "acacia_leaves",
    "acacia_log",
    "acacia_planks",
    "acacia_shelf",
    "acacia_slab",
    "acacia_stairs",
    "acacia_wood",
    "allium",
    "azalea",
    "azalea_leaves",
    "azure_bluet",
    "bamboo",
    "bamboo_block",
    "bamboo_fence",
    "bamboo_fence_gate",
    "bamboo_mosaic",
    "bamboo_mosaic_slab",
    "bamboo_mosaic_stairs",
    "bamboo_planks",
    "bamboo_shelf",
    "bamboo_slab",
    "bamboo_stairs",
    "bee_nest",
    "beehive",
    "big_dripleaf",
    "big_dripleaf_stem",
    "birch_fence",
    "birch_fence_gate",
    "birch_leaves",
    "birch_log",
    "birch_planks",
    "birch_shelf",
    "birch_slab",
    "birch_stairs",
    "birch_wood",
    "black_carpet",
    "black_wool",
    "blue_carpet",
    "blue_orchid",
    "blue_wool",
    "bookshelf",
    "brown_carpet",
    "brown_wool",
    "bush",
    "cactus_flower",
    "cave_vines",
    "cave_vines_plant",
    "cherry_fence",
    "cherry_fence_gate",
    "cherry_leaves",
    "cherry_log",
    "cherry_planks",
    "cherry_shelf",
    "cherry_slab",
    "cherry_stairs",
    "cherry_wood",
    "closed_eyeblossom",
    "coal_block",
    "composter",
    "cornflower",
    "cyan_carpet",
    "cyan_wool",
    "dandelion",
    "dark_oak_fence",
    "dark_oak_fence_gate",
    "dark_oak_leaves",
    "dark_oak_log",
    "dark_oak_planks",
    "dark_oak_shelf",
    "dark_oak_slab",
    "dark_oak_stairs",
    "dark_oak_wood",
    "dead_bush",
    "dried_kelp_block",
    "fern",
    "firefly_bush",
    "flowering_azalea",
    "flowering_azalea_leaves",
    "glow_lichen",
    "gray_carpet",
    "gray_wool",
    "green_carpet",
    "green_wool",
    "hanging_roots",
    "hay_block",
    "jungle_fence",
    "jungle_fence_gate",
    "jungle_leaves",
    "jungle_log",
    "jungle_planks",
    "jungle_shelf",
    "jungle_slab",
    "jungle_stairs",
    "jungle_wood",
    "large_fern",
    "leaf_litter",
    "lectern",
    "light_blue_carpet",
    "light_blue_wool",
    "light_gray_carpet",
    "light_gray_wool",
    "lilac",
    "lily_of_the_valley",
    "lime_carpet",
    "lime_wool",
    "magenta_carpet",
    "magenta_wool",
    "mangrove_fence",
    "mangrove_fence_gate",
    "mangrove_leaves",
    "mangrove_log",
    "mangrove_planks",
    "mangrove_roots",
    "mangrove_shelf",
    "mangrove_slab",
    "mangrove_stairs",
    "mangrove_wood",
    "oak_fence",
    "oak_fence_gate",
    "oak_leaves",
    "oak_log",
    "oak_planks",
    "oak_shelf",
    "oak_slab",
    "oak_stairs",
    "oak_wood",
    "open_eyeblossom",
    "orange_carpet",
    "orange_tulip",
    "orange_wool",
    "oxeye_daisy",
    "pale_hanging_moss",
    "pale_moss_block",
    "pale_moss_carpet",
    "pale_oak_fence",
    "pale_oak_fence_gate",
    "pale_oak_leaves",
    "pale_oak_log",
    "pale_oak_planks",
    "pale_oak_shelf",
    "pale_oak_slab",
    "pale_oak_stairs",
    "pale_oak_wood",
    "peony",
    "pink_carpet",
    "pink_petals",
    "pink_tulip",
    "pink_wool",
    "pitcher_plant",
    "poppy",
    "purple_carpet",
    "purple_wool",
    "red_carpet",
    "red_tulip",
    "red_wool",
    "rose_bush",
    "scaffolding",
    "short_dry_grass",
    "short_grass",
    "small_dripleaf",
    "spore_blossom",
    "spruce_fence",
    "spruce_fence_gate",
    "spruce_leaves",
    "spruce_log",
    "spruce_planks",
    "spruce_shelf",
    "spruce_slab",
    "spruce_stairs",
    "spruce_wood",
    "stripped_acacia_log",
    "stripped_acacia_wood",
    "stripped_bamboo_block",
    "stripped_birch_log",
    "stripped_birch_wood",
    "stripped_cherry_log",
    "stripped_cherry_wood",
    "stripped_dark_oak_log",
    "stripped_dark_oak_wood",
    "stripped_jungle_log",
    "stripped_jungle_wood",
    "stripped_mangrove_log",
    "stripped_mangrove_wood",
    "stripped_oak_log",
    "stripped_oak_wood",
    "stripped_pale_oak_log",
    "stripped_pale_oak_wood",
    "stripped_spruce_log",
    "stripped_spruce_wood",
    "sunflower",
    "sweet_berry_bush",
    "tall_dry_grass",
    "tall_grass",
    "target",
    "tnt",
    "torchflower",
    "vine",
    "white_carpet",
    "white_tulip",
    "white_wool",
    "wildflowers",
    "wither_rose",
    "yellow_carpet",
    "yellow_wool",
];

#[cfg(test)]
mod tests {
    use super::BURNING;

    #[test]
    fn burning_blocks_are_in_order_for_the_search() {
        assert!(BURNING.is_sorted());
    }
}
