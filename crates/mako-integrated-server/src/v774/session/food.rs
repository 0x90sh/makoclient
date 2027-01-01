//! Eating and drinking: the client holds the use key and the server says when the item is gone.

use mako_protocol::v774::entities::clientbound::EntityEvent;
use mako_protocol::v774::metadata::clientbound::SetEntityData;
use mako_protocol::v774::metadata::{EntityDataEntry, EntityDataValue};
use mako_protocol::v774::slot::Slot;
use serde_json::Value;

use super::{MAIN_HAND, Output, PlayerMode, SOUND_CATEGORY_PLAYERS, Session, SessionError};
use crate::v774::effects::effects_of;
use crate::v774::mobs::named_sound_payload;
use crate::v774::vitals::MAX_FOOD;

const DATA_LIVING_FLAGS: u8 = 8;
const FLAG_HAND_ACTIVE: i8 = 0x01;
const FLAG_OFF_HAND: i8 = 0x02;
const EVENT_FINISHED_USING: i8 = 9;
const DEFAULT_CONSUME_SECONDS: f64 = 1.6;
const TICKS_PER_SECOND: f64 = 20.0;
const MAX_CONSUME_TICKS: u32 = 1200;
const BITE_INTERVAL: u32 = 4;
const EAT_SOUND: &str = "entity.generic.eat";
const BURP_SOUND: &str = "entity.player.burp";
const DRINK_SOUND: &str = "entity.generic.drink";
const CLEARS_EFFECTS: &str = "minecraft:clear_all_effects";
const POTION: &str = "minecraft:potion";
const EAT_VOLUME: f32 = 0.5;

/// What the last sip does beside feeding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum After {
    Nothing,
    ClearsEffects,
    Potion,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Meal {
    nutrition: i32,
    saturation: f32,
    can_always_eat: bool,
    ticks: u32,
    drink: bool,
    after: After,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Eating {
    hand: i32,
    item_id: i32,
    left: u32,
    meal: Meal,
}

fn hand_index(hand: i32) -> usize {
    usize::from(hand != MAIN_HAND)
}

impl Session {
    fn meal(&self, item_id: i32) -> Option<Meal> {
        let id = u16::try_from(item_id).ok()?;
        let components = &self.config.items.item(id)?.components;
        let consumable = components.get("minecraft:consumable");
        let seconds = consumable
            .and_then(|consumable| consumable.get("consume_seconds"))
            .and_then(Value::as_f64)
            .unwrap_or(DEFAULT_CONSUME_SECONDS);
        let ticks = ((seconds * TICKS_PER_SECOND).round() as u32).clamp(1, MAX_CONSUME_TICKS);
        let Some(food) = components.get("minecraft:food") else {
            let effects = consumable?.get("on_consume_effects");
            let mut effects = effects.and_then(Value::as_array).into_iter().flatten();
            let clears = effects
                .any(|effect| effect.get("type").and_then(Value::as_str) == Some(CLEARS_EFFECTS));
            let after = if clears {
                After::ClearsEffects
            } else if self.config.items.name(id) == Some(POTION) {
                After::Potion
            } else {
                return None;
            };
            return Some(Meal {
                nutrition: 0,
                saturation: 0.0,
                can_always_eat: true,
                ticks,
                drink: true,
                after,
            });
        };
        let nutrition = food.get("nutrition").and_then(Value::as_i64)?;
        let saturation = food.get("saturation").and_then(Value::as_f64)?;
        Some(Meal {
            nutrition: i32::try_from(nutrition).ok()?,
            saturation: saturation as f32,
            can_always_eat: food.get("can_always_eat").and_then(Value::as_bool) == Some(true),
            ticks,
            drink: false,
            after: After::Nothing,
        })
    }

    pub(super) fn start_eating(
        &mut self,
        hand: i32,
        out: &mut Output,
    ) -> Result<bool, SessionError> {
        let item_id = self.held_ids()[hand_index(hand)];
        let Some(meal) = self.meal(item_id) else {
            return Ok(false);
        };
        if self.mode != PlayerMode::Creative && !meal.can_always_eat && self.vitals.food >= MAX_FOOD
        {
            return Ok(true);
        }
        if self
            .eating
            .is_some_and(|eating| eating.hand == hand && eating.item_id == item_id)
        {
            return Ok(true);
        }
        self.eating = Some(Eating {
            hand,
            item_id,
            left: meal.ticks,
            meal,
        });
        let off = if hand == MAIN_HAND { 0 } else { FLAG_OFF_HAND };
        self.send_using(FLAG_HAND_ACTIVE | off, out)?;
        Ok(true)
    }

    fn send_using(&mut self, flags: i8, out: &mut Output) -> Result<(), SessionError> {
        out.send_all(&SetEntityData {
            entity_id: self.entity_id,
            entries: vec![EntityDataEntry {
                index: DATA_LIVING_FLAGS,
                value: EntityDataValue::Byte(flags),
            }],
        })
    }

    pub(super) fn stop_eating(&mut self, out: &mut Output) -> Result<(), SessionError> {
        if self.eating.take().is_some() {
            self.send_using(0, out)?;
        }
        Ok(())
    }

    pub(super) fn stop_eating_in(
        &mut self,
        hand: i32,
        out: &mut Output,
    ) -> Result<(), SessionError> {
        if self.eating.is_some_and(|eating| eating.hand == hand) {
            self.stop_eating(out)?;
        }
        Ok(())
    }

    pub(super) fn tick_eating(&mut self, out: &mut Output) -> Result<(), SessionError> {
        let Some(mut eating) = self.eating else {
            return Ok(());
        };
        if self.vitals.dead
            || self.is_spectator()
            || self.held_ids()[hand_index(eating.hand)] != eating.item_id
        {
            return self.stop_eating(out);
        }
        eating.left = eating.left.saturating_sub(1);
        if eating.left > 0 {
            self.eating = Some(eating);
            if eating.left.is_multiple_of(BITE_INTERVAL) {
                let pitch = 0.9 + 0.2 * self.rng.unit() as f32;
                let sound = if eating.meal.drink {
                    DRINK_SOUND
                } else {
                    EAT_SOUND
                };
                self.mouth_sound(sound, pitch, false, out);
            }
            return Ok(());
        }
        self.finish_eating(eating, out)
    }

    fn mouth_sound(&mut self, name: &str, pitch: f32, own_too: bool, out: &mut Output) {
        let seed = (self.rng.unit() * f64::from(u32::MAX)) as i64;
        let payload = named_sound_payload(
            name,
            SOUND_CATEGORY_PLAYERS,
            self.position,
            EAT_VOLUME,
            pitch,
            seed,
        );
        if own_too {
            out.broadcast.extend(payload);
        } else {
            out.others.extend(payload);
        }
    }

    fn finish_eating(&mut self, eating: Eating, out: &mut Output) -> Result<(), SessionError> {
        self.eating = None;
        out.send(&EntityEvent {
            entity_id: self.entity_id,
            status: EVENT_FINISHED_USING,
        })?;
        self.send_using(0, out)?;
        self.vitals
            .eat(eating.meal.nutrition, eating.meal.saturation);
        let pitch = 0.9 + 0.1 * self.rng.unit() as f32;
        let sound = if eating.meal.drink {
            DRINK_SOUND
        } else {
            BURP_SOUND
        };
        self.mouth_sound(sound, pitch, true, out);
        let effects = match eating.meal.after {
            After::Potion => {
                effects_of(&self.inventory.player_slots[self.hand_menu_slot(eating.hand)])
            }
            After::ClearsEffects => {
                if !crate::v774::effects::m(70) { self.clear_effects(out)?; }
                Vec::new()
            }
            After::Nothing => Vec::new(),
        };
        // Used up before the effects come: who dies of them must not leave the full bottle behind.
        let changed = if self.mode.mortal() {
            self.use_up(eating, out)
        } else {
            Vec::new()
        };
        let mut healed = false;
        for effect in effects {
            healed |= self.drink_effect(effect, out)?;
        }
        if !self.mode.mortal() {
            return if healed {
                self.send_health(out)
            } else {
                Ok(())
            };
        }
        self.send_slot_updates(&changed, out)?;
        self.send_health(out)
    }

    /// Takes one of the stack and puts back what is left of it. Returns the slots that changed.
    fn use_up(&mut self, eating: Eating, out: &mut Output) -> Vec<usize> {
        let remainder = u16::try_from(eating.item_id)
            .ok()
            .and_then(|id| self.config.items.use_remainder(id))
            .map(|id| Slot {
                count: 1,
                item_id: i32::from(id),
                added: Vec::new(),
                removed: Vec::new(),
            });
        let menu = self.hand_menu_slot(eating.hand);
        let slot = &mut self.inventory.player_slots[menu];
        slot.count -= 1;
        let mut changed = vec![menu];
        if slot.count <= 0 {
            *slot = remainder.unwrap_or_else(Slot::empty);
        } else if let Some(remainder) = remainder {
            let (more, rest) = self.inventory.insert_stack(remainder, &self.config.items);
            changed.extend(more);
            if !rest.is_empty() {
                self.throw(rest, out);
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use mako_protocol::v774::entities::serverbound::UseItem;
    use mako_protocol::v774::slot::{DataComponent, PotionContents};
    use mako_world_v774::ItemRegistry;

    use super::super::{HOTBAR_MENU_FIRST, ServerConfig};
    use super::*;
    use crate::save::GameMode;

    const ITEMS: &[u8] = br##"{"minecraft:air": {}, "minecraft:bowl": {},
        "minecraft:apple": {"components": {"minecraft:consumable": {},
            "minecraft:food": {"nutrition": 4, "saturation": 2.4}}},
        "minecraft:dried_kelp": {"components": {
            "minecraft:consumable": {"consume_seconds": 0.8},
            "minecraft:food": {"nutrition": 1, "saturation": 0.6}}},
        "minecraft:mushroom_stew": {"components": {"minecraft:consumable": {},
            "minecraft:food": {"nutrition": 6, "saturation": 7.2},
            "minecraft:use_remainder": {"id": "minecraft:bowl", "count": 1}}},
        "minecraft:bucket": {},
        "minecraft:milk_bucket": {"components": {
            "minecraft:consumable": {"animation": "drink",
                "on_consume_effects": [{"type": "minecraft:clear_all_effects"}]},
            "minecraft:use_remainder": {"id": "minecraft:bucket", "count": 1}}},
        "minecraft:glass_bottle": {},
        "minecraft:potion": {"components": {
            "minecraft:consumable": {"animation": "drink"},
            "minecraft:use_remainder": {"id": "minecraft:glass_bottle", "count": 1}}}}"##;

    fn eater(name: &str, count: i32) -> Session {
        let items = ItemRegistry::from_items_report(ITEMS).unwrap();
        let item_id = i32::from(items.index(name).unwrap());
        let mut session = Session::new(ServerConfig {
            game_mode: GameMode::Survival,
            items: Arc::new(items),
            ..Default::default()
        });
        session.inventory.player_slots[HOTBAR_MENU_FIRST] = Slot {
            count,
            item_id,
            added: Vec::new(),
            removed: Vec::new(),
        };
        session.vitals.food = 10;
        session.vitals.saturation = 0.0;
        session
    }

    fn ticks(session: &mut Session, count: u32) {
        for _ in 0..count {
            session.tick_eating(&mut Output::default()).unwrap();
        }
    }

    #[test]
    fn food_is_gone_after_its_own_time() {
        for (name, time, food) in [
            ("minecraft:apple", 32, 14),
            ("minecraft:dried_kelp", 16, 11),
        ] {
            let mut session = eater(name, 2);
            assert!(session.start_eating(0, &mut Output::default()).unwrap());
            ticks(&mut session, time - 1);
            assert_eq!(session.vitals.food, 10, "{name}");
            ticks(&mut session, 1);
            assert_eq!(session.vitals.food, food, "{name}");
            assert_eq!(session.inventory.player_slots[HOTBAR_MENU_FIRST].count, 1);
        }
    }

    #[test]
    fn a_stew_leaves_its_bowl_and_a_release_keeps_the_food() {
        let mut session = eater("minecraft:mushroom_stew", 1);
        session.start_eating(0, &mut Output::default()).unwrap();
        ticks(&mut session, 20);
        session.stop_eating(&mut Output::default()).unwrap();
        ticks(&mut session, 40);
        assert_eq!(
            session.hand_item_name(0).as_deref(),
            Some("minecraft:mushroom_stew")
        );
        session.start_eating(0, &mut Output::default()).unwrap();
        ticks(&mut session, 32);
        assert_eq!(session.hand_item_name(0).as_deref(), Some("minecraft:bowl"));
        assert_eq!(session.vitals.food, 16);
    }

    #[test]
    fn milk_is_drunk_on_a_full_stomach_and_leaves_its_bucket() {
        let mut session = eater("minecraft:milk_bucket", 1);
        session.vitals.food = MAX_FOOD;
        session.start_eating(0, &mut Output::default()).unwrap();
        ticks(&mut session, 31);
        assert_eq!(
            session.hand_item_name(0).as_deref(),
            Some("minecraft:milk_bucket")
        );
        ticks(&mut session, 1);
        assert_eq!(
            session.hand_item_name(0).as_deref(),
            Some("minecraft:bucket")
        );
        assert_eq!(session.vitals.food, MAX_FOOD);
    }

    /// Scene `eat_potion_plain` on the real server (run 53169258267): a potion without contents.
    #[test]
    fn a_plain_potion_is_drunk_and_leaves_its_bottle() {
        let mut session = eater("minecraft:potion", 1);
        assert!(session.start_eating(0, &mut Output::default()).unwrap());
        ticks(&mut session, 31);
        assert_eq!(
            session.hand_item_name(0).as_deref(),
            Some("minecraft:potion")
        );
        ticks(&mut session, 1);
        assert_eq!(
            session.hand_item_name(0).as_deref(),
            Some("minecraft:glass_bottle")
        );
        assert_eq!(session.vitals.food, 10);
    }

    #[test]
    fn who_dies_of_a_drink_has_emptied_the_bottle() {
        let mut session = eater("minecraft:potion", 1);
        session.phase = super::super::Phase::Play;
        let harming = PotionContents {
            potion_id: Some(27),
            custom_color: None,
            custom_effects: Vec::new(),
            custom_name: None,
        };
        session.inventory.player_slots[HOTBAR_MENU_FIRST].added =
            vec![DataComponent::PotionContents(Box::new(harming))];
        session.vitals.health = 12.0;
        session.start_eating(0, &mut Output::default()).unwrap();
        ticks(&mut session, 31);
        let mut out = Output::default();
        session.tick_eating(&mut out).unwrap();
        assert!(session.vitals.dead);
        let bottle = session.config.items.index("minecraft:glass_bottle");
        let dropped: Vec<i32> = out.drops.iter().map(|drop| drop.stack.item_id).collect();
        assert_eq!(dropped, [i32::from(bottle.unwrap())]);
    }

    #[test]
    fn a_full_player_does_not_eat() {
        let mut session = eater("minecraft:apple", 1);
        session.vitals.food = MAX_FOOD;
        session.start_eating(0, &mut Output::default()).unwrap();
        assert!(session.eating.is_none());
        let used = UseItem {
            hand: 0,
            sequence: 1,
            yaw: 0.0,
            pitch: 0.0,
        };
        session.put_on_held(&used, &mut Output::default()).unwrap();
        assert!(session.hand_item_name(0).is_some());
    }
}
