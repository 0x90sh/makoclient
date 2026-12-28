//! Which entities have an outline, and in what colour (`1.21.11-shots-glow`).

use mako_world_v774::{Entity, World, display};

use super::visibility::Viewer;
use crate::v774_server_hud::{PLAYER, team_rgb, uuid_string};

const WHITE: u32 = 0xffffff;
const STAND_FLAGS: u8 = 15;
const STAND_IS_MARKER: i8 = 0x10;

/// The real client draws no outline around these, glowing or not.
const PLAIN: [&str; 5] = [
    "minecraft:falling_block",
    "minecraft:experience_orb",
    "minecraft:painting",
    "minecraft:text_display",
    "minecraft:wind_charge",
];

/// The colour of the outline around `entity` for `viewer`; `own` is the viewer's own body.
pub fn color_of(
    world: &World,
    entity: &Entity,
    name: &str,
    viewer: Viewer<'_>,
    own: bool,
) -> Option<u32> {
    let marked = viewer.highlights && viewer.spectator && name == PLAYER;
    if !(entity.is_glowing() || marked) || PLAIN.contains(&name) {
        return None;
    }
    if display::kind_of(name).is_some() {
        let color = display::base(entity).glow_color;
        if color != -1 {
            return Some(color as u32 & WHITE);
        }
    }
    let board = &world.ui.scoreboard;
    let team = if own {
        board.team_of(viewer.name)
    } else if name == PLAYER {
        let info = world.players.get(entity.uuid);
        info.and_then(|info| board.team_of(&info.name))
    } else {
        board.team_of(&uuid_string(entity.uuid))
    };
    Some(team.and_then(|team| team_rgb(team.color)).unwrap_or(WHITE))
}

/// The outline leaves out the body of a marker armour stand, but not what the stand wears.
pub fn leaves_out_body(entity: &Entity, name: &str) -> bool {
    use mako_protocol::v774::metadata::EntityDataValue::Byte;
    name == "minecraft:armor_stand"
        && matches!(entity.metadata.get(&STAND_FLAGS), Some(Byte(flags)) if flags & STAND_IS_MARKER != 0)
}
