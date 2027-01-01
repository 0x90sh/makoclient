//! The crafter's window: a grid whose empty slots can be turned off, and behind the player's slots what
//! one crafting would make of it.

use mako_protocol::v774::slot::Slot;

use super::crafting::made_of;
use super::session::ServerConfig;

pub const GRID_SLOTS: usize = 9;
const GRID_WIDTH: usize = 3;
/// One number for each slot of the grid, and the last for power.
const NUMBERS: usize = GRID_SLOTS + 1;

/// The numbers of the window: 1 for a slot that is turned off. `off` has a bit for each.
pub fn numbers(off: u16) -> [i16; NUMBERS] {
    std::array::from_fn(|index| i16::from(index < GRID_SLOTS && off & 1 << index != 0))
}

/// What one crafting would make of the grid. It only shows and is never stored.
pub fn result(grid: &[Slot], config: &ServerConfig) -> Slot {
    let grid: Vec<&Slot> = grid.iter().collect();
    made_of(&grid, GRID_WIDTH, &config.recipes, &config.maps)
}
