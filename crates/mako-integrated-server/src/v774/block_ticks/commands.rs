//! What `/setblock` and `/fill` do to a cell (`1.21.11-block-order`, `setblock_states` and `fill_states`).

use mako_world_v774::{AIR, BlockState};

use super::{Cell, How};
use crate::v774::commands::Instead;
use crate::v774::world::ServerWorld;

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
            Instead::Strict if !super::fault(49) => return self.change(at, state, How::STRICT),
            Instead::Destroy => {
                self.ground().break_block(at, true);
                if !super::fault(41) {
                    before = self.loaded_block(at).unwrap_or(AIR);
                }
            }
            _ => {}
        }
        let put = self.command_puts(at, state, named);
        if put || instead == Instead::Destroy && !super::fault(43) {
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
        let put = if super::fault(72) {
            state
        } else if settled == AIR && !super::fault(38) {
            state
        } else if ground.block_of(settled) != ground.block_of(state) {
            // Not recorded: a block that becomes another one has no such properties to go back.
            if super::fault(39) { state } else { settled }
        } else if super::fault(37) {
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
        if let Some(kind) = self
            .ticks
            .kind_of(before)
            .filter(|_| before != now && !super::fault(40))
        {
            kind.gone(&mut self.ground(), at, before, now, How::COMMAND);
        }
        let from = self
            .ticks
            .block_of(if super::fault(42) { before } else { now });
        self.ground().update_around(at, from);
    }
}
