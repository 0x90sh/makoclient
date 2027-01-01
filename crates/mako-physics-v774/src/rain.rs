//! Which blocks keep rain off what is below them.

use mako_world_v774::{BlockRegistry, BlockState};

use crate::{BlockKind, BlockPhysicsTable, is_wet};

/// Whether the block stops falling rain. Read off drops on 1198 blocks (`rain_blocks_1211`): most
/// blocks that stop a mob or hold a fluid do, and the ones named here differ from that.
pub fn stops_rain(
    registry: &BlockRegistry,
    physics: &BlockPhysicsTable,
    state: BlockState,
) -> bool {
    let kind = physics.get(registry, state).kind;
    if kind == BlockKind::Air {
        return false;
    }
    if is_wet(registry, state) {
        return true;
    }
    let name = registry.short_name(state).unwrap_or_default();
    let ends = |suffixes: &[&str]| suffixes.iter().any(|suffix| name.ends_with(suffix));
    if matches!(
        name,
        "amethyst_cluster" | "pointed_dripstone" | "sculk_vein"
    ) || ends(&["_amethyst_bud"])
    {
        return true;
    }
    if matches!(
        name,
        "azalea"
            | "flowering_azalea"
            | "candle"
            | "chorus_flower"
            | "cocoa"
            | "comparator"
            | "end_rod"
            | "flower_pot"
            | "heavy_core"
            | "pitcher_plant"
            | "repeater"
            | "sea_pickle"
            | "snow"
    ) || ends(&["_candle", "_skull", "copper_golem_statue"])
        || (name != "piston_head" && ends(&["_head"]))
    {
        return false;
    }
    !matches!(
        kind,
        BlockKind::Air
            | BlockKind::Cobweb
            | BlockKind::PowderSnow
            | BlockKind::SweetBerryBush
            | BlockKind::Climbable
            | BlockKind::Scaffolding { .. }
            | BlockKind::Dripstone(_)
            | BlockKind::LadderNorth
            | BlockKind::LadderSouth
            | BlockKind::LadderEast
            | BlockKind::LadderWest
            | BlockKind::Passable
            | BlockKind::Outlined {
                blocks_motion: false,
                ..
            }
            | BlockKind::Boxes {
                blocks_motion: false,
                ..
            }
    )
}
