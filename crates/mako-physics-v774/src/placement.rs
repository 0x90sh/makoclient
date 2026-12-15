use mako_world_v774::{BlockRegistry, BlockState};

use crate::collision::classify_block;
use crate::raycast::Direction;

fn solid_support<F>(registry: &BlockRegistry, block_at: &mut F, x: i32, y: i32, z: i32) -> bool
where
    F: FnMut(i32, i32, i32) -> Option<BlockState>,
{
    block_at(x, y, z).is_some_and(|state| classify_block(registry, state).is_solid_support())
}

/// Slabs and stairs only have a full supporting top face when they are upside down
/// (or a double slab). The bottom/top slab and stair oracle pairs are silent for
/// redstone and torch in the bottom case and place in the top case. Other partial
/// blocks remain unpinned here.
fn partial_top_support(registry: &BlockRegistry, state: BlockState) -> Option<bool> {
    let short = registry.short_name(state)?;
    if short.ends_with("_slab") {
        return Some(matches!(
            registry.property(state, "type"),
            Some("top" | "double")
        ));
    }
    if short.ends_with("_stairs") {
        return Some(registry.property(state, "half") == Some("top"));
    }
    None
}

fn top_surface_support<F>(
    registry: &BlockRegistry,
    block_at: &mut F,
    x: i32,
    y: i32,
    z: i32,
) -> bool
where
    F: FnMut(i32, i32, i32) -> Option<BlockState>,
{
    if let Some(state) = block_at(x, y, z)
        && let Some(supported) = partial_top_support(registry, state)
    {
        return supported;
    }
    solid_support(registry, block_at, x, y, z)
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

/// The deliberately small snow-support rule pinned by oracle and wiki evidence:
/// missing/air support fails, the `cannot_support_snow_layer` examples ice and
/// barrier fail, the `support_override_snow_layer` blocks honey, soul sand and mud
/// pass, and slabs/stairs use the same partial-top rule as redstone and torch.
/// Other full- or partial-top support cases keep the coarse solid-support fallback
/// and remain unpinned.
fn snow_support<F>(registry: &BlockRegistry, block_at: &mut F, x: i32, y: i32, z: i32) -> bool
where
    F: FnMut(i32, i32, i32) -> Option<BlockState>,
{
    let Some(state) = block_at(x, y, z) else {
        return false;
    };
    let Some(short) = registry.short_name(state) else {
        return false;
    };
    if matches!(short, "ice" | "barrier") {
        return false;
    }
    if matches!(short, "honey_block" | "soul_sand" | "mud") {
        return true;
    }
    if let Some(supported) = partial_top_support(registry, state) {
        return supported;
    }
    solid_support(registry, block_at, x, y, z)
}

fn small_flower_support(flower: &str, support: Option<&str>) -> bool {
    // `flower_grass_valid` pins grass. The other soil blocks are the plantable blocks
    // documented for small flowers on minecraft.wiki/w/Flower.
    let common = matches!(
        support,
        Some(
            "grass_block"
                | "dirt"
                | "coarse_dirt"
                | "rooted_dirt"
                | "farmland"
                | "podzol"
                | "mycelium"
                | "mud"
                | "muddy_mangrove_roots"
                | "moss_block"
                | "pale_moss_block"
        )
    );
    common
        || (flower == "wither_rose"
            && matches!(support, Some("netherrack" | "soul_sand" | "soul_soil")))
}

/// Whether the placed block can survive at its target cell with the support already
/// known to the client or integrated server. The oracle's silent clicks pin the
/// negative cases: torch on a bottom face or partial bottom top, seeds on stone,
/// redstone without a supporting top below, nether wart without soul sand, and
/// flowers without soil. This deliberately covers only those pinned placements, not
/// the full fence/wall/leaf/hopper support matrix.
pub fn placement_supported<F>(
    registry: &BlockRegistry,
    mut block_at: F,
    face: Direction,
    state: BlockState,
    x: i32,
    y: i32,
    z: i32,
) -> bool
where
    F: FnMut(i32, i32, i32) -> Option<BlockState>,
{
    let Some(short) = registry.short_name(state) else {
        return true;
    };
    let below = block_at(x, y - 1, z);
    match short {
        // minecraft.wiki/w/Nether_Wart: nether wart can only be planted on soul sand,
        // not soul soil. `nether_wart_bare_stone` pins the silent failed click.
        "nether_wart" => {
            below.is_some_and(|support| registry.short_name(support) == Some("soul_sand"))
        }
        "torch" => match face {
            Direction::Down => false,
            Direction::Up => top_surface_support(registry, &mut block_at, x, y - 1, z),
            Direction::North | Direction::South | Direction::East | Direction::West => {
                let (dx, _, dz) = face.offset();
                // A wall torch attaches behind the destination cell. When a replaceable
                // clicked block occupies that cell there is no wall in it, so vanilla falls
                // back to a floor torch on the block below (`replace_short_grass_torch` and
                // `replace_snow_layer_torch`).
                solid_support(registry, &mut block_at, x - dx, y, z - dz)
                    || top_surface_support(registry, &mut block_at, x, y - 1, z)
            }
        },
        "wheat" => below.is_some_and(|support| registry.short_name(support) == Some("farmland")),
        "redstone_wire" => top_surface_support(registry, &mut block_at, x, y - 1, z),
        // `stack_snow_layer_side_unsupported` is silent when the side-neighbor cell has
        // air beneath it; the supported side click and top-face stacking traces pass.
        "snow" => snow_support(registry, &mut block_at, x, y - 1, z),
        "poppy" | "dandelion" | "allium" | "azure_bluet" | "blue_orchid" | "cornflower"
        | "lily_of_the_valley" | "oxeye_daisy" | "torchflower" | "wither_rose" | "orange_tulip"
        | "pink_tulip" | "red_tulip" | "white_tulip" | "closed_eyeblossom" | "open_eyeblossom"
        | "golden_dandelion" => small_flower_support(
            short,
            below.and_then(|support| registry.short_name(support)),
        ),
        _ => true,
    }
}
