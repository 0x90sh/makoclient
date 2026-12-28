//! Chest and barrel storage of the integrated server: 27 slots per block,
//! shared by every player through the server config, saved with the world.
//! The open menu is a `generic_9x3` screen; its clicks reuse the vanilla
//! pickup and shift-click math of `InventoryState`.

use std::collections::HashMap;

use mako_protocol::v774::slot::Slot;
use mako_world_v774::ItemRegistry;

use super::doubled::is_chest;
use super::save::{ItemPatch, SavedContainerV774, SavedItemV774, SavedSlotV774};

pub const CHEST_SLOTS: usize = 27;
/// `generic_9x3` in the `minecraft:menu` registry.
pub const MENU_CHEST: i32 = 2;
/// `generic_9x6`, for two chests that are one.
pub const MENU_DOUBLE_CHEST: i32 = 5;
pub const MAX_CONTAINERS: usize = 65_536;

pub type BlockKey = (i32, i32, i32);

/// What one window shows: a chest, or the right and then the left half of a double one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Storage {
    pub first: BlockKey,
    pub second: Option<BlockKey>,
}

impl Storage {
    pub fn keys(self) -> impl Iterator<Item = BlockKey> {
        std::iter::once(self.first).chain(self.second)
    }

    /// The key of the window's title in the language files.
    pub fn title(self, block: &str) -> &'static str {
        match block {
            "barrel" => "container.barrel",
            _ if self.second.is_some() => "container.chestDouble",
            _ => "container.chest",
        }
    }
}

/// Whether a click on the block opens its 27 places.
pub fn stores_items(block: &str) -> bool {
    block == "barrel" || is_chest(block)
}

#[derive(Debug, Default)]
pub struct ChestStore {
    chests: HashMap<BlockKey, Vec<Slot>>,
}

impl ChestStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// The 27 slots of the block at `key`, empty for a new chest.
    pub fn slots(&self, key: BlockKey) -> Vec<Slot> {
        self.chests
            .get(&key)
            .cloned()
            .unwrap_or_else(|| vec![Slot::empty(); CHEST_SLOTS])
    }

    pub fn set(&mut self, key: BlockKey, slots: &[Slot]) {
        if slots.iter().all(Slot::is_empty) {
            self.chests.remove(&key);
            return;
        }
        if !self.chests.contains_key(&key) && self.chests.len() >= MAX_CONTAINERS {
            return;
        }
        let mut stored = slots.to_vec();
        stored.resize(CHEST_SLOTS, Slot::empty());
        self.chests.insert(key, stored);
    }

    /// Empties the block at `key` (broken): returns the stacks to drop.
    pub fn take(&mut self, key: BlockKey) -> Vec<Slot> {
        self.chests
            .remove(&key)
            .unwrap_or_default()
            .into_iter()
            .filter(|slot| !slot.is_empty())
            .collect()
    }

    pub fn len(&self) -> usize {
        self.chests.len()
    }

    pub fn is_empty(&self) -> bool {
        self.chests.is_empty()
    }

    pub fn to_saved(&self, items: &ItemRegistry) -> Vec<SavedContainerV774> {
        let mut saved: Vec<SavedContainerV774> = self
            .chests
            .iter()
            .map(|(&(x, y, z), slots)| SavedContainerV774 {
                position: [x, y, z],
                items: slots
                    .iter()
                    .enumerate()
                    .filter_map(|(index, slot)| {
                        let name = u16::try_from(slot.item_id)
                            .ok()
                            .and_then(|id| items.name(id))
                            .filter(|_| !slot.is_empty())?;
                        Some(SavedSlotV774 {
                            slot: index as i64,
                            stack: SavedItemV774 {
                                item: name.to_string(),
                                count: i64::from(slot.count),
                                patch: ItemPatch::default(),
                            },
                        })
                    })
                    .collect(),
            })
            .filter(|container| !container.items.is_empty())
            .collect();
        saved.sort_by_key(|container| container.position);
        saved
    }

    pub fn restore(saved: &[SavedContainerV774], items: &ItemRegistry) -> Self {
        let mut store = Self::new();
        for container in saved.iter().take(MAX_CONTAINERS) {
            let mut slots = vec![Slot::empty(); CHEST_SLOTS];
            for saved_slot in &container.items {
                let (Ok(index), Some(item), Ok(count)) = (
                    usize::try_from(saved_slot.slot),
                    items.index(&saved_slot.stack.item),
                    i32::try_from(saved_slot.stack.count),
                ) else {
                    continue;
                };
                if let Some(slot) = slots.get_mut(index) {
                    *slot = Slot {
                        count,
                        item_id: i32::from(item),
                        ..Slot::empty()
                    };
                }
            }
            let [x, y, z] = container.position;
            store.set((x, y, z), &slots);
        }
        store
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items() -> ItemRegistry {
        ItemRegistry::from_items_report(br#"{"minecraft:stone": {}, "minecraft:dirt": {}}"#)
            .unwrap()
    }

    #[test]
    fn chests_store_take_and_round_trip_through_the_save() {
        let items = items();
        let stone = i32::from(items.index("minecraft:stone").unwrap());
        let mut store = ChestStore::new();
        assert_eq!(store.slots((1, 2, 3)).len(), CHEST_SLOTS);
        let mut slots = vec![Slot::empty(); CHEST_SLOTS];
        slots[4] = Slot {
            count: 12,
            item_id: stone,
            ..Slot::empty()
        };
        store.set((1, 2, 3), &slots);
        store.set((9, 9, 9), &[Slot::empty(), Slot::empty()]);
        assert_eq!(store.len(), 1, "empty chests are not kept");

        let saved = store.to_saved(&items);
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].position, [1, 2, 3]);
        assert_eq!(saved[0].items[0].slot, 4);
        let restored = ChestStore::restore(&saved, &items);
        assert_eq!(restored.slots((1, 2, 3)), slots);

        assert_eq!(store.take((1, 2, 3)).len(), 1);
        assert!(store.is_empty());
        assert!(store.take((1, 2, 3)).is_empty());
    }

    #[test]
    fn storage_blocks_have_their_titles() {
        let first = (0, 0, 0);
        let one = Storage {
            first,
            second: None,
        };
        let two = Storage {
            second: Some((1, 0, 0)),
            ..one
        };
        assert_eq!(one.title("trapped_chest"), "container.chest");
        assert_eq!(two.title("copper_chest"), "container.chestDouble");
        assert_eq!(one.title("barrel"), "container.barrel");
        assert!(stores_items("waxed_exposed_copper_chest"));
        assert!(!stores_items("ender_chest") && !stores_items("furnace"));
    }
}
