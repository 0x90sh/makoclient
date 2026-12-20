//! The trade list of the villager and wandering trader screen: seven buttons
//! down the left, scrolled one trade per wheel notch. Positions are relative
//! to the panel's top left corner. Checked against the real client's packets
//! by the `1.21.11-trading` traces in `mako-difftest`.

use crate::inventory::InventoryState;

/// Trades shown at once.
pub const VISIBLE: usize = 7;
pub const BUTTON_X: f32 = 5.0;
pub const BUTTON_Y: f32 = 17.0;
pub const BUTTON_WIDTH: f32 = 88.0;
pub const BUTTON_HEIGHT: f32 = 20.0;

/// How far down the trade list is scrolled.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TradeList {
    pub first: usize,
}

impl TradeList {
    pub fn max_first(count: usize) -> usize {
        count.saturating_sub(VISIBLE)
    }

    /// A wheel turn of `amount` (positive scrolls up, like the game's `scrollY`).
    pub fn scroll(&mut self, amount: f64, count: usize) {
        if count <= VISIBLE {
            return;
        }
        let moved = self.first as f64 - amount;
        self.first = (moved as i64).clamp(0, Self::max_first(count) as i64) as usize;
    }

    /// The trade a press at `point` selects, if it lands on a button.
    pub fn trade_at(&self, point: (f32, f32), count: usize) -> Option<usize> {
        let (x, y) = (point.0 - BUTTON_X, point.1 - BUTTON_Y);
        if !(0.0..BUTTON_WIDTH).contains(&x) || y < 0.0 {
            return None;
        }
        let row = (y / BUTTON_HEIGHT) as usize;
        let index = self.first + row;
        (row < VISIBLE && index < count).then_some(index)
    }

    /// A press at `point`: selects the trade under it and returns its index
    /// for the select-trade packet.
    pub fn press(&self, inventory: &mut InventoryState, point: (f32, f32)) -> Option<usize> {
        let index = self.trade_at(point, inventory.trades.len())?;
        inventory.selected_trade = Some(index);
        Some(index)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrolling_stops_at_both_ends() {
        let mut list = TradeList::default();
        list.scroll(-3.0, 9);
        assert_eq!(list.first, 2);
        list.scroll(3.0, 9);
        assert_eq!(list.first, 0);
        list.scroll(-1.0, 7);
        assert_eq!(list.first, 0);
    }

    #[test]
    fn buttons_are_twenty_high_from_seventeen() {
        let list = TradeList { first: 2 };
        assert_eq!(list.trade_at((40.0, 27.0), 9), Some(2));
        assert_eq!(list.trade_at((40.0, 16.0), 9), None);
        assert_eq!(list.trade_at((40.0, 107.0), 9), Some(6));
        assert_eq!(list.trade_at((40.0, 157.0), 9), None);
        assert_eq!(list.trade_at((94.0, 27.0), 9), None);
    }
}
