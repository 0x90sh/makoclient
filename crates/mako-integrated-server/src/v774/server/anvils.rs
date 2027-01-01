//! Anvils get worse while they are used.

use mako_protocol::packet::Packet;
use mako_protocol::v774::hud::clientbound::LevelEvent;
use mako_protocol::v774::play::BlockPos;
use mako_world_v774::AIR;

use super::super::anvil::next_stage;
use super::State;

/// The level events of a taken result (`tools/server-probe/anvil.py`, run 53183404110). The client
/// makes the sounds.
const USED: i32 = 1030;
const BROKEN: i32 = 1029;

impl State {
    /// Somebody took what an anvil made, which may leave it worse or break it. Its windows stay open
    /// until it breaks.
    pub(super) fn use_anvil(&mut self, pos: BlockPos, wears: bool) {
        let blocks = self.config.blocks.clone();
        let Some(state) = self.world.block(pos.x, pos.y, pos.z) else {
            return;
        };
        let stage = blocks.short_name(state).unwrap_or_default();
        if !stage.ends_with("anvil") {
            return;
        }
        let worse = next_stage(stage).and_then(|stage| {
            let fresh = blocks.default_state(stage)?;
            let facing = blocks.property(state, "facing");
            let turned = facing.and_then(|facing| blocks.with_property(fresh, "facing", facing));
            Some(turned.unwrap_or(fresh))
        });
        let event = LevelEvent {
            event: match worse {
                None if wears => BROKEN,
                _ => USED,
            },
            location: pos,
            data: 0,
            global: false,
        };
        self.broadcast(&event.encode().into_iter().collect::<Vec<_>>());
        match worse {
            _ if !wears => {}
            Some(worse) => self.put_block(pos, worse),
            None => drop(self.set_block(pos, AIR)),
        }
    }
}
