//! All families of blocks. Each package adds its lines under its own heading and leaves the headings and the
//! empty lines between them, so that two packages never touch neighbouring lines.

use super::Kind;

pub(super) const ALL: &[&dyn Kind] = &[
    // Base
    &super::buttons::Buttons,
    &super::chests::Chests,
    &super::sand::Sand,
    &super::torches::Torches,
    // Fluids

    // Power

    // Supports

    // Growth

    // Portals
];
