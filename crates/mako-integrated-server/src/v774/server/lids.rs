//! The lids of chests, barrels and shulker boxes, for everybody who sees them
//! (`1.21.11-double-chests`; boxes: run 53169135405).

use std::collections::BTreeMap;

use mako_protocol::packet::Packet;
use mako_protocol::v774::hud::clientbound::BlockEvent;
use mako_protocol::v774::play::BlockPos;

use super::State;
use crate::v774::boxes::is_box;
use crate::v774::chests::{ENDER_CHEST, Storage, has_lid};
use crate::v774::items::Rng;
use crate::v774::mob_sounds as snd;
use crate::v774::mobs::sound_payload;

/// The block event that says how many players hold a chest open.
const EVENT_VIEWERS: u8 = 1;
/// The real server repeats it this often while a chest is open, but not for a shulker box.
const REPEAT_TICKS: u64 = 5;
const SOURCE_BLOCKS: i32 = 4;
const VOLUME: f32 = 0.5;

/// How many players look into what is open.
pub type Lids = BTreeMap<Storage, usize>;

/// The sounds of a storage block that opens and closes.
fn sounds(block: &str) -> (i32, i32) {
    match block {
        "barrel" => (snd::BARREL_OPEN, snd::BARREL_CLOSE),
        _ if is_box(block) => (snd::SHULKER_BOX_OPEN, snd::SHULKER_BOX_CLOSE),
        ENDER_CHEST => (snd::ENDER_CHEST_OPEN, snd::ENDER_CHEST_CLOSE),
        _ if block.contains("weathered") => (
            snd::WEATHERED_COPPER_CHEST_OPEN,
            snd::WEATHERED_COPPER_CHEST_CLOSE,
        ),
        _ if block.contains("oxidized") => (
            snd::OXIDIZED_COPPER_CHEST_OPEN,
            snd::OXIDIZED_COPPER_CHEST_CLOSE,
        ),
        _ if block.contains("copper") => (snd::COPPER_CHEST_OPEN, snd::COPPER_CHEST_CLOSE),
        _ => (snd::CHEST_OPEN, snd::CHEST_CLOSE),
    }
}

impl State {
    pub(super) fn update_lids(&mut self, tick: bool) {
        let mut now = Lids::new();
        for storage in self.peers.values().filter_map(|p| p.session.open_storage()) {
            *now.entry(storage).or_default() += 1;
        }
        if now.is_empty() && self.lids.is_empty() {
            return;
        }
        let repeat = tick && self.tick.is_multiple_of(REPEAT_TICKS);
        let before = std::mem::replace(&mut self.lids, now.clone());
        for storage in before.keys().filter(|storage| !now.contains_key(storage)) {
            self.lid_moves(*storage, 0, true, true);
        }
        for (storage, viewers) in now {
            let known = before.get(&storage).copied();
            let changed = known != Some(viewers);
            if changed || repeat {
                self.lid_moves(storage, viewers, known.is_none(), changed);
            }
        }
    }

    /// Before the world is saved for the last time: an open barrel would stay open.
    pub(super) fn shut_lids(&mut self) {
        for storage in std::mem::take(&mut self.lids).into_keys() {
            self.lid_moves(storage, 0, true, true);
        }
    }

    /// Tells everybody how many players hold the storage open. `turns`: it opens or closes now.
    /// `changed`: there are more or fewer than before.
    fn lid_moves(&mut self, storage: Storage, viewers: usize, turns: bool, changed: bool) {
        let mut halves = Vec::new();
        for (x, y, z) in storage.keys() {
            let state = self.world.block(x, y, z).unwrap_or_default();
            let name = self.config.blocks.short_name(state);
            if let Some(name) = name.filter(|name| has_lid(name)) {
                halves.push((BlockPos { x, y, z }, state, name.to_string()));
            }
        }
        let Some((_, state, name)) = halves.first().cloned() else {
            return;
        };
        if is_box(&name) && !changed {
            return;
        }
        let count = halves.len() as f64;
        let mut middle = [0.0; 3];
        for (at, ..) in &halves {
            for (sum, cell) in middle.iter_mut().zip([at.x, at.y, at.z]) {
                *sum += (f64::from(cell) + 0.5) / count;
            }
        }
        let mut payloads = Vec::new();
        if name == "barrel" {
            if !turns {
                return;
            }
            let open = if viewers > 0 { "true" } else { "false" };
            let turned = self.config.blocks.with_property(state, "open", open);
            // It sounds from its lid.
            let ahead = match self.config.blocks.property(state, "facing") {
                Some("up") => [0.0, 0.5, 0.0],
                Some("down") => [0.0, -0.5, 0.0],
                Some("north") => [0.0, 0.0, -0.5],
                Some("south") => [0.0, 0.0, 0.5],
                Some("west") => [-0.5, 0.0, 0.0],
                Some("east") => [0.5, 0.0, 0.0],
                _ => [0.0; 3],
            };
            for (sum, half) in middle.iter_mut().zip(ahead) {
                *sum += half;
            }
            let at = halves[0].0;
            if let Some(turned) = turned {
                self.set_block(at, turned);
            }
        } else {
            for (at, state, _) in &halves {
                let event = BlockEvent {
                    location: *at,
                    b0: EVENT_VIEWERS,
                    b1: viewers.min(255) as u8,
                    block_id: self.config.blocks.block_protocol_id(*state).unwrap_or(0),
                };
                payloads.extend(event.encode());
            }
        }
        if turns {
            let (open, close) = sounds(&name);
            let sound = if viewers > 0 { open } else { close };
            let mut rng = Rng::new(self.tick);
            // From 0.9 to 1 in the recordings.
            let pitch = 0.9 + 0.1 * rng.unit() as f32;
            let seed = (rng.unit() * i64::MAX as f64) as i64;
            payloads.extend(sound_payload(
                sound,
                SOURCE_BLOCKS,
                middle,
                VOLUME,
                pitch,
                seed,
            ));
        }
        self.broadcast(&payloads);
    }
}
