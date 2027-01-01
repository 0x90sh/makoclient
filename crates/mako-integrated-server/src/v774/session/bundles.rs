//! Bundles: what they hold is thrown out by hand, and the wheel chooses what a click takes
//! (`1.21.11-bundle-use`, `1.21.11-own-bundles`).

use mako_protocol::v774::slot::serverbound::SelectBundleItem;
use mako_world_v774::bundle;
use mako_world_v774::inventory::PLAYER_MENU_SLOTS;

use super::food::{FLAG_HAND_ACTIVE, FLAG_OFF_HAND};
use super::{EYE_HEIGHT, MAIN_HAND, Output, SOUND_CATEGORY_PLAYERS, Session, SessionError};
use crate::v774::mobs::sound_payload;

/// `bundle_hold`: the first stack comes at once, the second 12 ticks later, then one every 2 ticks.
const FIRST_WAIT: u32 = 12;
const WAIT: u32 = 2;
/// `bundle_sneak`: the player's own eye height there, and the stacks come 0.3 under it.
const SNEAKING_EYE_HEIGHT: f64 = 1.27;
const DROP_CONTENTS: i32 = 235;
const DROP_VOLUME: f32 = 0.8;
/// The number in Select Bundle Item that takes a choice back.
const NOTHING: i32 = -1;
const EMPTY_HAND: i32 = 0;

/// A bundle whose use key is held, also when it is empty.
#[derive(Debug, Clone, Copy)]
pub(super) struct Emptying {
    hand: i32,
    item_id: i32,
    wait: u32,
}

impl Session {
    fn item_in(&self, hand: i32) -> i32 {
        self.held_ids()[usize::from(hand != MAIN_HAND)]
    }

    /// Whether the item in `hand` is a bundle, which is in use from now on.
    pub(super) fn use_bundle(&mut self, hand: i32, out: &mut Output) -> Result<bool, SessionError> {
        let menu = self.hand_menu_slot(hand);
        if !bundle::is_bundle(&self.config.items, &self.inventory.player_slots[menu]) {
            return Ok(false);
        }
        let item_id = self.item_in(hand);
        if self
            .emptying
            .is_some_and(|now| now.hand == hand && now.item_id == item_id)
        {
            return Ok(true);
        }
        self.eating = None;
        self.emptying = Some(Emptying {
            hand,
            item_id,
            wait: FIRST_WAIT,
        });
        let off = if hand == MAIN_HAND { 0 } else { FLAG_OFF_HAND };
        self.send_using(FLAG_HAND_ACTIVE | off, out)?;
        self.throw_from_bundle(menu, out)?;
        Ok(true)
    }

    pub(super) fn stop_emptying(&mut self, out: &mut Output) -> Result<(), SessionError> {
        let Some(emptying) = self.emptying.take() else {
            return Ok(());
        };
        let off = emptying.hand != MAIN_HAND;
        self.send_using(if off { FLAG_OFF_HAND } else { 0 }, out)
    }

    /// Another slot of the hotbar was chosen.
    pub(super) fn stop_emptying_in(
        &mut self,
        hand: i32,
        out: &mut Output,
    ) -> Result<(), SessionError> {
        if self.emptying.is_some_and(|now| now.hand == hand) {
            self.stop_emptying(out)?;
        }
        Ok(())
    }

    pub(super) fn tick_emptying(&mut self, out: &mut Output) -> Result<(), SessionError> {
        let Some(emptying) = &mut self.emptying else {
            return Ok(());
        };
        emptying.wait -= 1;
        let Emptying {
            hand,
            item_id,
            wait,
        } = *emptying;
        let held = self.item_in(hand);
        let other = held != item_id && held != EMPTY_HAND;
        if self.vitals.dead || self.is_spectator() || other {
            return self.stop_emptying(out);
        }
        if let Some(emptying) = &mut self.emptying {
            // An empty hand stays in use, and whatever comes into it next ends that.
            emptying.item_id = held;
            if wait == 0 {
                emptying.wait = WAIT;
            }
        }
        if wait > 0 || held == EMPTY_HAND {
            return Ok(());
        }
        self.throw_from_bundle(self.hand_menu_slot(hand), out)
    }

    /// Throws the stack that was put in last.
    fn throw_from_bundle(&mut self, menu: usize, out: &mut Output) -> Result<(), SessionError> {
        let Some(stack) = bundle::take_first(&mut self.inventory.player_slots[menu]) else {
            return Ok(());
        };
        let eye_height = if self.sneaking {
            SNEAKING_EYE_HEIGHT
        } else {
            EYE_HEIGHT
        };
        self.throw_from(eye_height, stack, out);
        let middle = self.position.map(|at| at.floor() + 0.5);
        let pitch = 0.8 + 0.4 * self.rng.unit() as f32;
        out.broadcast.extend(sound_payload(
            DROP_CONTENTS,
            SOUND_CATEGORY_PLAYERS,
            middle,
            DROP_VOLUME,
            pitch,
            self.rng.seed(),
        ));
        self.send_slot_updates(&[menu], out)
    }

    /// What the wheel chose in the open window. A number that is not in the bundle chooses nothing.
    pub(super) fn select_in_bundle(&mut self, select: &SelectBundleItem) {
        let (Ok(menu), Ok(slot)) = (
            usize::try_from(select.slot_id),
            i16::try_from(select.slot_id),
        ) else {
            return;
        };
        let held = match self.chest {
            Some(_) => self.inventory.menu_slot(menu).cloned(),
            None => (menu < PLAYER_MENU_SLOTS).then(|| self.crafting.slot(&self.inventory, menu)),
        };
        let items = &self.config.items;
        let Some(held) = held.filter(|held| bundle::is_bundle(items, held)) else {
            return;
        };
        match usize::try_from(select.selected_item_index) {
            Ok(index) if index < bundle::contents(&held).len() => {
                self.inventory.bundle_selected = Some((slot, index));
            }
            Err(_) if select.selected_item_index == NOTHING => {
                self.inventory.bundle_selected = None;
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use mako_protocol::packet::Packet;
    use mako_protocol::v774::entities::serverbound::CloseContainer;
    use mako_protocol::v774::metadata::EntityDataValue;
    use mako_protocol::v774::metadata::clientbound::SetEntityData;
    use mako_protocol::v774::slot::{DataComponent, Slot};
    use mako_world_v774::ItemRegistry;

    use super::super::{HOTBAR_MENU_FIRST, ServerConfig};
    use super::*;

    const OFF_HAND: usize = 45;

    fn stack(item_id: i32) -> Slot {
        Slot {
            count: 1,
            item_id,
            ..Slot::empty()
        }
    }

    fn session(menu: usize, held: &[i32]) -> Session {
        let items = br#"{"minecraft:air": {}, "minecraft:bundle": {"components":
            {"minecraft:max_stack_size": 1}}, "minecraft:dirt": {}}"#;
        let items = ItemRegistry::from_items_report(items).unwrap();
        let bundle = i32::from(items.index("minecraft:bundle").unwrap());
        let mut session = Session::new(ServerConfig {
            items: Arc::new(items),
            ..Default::default()
        });
        session.inventory.player_slots[menu] = Slot {
            added: vec![DataComponent::BundleContents(
                held.iter().map(|&id| stack(id)).collect(),
            )],
            ..stack(bundle)
        };
        session
    }

    fn thrown_in(session: &mut Session, ticks: u32) -> Vec<u32> {
        let mut at = Vec::new();
        for tick in 1..=ticks {
            let mut out = Output::default();
            session.tick_emptying(&mut out).unwrap();
            at.extend(out.drops.iter().map(|_| tick));
        }
        at
    }

    #[test]
    fn a_held_key_throws_in_the_recorded_beat_also_after_a_refill() {
        let mut session = session(HOTBAR_MENU_FIRST, &[2, 2, 2]);
        let mut out = Output::default();
        assert!(session.use_bundle(MAIN_HAND, &mut out).unwrap());
        assert_eq!(out.drops.len(), 1);
        // A second packet while the key is held changes nothing.
        assert!(session.use_bundle(MAIN_HAND, &mut out).unwrap());
        assert_eq!(out.drops.len(), 1);
        assert_eq!(thrown_in(&mut session, 17), [12, 14]);
        let held = &mut session.inventory.player_slots[HOTBAR_MENU_FIRST];
        held.added = vec![DataComponent::BundleContents(vec![stack(2)])];
        assert_eq!(thrown_in(&mut session, 5), [1]);
    }

    fn flags(out: &Output) -> Vec<i8> {
        let told = out.broadcast.iter().filter_map(|p| {
            let data = SetEntityData::decode(p).ok()?;
            match data.entries.first()?.value {
                EntityDataValue::Byte(flags) => Some(flags),
                _ => None,
            }
        });
        told.collect()
    }

    #[test]
    fn others_see_which_hand_is_in_use() {
        for (menu, hand, told) in [
            (HOTBAR_MENU_FIRST, MAIN_HAND, [1, 0]),
            (OFF_HAND, 1, [3, 2]),
        ] {
            let mut session = session(menu, &[]);
            let mut out = Output::default();
            session.use_bundle(hand, &mut out).unwrap();
            session.stop_emptying(&mut out).unwrap();
            session.stop_emptying(&mut out).unwrap();
            assert_eq!(flags(&out), told);
            assert!(out.drops.is_empty() && out.own.is_empty());
        }
    }

    /// Between `bundle_taken` and `bundle_colour` the hand is empty for more than 30 ticks. The flags
    /// come one tick after another item.
    #[test]
    fn a_bundle_that_is_taken_away_stays_in_use_until_another_item_comes() {
        let mut session = session(HOTBAR_MENU_FIRST, &[2, 2, 2]);
        session
            .use_bundle(MAIN_HAND, &mut Output::default())
            .unwrap();
        let bundle = std::mem::replace(
            &mut session.inventory.player_slots[HOTBAR_MENU_FIRST],
            Slot::empty(),
        );
        let mut out = Output::default();
        for _ in 0..30 {
            session.tick_emptying(&mut out).unwrap();
        }
        assert!(flags(&out).is_empty() && out.drops.is_empty());
        session.inventory.player_slots[HOTBAR_MENU_FIRST] = stack(2);
        for _ in 0..30 {
            session.tick_emptying(&mut out).unwrap();
        }
        assert_eq!(flags(&out), [0]);
        session.inventory.player_slots[HOTBAR_MENU_FIRST] = bundle;
        session.use_bundle(MAIN_HAND, &mut out).unwrap();
        assert_eq!((flags(&out), out.drops.len()), (vec![0, 1], 1));
    }

    #[test]
    fn only_what_is_in_the_bundle_can_be_chosen() {
        let mut session = session(9, &[2, 2]);
        session.inventory.player_slots[10] = stack(2);
        let select = |session: &mut Session, slot_id, selected_item_index| {
            session.select_in_bundle(&SelectBundleItem {
                slot_id,
                selected_item_index,
            });
            session.inventory.bundle_selected
        };
        for (slot, index) in [
            (-1, 0),
            (i32::MIN, 0),
            (10, 0),
            (46, 0),
            (65_545, 0),
            (i32::MAX, 0),
            (9, 2),
            (9, i32::MAX),
            (9, -2),
        ] {
            assert_eq!(select(&mut session, slot, index), None, "{slot} {index}");
        }
        assert_eq!(select(&mut session, 9, 1), Some((9, 1)));
        assert_eq!(select(&mut session, 9, 7), Some((9, 1)));
        assert_eq!(select(&mut session, 9, NOTHING), None);
        select(&mut session, 9, 1);
        let close = CloseContainer { container_id: 0 };
        session
            .close_container(&close, &mut Output::default())
            .unwrap();
        assert_eq!(session.inventory.bundle_selected, None);
    }

    fn bundle_of(held: Vec<Slot>) -> Slot {
        Slot {
            added: vec![DataComponent::BundleContents(held)],
            ..stack(1)
        }
    }

    #[test]
    fn measure_emptying() {
        use mako_protocol::v774::nbt::Nbt;
        use std::time::Instant;
        let with = |bytes: usize| Slot {
            added: vec![DataComponent::CustomData(Nbt::ByteArray(vec![0; bytes]))],
            ..stack(2)
        };
        let small: Vec<Slot> = vec![stack(2); 64];
        for (name, held) in [
            ("1 plain", vec![stack(2)]),
            ("64 plain", small),
            ("64 of 8 kB", vec![with(8_000); 64]),
            ("2 of 250 kB", vec![with(250_000); 2]),
        ] {
            let mut session = session(HOTBAR_MENU_FIRST, &[]);
            session.inventory.player_slots[HOTBAR_MENU_FIRST] = bundle_of(held.clone());
            session.emptying = Some(Emptying {
                hand: MAIN_HAND,
                item_id: 1,
                wait: u32::MAX,
            });
            let mut out = Output::default();
            let began = Instant::now();
            for _ in 0..1_000_000 {
                std::hint::black_box(&mut session)
                    .tick_emptying(&mut out)
                    .unwrap();
            }
            let waiting = began.elapsed().as_nanos() as f64 / 1e6;
            let (mut throwing, mut taking) = (0.0, 0.0);
            for _ in 0..200 {
                let full = bundle_of(held.clone());
                let mut copy = full.clone();
                session.inventory.player_slots[HOTBAR_MENU_FIRST] = full;
                let mut out = Output::default();
                let began = Instant::now();
                session
                    .throw_from_bundle(HOTBAR_MENU_FIRST, &mut out)
                    .unwrap();
                throwing += began.elapsed().as_nanos() as f64 / 200.0;
                let began = Instant::now();
                std::hint::black_box(mako_world_v774::bundle::take_first(&mut copy));
                taking += began.elapsed().as_nanos() as f64 / 200.0;
            }
            let began = Instant::now();
            for _ in 0..200 {
                std::hint::black_box(session.may_make(&bundle_of(held.clone())));
            }
            let checking = began.elapsed().as_nanos() as f64 / 200.0;
            println!(
                "MEASURE {name}: waiting {waiting:.1} ns, throw {throwing:.0} ns, of it take {taking:.0} ns, check+clone {checking:.0} ns"
            );
        }
        panic!("end of the measurement");
    }
}
