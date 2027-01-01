//! The way through a Nether portal: where the other side is looked for, which portal there is taken,
//! where a new one is built and where in it somebody comes out. Only the rules; nothing is changed here.
//!
//! Not written yet: the answers are empty. The recordings of the real server are in `mako-difftest`
//! (`traces/1.21.11-nether-portals`).

use super::portal::{Axis, Opening, Spot};

/// The block the other side is looked for from, for somebody at `place`. `scale` is the
/// `coordinate_scale` of the dimension that is left and of the one that is entered.
pub fn aim(_place: [f64; 3], _scale: [f64; 2]) -> Spot {
    [0; 3]
}

/// The portal block that is taken of all in the other dimension, at most `reach` blocks away.
pub fn nearest(_portals: &[Spot], _aim: Spot, _reach: i32) -> Option<Spot> {
    None
}

/// What the search for a place asks about a block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ground {
    /// Air and what a block takes the place of.
    Open,
    /// A portal can stand on it.
    Firm,
    Other,
}

impl Ground {
    /// By the block's name without its namespace, and whether a block that is placed takes its place.
    pub fn of(_block: &str, _replaceable: bool) -> Self {
        Self::Other
    }
}

/// Where a portal of 2 x 3 is built.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Site {
    /// The lowest portal block with the lowest x and z.
    pub corner: Spot,
    /// There was no place, so it gets a floor of its own.
    pub forced: bool,
}

/// Where the new portal goes. `heights` are the lowest block of the dimension and the number of its
/// `logical_height`.
pub fn site(
    _ground: &mut dyn FnMut(Spot) -> Ground,
    _aim: Spot,
    _axis: Axis,
    _heights: [i32; 2],
) -> Site {
    Site {
        corner: [0; 3],
        forced: false,
    }
}

/// The place where somebody of `size` (width and height) comes out of `to`, and whether it turns
/// by 90 degrees. `centred`: it comes out in the middle between front and back.
pub fn arrival(
    _place: [f64; 3],
    _size: [f64; 2],
    _centred: bool,
    _from: Opening,
    _to: Opening,
) -> ([f64; 3], bool) {
    ([0.0; 3], false)
}
