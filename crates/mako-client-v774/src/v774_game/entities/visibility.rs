//! What an invisible entity still shows (`1.21.11-shots-invisible`, oracle runs 52115321240,
//! 52115855322 and 52117016972): everything it wears and holds, its glowing eyes and its flames,
//! but no body, no cape, no marking of its coat and no shadow. The own team and spectators see
//! the body through.

use mako_world_v774::{Entity, World};

use crate::v774_server_hud::{PLAYER, sees_invisible, uuid_string};

const SPECTATOR: i32 = 3;

/// The player whose eyes the scene is seen with.
#[derive(Debug, Clone, Copy, Default)]
pub struct Viewer<'a> {
    pub name: &'a str,
    pub spectator: bool,
    /// The key that marks the players for a spectator is held.
    pub highlights: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Body {
    Shown,
    SeeThrough,
    Hidden,
}

/// How the body of `entity` is drawn for `viewer`; `own` is the viewer's own body.
pub fn body_of(world: &World, entity: &Entity, kind: &str, viewer: Viewer<'_>, own: bool) -> Body {
    // An illusioner shows itself while it is invisible.
    if !entity.is_invisible() || kind == "minecraft:illusioner" {
        return Body::Shown;
    }
    let board = &world.ui.scoreboard;
    let seen = viewer.spectator
        || if own {
            sees_invisible(board, viewer.name, viewer.name)
        } else if kind == PLAYER {
            world
                .players
                .get(entity.uuid)
                .is_some_and(|info| sees_invisible(board, viewer.name, &info.name))
        } else {
            sees_invisible(board, viewer.name, &uuid_string(entity.uuid))
        };
    if seen { Body::SeeThrough } else { Body::Hidden }
}

/// Whether `entity` is a player in spectator mode: only the head is drawn, and nothing it wears or
/// holds.
pub fn only_head(
    world: &World,
    entity: &Entity,
    kind: &str,
    viewer: Viewer<'_>,
    own: bool,
) -> bool {
    if own {
        viewer.spectator
    } else {
        kind == PLAYER
            && world
                .players
                .get(entity.uuid)
                .is_some_and(|info| info.game_mode == SPECTATOR)
    }
}
