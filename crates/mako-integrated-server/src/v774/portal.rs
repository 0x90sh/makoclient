//! Nether portals: which frame a fire lights and which portal blocks go when a block beside them changes.
//! Only the rules; blocks come in through a function and nothing is changed here.
//!
//! Not written yet: for now there are no portals. The recordings of the real server are in
//! `mako-difftest` (`traces/1.21.11-nether-portals`).

pub type Spot = [i32; 3];

/// Along which axis a portal is wide.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    X,
    Z,
}

/// What a frame has to know about a block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cell {
    /// Leaves room for a portal block.
    Free,
    Obsidian,
    Portal(Axis),
    Other,
}

impl Cell {
    /// By the block's name without its namespace, and its property `axis`.
    pub fn of(_block: &str, _axis: Option<&str>) -> Self {
        Self::Other
    }
}

/// The opening of a complete frame: its lowest block with the lowest x and z, and its size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Opening {
    pub corner: Spot,
    pub axis: Axis,
    pub width: i32,
    pub height: i32,
}

/// The portal that a fire at `fire` makes.
pub fn lit_by(_cell: &mut dyn FnMut(Spot) -> Cell, _fire: Spot) -> Option<Opening> {
    None
}

/// The portal blocks that are gone once the block at `changed` has become what `cell` says.
pub fn gone_after(_cell: &mut dyn FnMut(Spot) -> Cell, _changed: Spot) -> Vec<Spot> {
    Vec::new()
}
