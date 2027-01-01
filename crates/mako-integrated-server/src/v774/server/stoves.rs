use mako_protocol::packet::Packet;
use mako_protocol::v774::hud::clientbound::LevelEvent;
use mako_protocol::v774::play::BlockPos;

use super::State;
use crate::v774::brewing::STAND;
use crate::v774::furnace::Cooker;
use crate::v774::items::Rng;
use crate::v774::session::{Output, Phase, popped_out};

/// The sound of bottles that are done.
const LEVEL_EVENT_BREWED: i32 = 1035;
const HAS_BOTTLE: [&str; 3] = ["has_bottle_0", "has_bottle_1", "has_bottle_2"];

impl State {
    pub(super) fn tick_stoves(&mut self) {
        self.work_stoves();
        for peer in self.peers.values_mut() {
            let mut out = Output::default();
            if let Err(error) = peer.session.sync_stove(&mut out) {
                log::warn!("cannot show what a block does: {error}");
            }
            for payload in out.own {
                let _ = peer.tx.send(payload);
            }
        }
    }

    fn work_stoves(&mut self) {
        let keys = {
            let chests = self
                .config
                .chests
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let mut keys = chests.stove_keys();
            keys.extend(chests.awake_stands());
            keys
        };
        if keys.is_empty() {
            return;
        }
        let reach = f64::from(self.config.simulation().max(2) + 1) * 16.0;
        let centres: Vec<[f64; 3]> = self
            .peers
            .values()
            .filter(|peer| peer.session.phase() == Phase::Play)
            .map(|peer| peer.session.position())
            .collect();
        for (x, y, z) in keys {
            let near = centres.iter().any(|centre| {
                (centre[0] - f64::from(x)).abs() <= reach
                    && (centre[2] - f64::from(z)).abs() <= reach
            });
            if !near {
                continue;
            }
            let Some(state) = self.world.block(x, y, z) else {
                continue;
            };
            if self.config.blocks.short_name(state) == Some(STAND) {
                self.work_stand(BlockPos { x, y, z }, state);
                continue;
            }
            let Some(cooker) = self.config.blocks.short_name(state).and_then(Cooker::of) else {
                continue;
            };
            let lit = self
                .config
                .chests
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .tick_stove((x, y, z), cooker, &self.config.recipes, &self.config.items);
            let wanted = if lit { "true" } else { "false" };
            if self.config.blocks.property(state, "lit") == Some(wanted) {
                continue;
            }
            if let Some(turned) = self.config.blocks.with_property(state, "lit", wanted) {
                drop(self.set_block(BlockPos { x, y, z }, turned));
                if let Ok(light) = self.world.light_update(x >> 4, z >> 4).encode() {
                    self.broadcast(&[light]);
                }
            }
        }
    }

    fn work_stand(&mut self, pos: BlockPos, state: u32) {
        let brewed = self
            .config
            .chests
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .tick_stand((pos.x, pos.y, pos.z), &self.config.items);
        let blocks = &self.config.blocks;
        let hung = brewed.bottles.map(|has| if has { "true" } else { "false" });
        let wanted: [(&str, &str); 3] = std::array::from_fn(|slot| (HAS_BOTTLE[slot], hung[slot]));
        let differs = wanted
            .iter()
            .any(|&(key, has)| blocks.property(state, key) != Some(has));
        if differs && let Some(changed) = blocks.with_properties(state, &wanted) {
            drop(self.set_block(pos, changed));
        }
        if let Some(bottle) = brewed.left_over {
            let mut rng = Rng::new(self.tick);
            self.spawn_drops(vec![popped_out(bottle, pos, &mut rng)]);
        }
        let event = LevelEvent {
            event: LEVEL_EVENT_BREWED,
            location: pos,
            data: 0,
            global: false,
        };
        if brewed.done
            && let Ok(payload) = event.encode()
        {
            self.broadcast(&[payload]);
        }
    }
}
