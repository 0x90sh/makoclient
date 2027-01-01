//! What an enchanting table offers and gives: plain rules without a window. Nothing is worked out
//! yet; the tests below hold what the real server answered.

use mako_protocol::v774::slot::Slot;
use mako_world_v774::{ItemRegistry, RegistryLookups};

/// One of the three rows of the window.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Offer {
    /// The levels a player needs; 0 is no offer.
    pub price: i32,
    /// Number and level of one of the enchantments that come with it. A row can have a price and
    /// nothing to give.
    pub clue: Option<(i32, i32)>,
}

/// What the rules look things up in.
#[derive(Clone, Copy)]
#[allow(dead_code)]
pub struct Enchanting<'a> {
    pub items: &'a ItemRegistry,
    pub lookups: &'a RegistryLookups,
}

impl Enchanting<'_> {
    pub fn offers(&self, _stack: &Slot, _shelves: i32, _seed: i32) -> [Offer; 3] {
        Default::default()
    }

    /// The enchantments that row `row` gives for `price`, with their levels.
    pub fn drawn(&self, _stack: &Slot, _row: i32, _price: i32, _seed: i32) -> Vec<(i32, i32)> {
        Vec::new()
    }

    /// The stack with them on it. A book turns into an enchanted one.
    pub fn enchanted(&self, stack: &Slot, _drawn: &[(i32, i32)]) -> Slot {
        stack.clone()
    }
}

/// How many bookshelves count, at most 15. Both closures get a place as its distance from the table.
pub fn shelves(
    _is_shelf: impl Fn(i32, i32, i32) -> bool,
    _lets_through: impl Fn(i32, i32, i32) -> bool,
) -> i32 {
    0
}

#[cfg(test)]
mod tests;
