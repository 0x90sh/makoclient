//! The game rules about the player's own body (`1.21.11-game-rules`, runs 53168376797 and
//! 53175092314).

use super::{EVENT_DROWN, EntityEvent, Hazard, Output, Rule, Rules, Session, SessionError};

/// Whether this hazard hurts players here. All else about it stays: who stands in fire still burns,
/// and the air still runs out.
pub(super) fn hurts(rules: &Rules, hazard: Hazard) -> bool {
    match hazard {
        Hazard::Fall => rules.truth(Rule::FallDamage),
        Hazard::Drown => rules.truth(Rule::DrowningDamage),
        Hazard::Lava | Hazard::InFire | Hazard::OnFire => rules.truth(Rule::FireDamage),
        Hazard::Starve | Hazard::Cactus | Hazard::InWall | Hazard::Void => true,
    }
}

impl Session {
    #[cfg(test)]
    pub(in crate::v774) fn wear_for_trial(&mut self, boots: mako_protocol::v774::slot::Slot) {
        self.inventory.player_slots[8] = boots;
    }

    pub(in crate::v774) fn set_rules(&mut self, rules: Rules) {
        self.config.rules = rules;
    }

    pub(super) fn rule(&self, rule: Rule) -> bool {
        self.config.rules.truth(rule)
    }

    /// The moment when the air is used up, whether it hurts or not.
    pub(super) fn send_gasp(&self, out: &mut Output) -> Result<(), SessionError> {
        out.send_all(&EntityEvent {
            entity_id: self.entity_id,
            status: EVENT_DROWN,
        })
    }
}
