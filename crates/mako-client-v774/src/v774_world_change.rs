//! When a Join Game or Respawn empties the world, and which chunks a move far away leaves behind.

use mako_protocol::v774::PlayEvent;

/// How many chunks past the view distance a column may be before a new chunk centre drops it. The
/// server decides about everything nearer.
const FAR_COLUMNS: u32 = 8;

/// Whether a Join Game or Respawn puts the player into a new, empty world; `name` is the dimension
/// it is in. A Respawn into that dimension keeps the world with its chunks: servers that only
/// refresh the player (a new skin) do not send them again (`respawn_no_chunks` in
/// `scenarios/1.21.11-network`).
pub fn opens_new_world(name: &mut Option<String>, event: &PlayEvent) -> bool {
    let (joined, to) = match event {
        PlayEvent::Joined(login) => (true, &login.spawn.dimension),
        PlayEvent::Respawn(respawn) => (false, &respawn.spawn.dimension),
        _ => return false,
    };
    let stays = !joined && name.as_ref() == Some(to);
    *name = Some(to.clone());
    !stays
}

/// The columns far from the new centre: a server that respawns the player far away in the same
/// world does not take the old ones back.
pub fn far_columns(
    columns: impl Iterator<Item = (i32, i32)>,
    (x, z): (i32, i32),
    view_distance: u32,
) -> Vec<(i32, i32)> {
    let reach = view_distance.saturating_add(FAR_COLUMNS);
    columns
        .filter(|&(cx, cz)| cx.abs_diff(x).max(cz.abs_diff(z)) > reach)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_columns_past_the_view_distance_and_a_margin_are_far() {
        let columns = [(0, 0), (18, -18), (19, 0), (0, -19), (i32::MIN, i32::MAX)];
        assert_eq!(
            far_columns(columns.into_iter(), (0, 0), 10),
            [(19, 0), (0, -19), (i32::MIN, i32::MAX)]
        );
        assert!(far_columns(columns.into_iter(), (0, 0), u32::MAX).is_empty());
    }
}
