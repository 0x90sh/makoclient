//! All families of blocks. Each package adds its lines under its own heading and leaves the headings and the
//! empty lines between them, so that two packages never touch neighbouring lines.

use super::Kind;
use crate::v774::joined::Joined;

pub(super) const ALL: &[&dyn Kind] = &[
    // Base
    // Fluids

    // Power

    // Supports
    &Joined::Campfire,
    &Joined::Carpet,
    &Joined::Chest,
    &Joined::Gate,
    &Joined::NetherBrickFence,
    &Joined::NoteBlock,
    &Joined::Pane,
    &Joined::Snowy,
    &Joined::Stairs,
    &Joined::String,
    &Joined::Wall,
    &Joined::WoodenFence,
    // Growth

    // Portals
];
