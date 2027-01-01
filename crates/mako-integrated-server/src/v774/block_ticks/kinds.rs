//! All families of blocks. Each package adds its lines under its own heading and leaves the headings and the
//! empty lines between them, so that two packages never touch neighbouring lines.

use super::{Kind, chests, torches};

pub(super) const ALL: &[&dyn Kind] = &[
    // Base
    &chests::Chests,
    &torches::Torches,
    // Fluids

    // Power

    // Supports

    // Growth

    // Portals
];
