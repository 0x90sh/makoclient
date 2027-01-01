//! What `/setblock` and `/fill` do to a cell (`1.21.11-block-order`, `setblock_states` and `fill_states`).

use mako_world_v774::{AIR, BlockState};

use super::{Cell, How};
use crate::v774::world::ServerWorld;

/// What a command does with the block that is there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::v774) enum Instead {
    /// It is gone, with what it holds.
    Replace,
    /// It breaks: it and what it holds drop.
    Destroy,
    /// It stays; only air is replaced.
    Keep,
    /// Like [`Self::Replace`], but no block hears of it, and the new one is put exactly as it was typed.
    Strict,
}

impl ServerWorld {
    /// `/setblock`. `named` are the properties that the command names. False: nothing changed.
    pub(in crate::v774) fn command_sets(
        &mut self,
        at: Cell,
        state: BlockState,
        named: &[&str],
        instead: Instead,
    ) -> bool {
        let Some(mut before) = self.loaded_block(at) else {
            return false;
        };
        match instead {
            Instead::Keep if before != AIR => return false,
            Instead::Strict => return self.change(at, state, How::STRICT),
            Instead::Destroy => {
                self.ground().break_block(at, true);
                before = self.loaded_block(at).unwrap_or(AIR);
            }
            _ => {}
        }
        let put = self.command_puts(at, state, named);
        if put || instead == Instead::Destroy {
            self.command_tells(at, before);
        }
        put || instead == Instead::Destroy
    }

    /// Puts a block as both commands do, without what they tell afterwards: first its six neighbours have
    /// their say, but what the command names stays as it was typed.
    pub(in crate::v774) fn command_puts(
        &mut self,
        at: Cell,
        state: BlockState,
        named: &[&str],
    ) -> bool {
        let mut ground = self.ground();
        let settled = ground.settled(at, state);
        // A block that would break is put as it was typed.
        let put = if settled == AIR {
            state
        } else if ground.block_of(settled) != ground.block_of(state) {
            // Not recorded: a block that becomes another one has no such properties to go back.
            settled
        } else {
            named.iter().fold(settled, |settled, key| {
                let typed = ground.registry().property(state, key);
                typed.map_or(settled, |value| ground.with(settled, key, value))
            })
        };
        ground.set(at, put, How::COMMAND)
    }

    /// What follows when the command is through with its blocks: the one that was there `before`, then the six
    /// neighbours, who hear of the new one.
    pub(in crate::v774) fn command_tells(&mut self, at: Cell, before: BlockState) {
        let Some(now) = self.loaded_block(at) else {
            return;
        };
        if let Some(kind) = self.ticks.kind_of(before).filter(|_| before != now) {
            kind.gone(&mut self.ground(), at, before, now, How::COMMAND);
        }
        let from = self.ticks.block_of(now);
        self.ground().update_around(at, from);
    }
}
