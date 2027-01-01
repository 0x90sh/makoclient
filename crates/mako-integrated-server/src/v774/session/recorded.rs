//! Puts a player into the state a recorded scene begins with (`server/hazard_tests.rs`).

use mako_protocol::v774::slot::Slot;

use super::{Output, PlayerMode, Session};
use crate::v774::vitals::Vitals;

/// The menu slot of the boots; the other pieces are above them.
const BOOTS: usize = 8;
const FIRST_HOTBAR: usize = 36;

impl Session {
    pub(in crate::v774) fn start_recorded(
        &mut self,
        at: [f64; 3],
        on_ground: bool,
        set: impl FnOnce(&mut Vitals),
    ) {
        self.position = at;
        self.last_move = Some(at);
        self.on_ground = on_ground;
        self.vitals = Vitals::new();
        set(&mut self.vitals);
    }

    /// The keys that were down already.
    pub(in crate::v774) fn hold_recorded(&mut self, sneaks: bool, sprints: bool) {
        self.sneaking = sneaks;
        self.sprinting = sprints;
    }

    /// How many ticks the player has been in the world already.
    pub(in crate::v774) fn age_recorded(&mut self, ticks: u64) {
        self.ticks = ticks;
    }

    /// As if the player had just joined where the scene begins.
    pub(in crate::v774) fn join_recorded(&mut self) {
        self.new_body();
    }

    pub(in crate::v774) fn mode_recorded(&mut self, mode: PlayerMode) {
        self.mode = mode;
    }

    /// `piece` counts from the feet.
    pub(in crate::v774) fn wear_recorded(&mut self, piece: usize, item: &str) {
        let id = self.config.items.index(item).unwrap();
        self.inventory.player_slots[BOOTS - piece] = Slot {
            count: 1,
            item_id: i32::from(id),
            added: Vec::new(),
            removed: Vec::new(),
        };
    }

    pub(in crate::v774) fn carry_recorded(&mut self, item: &str, count: i32) {
        let id = self.config.items.index(item).unwrap();
        let slot = &mut self.inventory.player_slots[FIRST_HOTBAR];
        (slot.item_id, slot.count) = (i32::from(id), count);
    }

    /// What `/damage` does.
    pub(in crate::v774) fn wound_recorded(&mut self, amount: f32) {
        self.take_damage(amount, None, None, &mut Output::default())
            .unwrap();
    }

    pub(in crate::v774) fn recorded_vitals(&mut self) -> &mut Vitals {
        &mut self.vitals
    }
}
