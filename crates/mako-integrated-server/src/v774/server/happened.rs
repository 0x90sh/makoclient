//! The one way out for what changed blocks: to the players, to open windows and into the world.

use mako_protocol::v774::play::BlockPos;

use super::State;
use crate::v774::items::{ItemDrop, Rng};

impl State {
    /// Runs after everything that can change blocks: a message, a command, each part of a tick.
    pub(super) fn send_happened(&mut self) {
        let mut happened = self.world.take_happened();
        if happened.is_empty() {
            return;
        }
        let updates = happened.updates(&self.world);
        use crate::v774::block_ticks::fault;
        self.broadcast(&updates);
        if fault(53) {
            self.broadcast(&updates);
        }
        if !fault(54) {
            self.broadcast(&happened.packets);
        }
        let mut drops = happened.drops;
        if fault(55) {
            drops.clear();
        }
        if fault(56) {
            happened.replaced.clear();
        }
        let mut rng = Rng::new(self.tick);
        for at @ (x, y, z) in happened.replaced {
            let held = self.empty(BlockPos { x, y, z }).into_iter();
            drops.extend(held.map(|stack| ItemDrop::out_of(at, stack, &mut rng)));
        }
        self.spawn_drops(drops);
    }

    /// What a block held is gone when a command puts another one there. One that only turns keeps it
    /// (`1.21.11-setblock-contents`).
    pub(super) fn forget_held(&mut self, pos: BlockPos, before: u32, state: u32) {
        let blocks = &self.config.blocks;
        if blocks.short_name(before) != blocks.short_name(state) {
            drop(self.empty(pos));
        }
    }
}
