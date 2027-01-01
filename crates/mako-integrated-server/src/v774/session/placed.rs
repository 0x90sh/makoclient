//! What a placed block takes over from its item, and what comes out of it when it is broken.

use mako_protocol::v774::play::BlockPos;
use mako_protocol::v774::slot::Slot;

use super::{Output, PlayerMode, Session};
use crate::v774::boxes::{is_box, unlocks};
use crate::v774::chests::BlockKey;
use crate::v774::items::{BLOCK_PICKUP_DELAY, ItemDrop};
use crate::v774::mob_sounds::{CHEST_LOCKED, SOUND_CATEGORY_BLOCKS};
use crate::v774::mobs::sound_payload;

fn middle(pos: BlockPos) -> [f64; 3] {
    [pos.x, pos.y, pos.z].map(|cell| f64::from(cell) + 0.5)
}

impl Session {
    fn block_name(&self, state: u32) -> &str {
        self.config.blocks.short_name(state).unwrap_or_default()
    }

    /// The stack in `hand` if a block of `state` takes its data over; `None` when there is no room
    /// left for that, so the block must not be placed.
    pub(super) fn item_to_place(&self, state: u32, hand: i32, at: BlockPos) -> Option<Slot> {
        let held = self.inventory.player_slots.get(self.hand_menu_slot(hand))?;
        if !is_box(self.block_name(state)) {
            return Some(Slot::empty());
        }
        let plain = held.added.is_empty() && held.removed.is_empty();
        let room = plain || self.chests().has_room((at.x, at.y, at.z));
        room.then(|| held.clone())
    }

    pub(super) fn is_locked(&self, key: BlockKey) -> bool {
        let held = self.inventory.held_item();
        let chests = self.chests();
        let lock = chests.lock(key);
        lock.is_some_and(|lock| !unlocks(lock, held, &self.config.items))
    }

    pub(super) fn locked_sound(&mut self, pos: BlockPos, out: &mut Output) {
        let seed = self.rng.seed();
        out.broadcast.extend(sound_payload(
            CHEST_LOCKED,
            SOUND_CATEGORY_BLOCKS,
            middle(pos),
            1.0,
            1.0,
            seed,
        ));
    }

    /// Drops what the block of `state` held, which the player broke. A box that is broken in
    /// Creative lies in the middle of its place.
    pub(super) fn drop_stored(&mut self, state: u32, pos: BlockPos, out: &mut Output) {
        let creative = self.mode == PlayerMode::Creative;
        let name = self.block_name(state);
        let whole = creative && is_box(name);
        let key = (pos.x, pos.y, pos.z);
        let stored = self.chests().take(key, name, creative, &self.config.items);
        for (index, stack) in stored.into_iter().enumerate() {
            if whole && index == 0 {
                let velocity = [self.rng.spread(0.1), 0.2, self.rng.spread(0.1)];
                out.drops.push(ItemDrop {
                    stack,
                    position: middle(pos),
                    velocity,
                    pickup_delay: BLOCK_PICKUP_DELAY,
                });
            } else {
                self.drop_at(stack, pos, out);
            }
        }
    }
}
