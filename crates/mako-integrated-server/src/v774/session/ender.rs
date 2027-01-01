//! The ender chest of a player: one content, whichever block is opened
//! (`1.21.11-own-ender-chests`).

use mako_protocol::v774::slot::Slot;
use mako_world_v774::ItemRegistry;

use super::Session;
use crate::save::SaveError;
use crate::v774::chests::CHEST_SLOTS;
use crate::v774::item_data::{Budget, from_saved, to_saved};
use crate::v774::save::{SaveTarget, SavedSlotV774};

#[derive(Debug)]
pub(super) struct Ender {
    pub(super) slots: Vec<Slot>,
    /// Whether the open window shows this and not what its block holds.
    pub(super) shown: bool,
}

impl Default for Ender {
    fn default() -> Self {
        Self {
            slots: vec![Slot::empty(); CHEST_SLOTS],
            shown: false,
        }
    }
}

impl Session {
    pub(super) fn restore_ender_chest(&mut self, save: &SaveTarget) -> Result<(), SaveError> {
        for saved in save.load_ender_chest(self.file())? {
            let slot = usize::try_from(saved.slot).ok();
            if let Some(slot) = slot.and_then(|slot| self.ender.slots.get_mut(slot))
                && let Some(stack) = from_saved(&saved.stack, &save.items)
            {
                *slot = stack;
            }
        }
        Ok(())
    }

    pub fn saved_ender_chest(&self, items: &ItemRegistry) -> Vec<SavedSlotV774> {
        let mut budget = Budget::ender_chest();
        let slots = (0..).zip(&self.ender.slots);
        slots
            .filter_map(|(slot, stack)| {
                let stack = to_saved(stack, items, &mut budget)?;
                Some(SavedSlotV774 { slot, stack })
            })
            .collect()
    }
}
