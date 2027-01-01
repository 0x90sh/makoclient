//! Saved items keep what makes them more than their kind: enchantments, wear, names, the design of
//! a banner, the profile of a head, the pages of a book.
//!
//! The data is kept as the bytes of protocol 774, in which every item and component of 1.21.11 has a
//! fixed number.
//! An older Mako reads the item without it and loses it when it saves.

use base64::Engine;
use base64::engine::general_purpose::STANDARD_NO_PAD;
use mako_protocol::v774::slot::Slot;
use mako_world_v774::ItemRegistry;

use super::save::{ItemPatch, SavedItemV774};

/// How much data the items of one file may still take. A file that grows over the limit of its
/// reader would not open any more, also not in an older Mako.
pub struct Budget {
    left: usize,
    /// What the block may still take whose items come now; no limit for other items.
    block: usize,
    lost: usize,
}

/// Room for 27 books with 100 pages of 1024 characters, each up to three bytes and a third more as
/// text. A single chest must not take the room of all others.
const MAX_BLOCK_DATA: usize = 12 * 1024 * 1024;

impl Budget {
    /// For the inventory of a player; the file may have 1 MiB.
    pub fn player() -> Self {
        Self::of(768 * 1024)
    }

    /// For the items on the ground or on the mobs of a world; each file may have 8 MiB.
    pub fn world() -> Self {
        Self::of(5 * 1024 * 1024)
    }

    /// For the ender chest of a player; the file may have 8 MiB.
    pub fn ender_chest() -> Self {
        Self::of(5 * 1024 * 1024)
    }

    /// For the containers of a world; the file may have 128 MiB.
    pub fn containers() -> Self {
        Self::of(48 * 1024 * 1024)
    }

    fn of(left: usize) -> Self {
        Self {
            left,
            block: usize::MAX,
            lost: 0,
        }
    }

    /// The items of the next chest follow.
    pub fn next_block(&mut self) {
        self.block = MAX_BLOCK_DATA;
    }

    fn take(&mut self, data: String) -> Option<String> {
        let left = self.left.checked_sub(data.len());
        let block = self.block.checked_sub(data.len());
        let (Some(left), Some(block)) = (left, block) else {
            self.lost += 1;
            return None;
        };
        (self.left, self.block) = (left, block);
        Some(data)
    }
}

impl Drop for Budget {
    fn drop(&mut self) {
        if self.lost > 0 {
            log::warn!(
                "{} items are saved without their data: there is too much of it",
                self.lost
            );
        }
    }
}

fn data_of(slot: &Slot) -> Option<String> {
    if slot.added.is_empty() && slot.removed.is_empty() {
        return None;
    }
    let one = Slot {
        count: 1,
        ..slot.clone()
    };
    let mut bytes = Vec::new();
    match one.write(&mut bytes) {
        Ok(()) => Some(STANDARD_NO_PAD.encode(bytes)),
        Err(error) => {
            log::warn!("an item is saved without its data: {error}");
            None
        }
    }
}

/// `None` for an empty slot and an item the game does not know.
pub fn to_saved(slot: &Slot, items: &ItemRegistry, budget: &mut Budget) -> Option<SavedItemV774> {
    if slot.is_empty() {
        return None;
    }
    let name = items.name(u16::try_from(slot.item_id).ok()?)?;
    Some(SavedItemV774 {
        item: name.to_string(),
        count: i64::from(slot.count),
        patch: patch_of(slot, budget),
    })
}

/// What the item has beside its kind and count.
pub fn patch_of(slot: &Slot, budget: &mut Budget) -> ItemPatch {
    ItemPatch {
        data: data_of(slot).and_then(|data| budget.take(data)),
        ..ItemPatch::default()
    }
}

/// One of the items the data was written for.
pub fn from_patch(patch: &ItemPatch) -> Option<Slot> {
    let bytes = STANDARD_NO_PAD.decode(patch.data.as_ref()?).ok()?;
    let mut rest = bytes.as_slice();
    let slot = Slot::read(&mut rest).ok()?;
    rest.is_empty().then_some(slot)
}

/// The stack a saved item was; without its data when that cannot be read.
pub fn from_saved(saved: &SavedItemV774, items: &ItemRegistry) -> Option<Slot> {
    let item_id = i32::from(items.index(&saved.item)?);
    let count = i32::try_from(saved.count).ok()?;
    let data = from_patch(&saved.patch);
    if data.is_none() && saved.patch.data.is_some() {
        log::warn!("the data of a saved {} cannot be read", saved.item);
    }
    Some(Slot {
        count,
        item_id,
        ..data.unwrap_or_else(Slot::empty)
    })
}

#[cfg(test)]
mod tests {
    use mako_protocol::v774::nbt::Nbt;
    use mako_protocol::v774::slot::DataComponent;

    use super::*;
    use crate::v774::save::{SavedSlotV774, read_ender_chest, write_ender_chest};

    fn items() -> ItemRegistry {
        let report = br#"{"minecraft:air": {}, "minecraft:stone": {}, "minecraft:bow": {}}"#;
        ItemRegistry::from_items_report(report).unwrap()
    }

    fn bow(name: &str) -> Slot {
        Slot {
            count: 1,
            item_id: i32::from(items().index("minecraft:bow").unwrap()),
            added: vec![
                DataComponent::Damage(12),
                DataComponent::CustomName(Nbt::String(name.into())),
            ],
            removed: vec![5],
        }
    }

    #[test]
    fn an_item_comes_back_with_everything() {
        let items = items();
        let mut budget = Budget::world();
        let saved = to_saved(&bow("Mine"), &items, &mut budget).unwrap();
        let text = serde_json::to_string(&saved).unwrap();
        let read: SavedItemV774 = serde_json::from_str(&text).unwrap();
        assert_eq!(from_saved(&read, &items), Some(bow("Mine")));

        let plain = Slot {
            count: 64,
            item_id: i32::from(items.index("minecraft:stone").unwrap()),
            ..Slot::empty()
        };
        let saved = to_saved(&plain, &items, &mut budget).unwrap();
        let text = serde_json::to_string(&saved).unwrap();
        assert!(!text.contains("data"), "as before: {text}");
        assert_eq!(from_saved(&saved, &items), Some(plain));
        assert!(to_saved(&Slot::empty(), &items, &mut budget).is_none());
    }

    #[test]
    fn data_that_cannot_be_read_costs_only_the_data() {
        let items = items();
        let mut saved = to_saved(&bow("x"), &items, &mut Budget::world()).unwrap();
        let whole = saved.patch.data.clone().unwrap();
        for data in ["", "***", &whole[..whole.len() - 3], &whole.repeat(2)] {
            saved.patch.data = Some(data.into());
            let slot = from_saved(&saved, &items).unwrap();
            assert_eq!((slot.count, slot.added.len()), (1, 0), "{data}");
        }
        // Worlds from before have no such entry.
        let old = r#"{"item": "minecraft:bow", "count": 1, "patch": {"version": 1}}"#;
        let old: SavedItemV774 = serde_json::from_str(old).unwrap();
        assert!(from_saved(&old, &items).unwrap().added.is_empty());
    }

    #[test]
    fn too_much_data_is_left_out() {
        let items = items();
        let mut budget = Budget::of(500);
        let long = "n".repeat(200);
        let kept: Vec<bool> = (0..3)
            .map(|_| to_saved(&bow(&long), &items, &mut budget).unwrap())
            .map(|saved| saved.patch.data.is_some())
            .collect();
        assert_eq!(kept, [true, false, false]);
        assert_eq!(budget.lost, 2);

        // Each chest has a share of its own.
        let mut budget = Budget::containers();
        let huge = bow(&"n".repeat(60_000));
        let mut fitted = || {
            budget.next_block();
            (0..200)
                .map(|_| to_saved(&huge, &items, &mut budget).unwrap())
                .filter(|saved| saved.patch.data.is_some())
                .count()
        };
        assert_eq!([fitted(), fitted()], [157, 157]);
    }

    /// Otherwise the file could not be written any more, and neither could the player's. The data is
    /// text of 64 plain characters, whatever is in the items.
    #[test]
    fn what_an_ender_chest_may_hold_fits_into_its_file() {
        let name = format!("minecraft:{}", "n".repeat(246));
        let report = format!(r#"{{"minecraft:air": {{}}, "{name}": {{}}}}"#);
        let items = ItemRegistry::from_items_report(report.as_bytes()).unwrap();
        let share = MAX_BLOCK_DATA / 27;
        let full = Slot {
            count: 99,
            item_id: i32::from(items.index(&name).unwrap()),
            added: vec![DataComponent::CustomData(Nbt::ByteArray(vec![
                0xff;
                share / 4 * 3
                    - 30
            ]))],
            removed: Vec::new(),
        };
        let mut budget = Budget::ender_chest();
        let slots: Vec<SavedSlotV774> = (0..27)
            .map(|slot| SavedSlotV774 {
                slot,
                stack: to_saved(&full, &items, &mut budget).unwrap(),
            })
            .collect();
        let data = slots.iter().map(|slot| slot.stack.patch.data.as_ref());
        let data: usize = data.map(|data| data.unwrap().len()).sum();
        assert!(data > MAX_BLOCK_DATA - 27 * 64, "{data}");
        let world = tempfile::tempdir().unwrap();
        write_ender_chest(world.path(), 1, &slots).unwrap();
        assert!(read_ender_chest(world.path(), 1).unwrap() == slots);
    }

    #[test]
    fn a_player_and_the_ground_have_more_than_one_chest() {
        let items = items();
        let huge = "n".repeat(60_000);
        let fitted = |mut budget: Budget| {
            (0..100)
                .map(|_| to_saved(&bow(&huge), &items, &mut budget).unwrap())
                .filter(|saved| saved.patch.data.is_some())
                .count()
        };
        assert_eq!([fitted(Budget::player()), fitted(Budget::world())], [9, 65]);
    }
}
