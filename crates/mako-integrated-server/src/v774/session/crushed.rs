//! Something heavy comes down on the player (`1.21.11-hazards/falling.json`).

use mako_protocol::v774::hud::clientbound::DamageEvent;

use super::{Output, Session, SessionError};
use crate::v774::falling::Crush;
use crate::v774::mobs::hit_knockback;

const HELMET: usize = 5;
/// What any helmet lets through before armour takes its share, and what that costs it: the helmet
/// wears by the whole strength and then like the other pieces by what is left.
const HELMET_LETS_THROUGH: f32 = 0.75;
/// The blow of a mob pushes as hard.
const PUSH: f64 = 0.4;
/// Nearer to the middle there is no direction.
const MIDDLE: f64 = 1.0e-4;

impl Session {
    /// Whether something that landed hurts this player.
    pub(crate) fn is_under(&self, crush: &Crush) -> bool {
        self.vulnerable() && crush.touches(self.position, self.size().height.into())
    }

    pub(crate) fn crushed(&mut self, crush: &Crush, out: &mut Output) -> Result<(), SessionError> {
        let worn = &self.inventory.player_slots[HELMET];
        let name = u16::try_from(worn.item_id)
            .ok()
            .filter(|_| !worn.is_empty())
            .and_then(|id| self.config.items.name(id));
        let helmet = name.is_some_and(|name| name.ends_with("_helmet"));
        let share = if helmet { HELMET_LETS_THROUGH } else { 1.0 };
        let amount = crush.damage * share;
        let counted = self.vitals.counted(amount) / share;
        let event = DamageEvent {
            entity_id: self.entity_id,
            source_type_id: crush.damage_type,
            source_cause_id: Some(crush.entity_id),
            source_direct_id: Some(crush.entity_id),
            source_position: None,
        };
        let way = [0, 2].map(|axis| self.position[axis] - crush.at[axis]);
        let length = way[0].hypot(way[1]);
        let direction = if length < MIDDLE {
            let (sin, cos) = (self.rng.unit() * std::f64::consts::TAU).sin_cos();
            [cos, sin]
        } else {
            way.map(|part| part / length)
        };
        let push = hit_knockback(direction, PUSH, self.on_ground);
        self.take_hit(amount, event, Some(push), out)?;
        if helmet {
            self.wear_piece(HELMET, counted, crush.damage_type, out)?;
        }
        Ok(())
    }
}
