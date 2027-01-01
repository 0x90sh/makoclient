//! Container storage of the integrated server: up to 27 slots per block, shared by every player
//! through the server config, saved with the world. Clicks in the open window are played out by
//! the same `MenuCopy` the client predicts them with.

use std::collections::{BTreeSet, HashMap};

use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::slot::{DataComponent, Slot};
use mako_world_v774::{ItemRegistry, MenuKind};

use super::boxes::{self, is_box};
use super::doubled::is_chest;
use super::furnace::{Cooker, STOVE_SLOTS, Stove};
use super::item_data::{Budget, from_patch, from_saved, patch_of, to_saved};
use super::recipes::RecipeBook;
use super::save::{SavedContainerV774, SavedSlotV774, SavedStoveV774};

pub const CHEST_SLOTS: usize = 27;
pub const MAX_CONTAINERS: usize = 65_536;
pub const ENDER_CHEST: &str = "ender_chest";

pub type BlockKey = (i32, i32, i32);

const MAX_STOVE_VALUE: i32 = i16::MAX as i32;
const MAX_STOVE_EXPERIENCE: i64 = 100_000_000;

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
            ENDER_CHEST => "container.enderchest",
            "hopper" => "container.hopper",
            "furnace" => "container.furnace",
            "blast_furnace" => "container.blast_furnace",
            "smoker" => "container.smoker",
            _ if is_box(block) => "container.shulkerBox",
            _ if self.second.is_some() => "container.chestDouble",
            _ => "container.chest",
        }
    }
}

/// Whether a click on the block opens its window.
pub fn stores_items(block: &str) -> bool {
    has_lid(block) || block == "hopper" || Cooker::of(block).is_some()
}

/// Whether the block sounds and moves when it is looked into.
pub fn has_lid(block: &str) -> bool {
    matches!(block, "barrel" | ENDER_CHEST) || is_box(block) || is_chest(block)
}

/// The `minecraft:menu` number of the window of a block.
pub fn menu_of(block: &str, double: bool) -> i32 {
    let kind = match Cooker::of(block) {
        Some(Cooker::Furnace) => MenuKind::Furnace,
        Some(Cooker::BlastFurnace) => MenuKind::BlastFurnace,
        Some(Cooker::Smoker) => MenuKind::Smoker,
        None if block == "hopper" => MenuKind::Hopper,
        None if is_box(block) => MenuKind::ShulkerBox,
        None => MenuKind::Generic {
            rows: if double { 6 } else { 3 },
        },
    };
    kind.id()
}

/// What is left of a block that is gone.
#[derive(Debug, Default, PartialEq)]
pub struct Taken {
    /// The stacks that fall out. A shulker box is one of them itself.
    pub held: Vec<Slot>,
    /// The item it was placed from, unless it is in `held`.
    pub placed: Option<Slot>,
}

#[derive(Debug, Default)]
pub struct ChestStore {
    /// No slots at all stand for empty ones.
    chests: HashMap<BlockKey, Vec<Slot>>,
    /// The item a block was placed from, if it was more than its kind, without what lay in it. Each
    /// of these blocks is in `chests` too.
    placed: HashMap<BlockKey, Slot>,
    stoves: HashMap<BlockKey, Stove>,
}

impl ChestStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// The 27 slots of the block at `key`, empty for a new chest.
    pub fn slots(&self, key: BlockKey) -> Vec<Slot> {
        let mut slots = self.chests.get(&key).cloned().unwrap_or_default();
        slots.resize(CHEST_SLOTS, Slot::empty());
        slots
    }

    pub fn set(&mut self, key: BlockKey, slots: &[Slot]) {
        if slots.iter().all(Slot::is_empty) {
            if let Some(stored) = self.chests.get_mut(&key)
                && self.placed.contains_key(&key)
            {
                stored.clear();
            } else {
                self.chests.remove(&key);
            }
            return;
        }
        if !self.chests.contains_key(&key) && self.chests.len() >= MAX_CONTAINERS {
            return;
        }
        let mut stored = slots.to_vec();
        stored.resize(CHEST_SLOTS, Slot::empty());
        self.chests.insert(key, stored);
    }

    /// Whether the store can take what one more block was placed with.
    pub fn has_room(&self, key: BlockKey) -> bool {
        self.chests.contains_key(&key) || self.chests.len() < MAX_CONTAINERS
    }

    /// The block at `key` was placed from `item` and has what lay in it.
    pub fn place(&mut self, key: BlockKey, item: &Slot) {
        let mut held = Vec::new();
        for component in &item.added {
            if let DataComponent::Container(slots) = component {
                held.clone_from(slots);
            }
        }
        self.placed.remove(&key);
        self.set(key, &held);
        self.keep(key, item);
    }

    fn keep(&mut self, key: BlockKey, item: &Slot) {
        let mut item = Slot {
            count: 1,
            ..item.clone()
        };
        item.added
            .retain(|component| !matches!(component, DataComponent::Container(_)));
        let container = DataComponent::Container(Vec::new()).id();
        item.removed.retain(|&id| id != container);
        if (item.added.is_empty() && item.removed.is_empty()) || !self.has_room(key) {
            return;
        }
        self.chests.entry(key).or_default();
        self.placed.insert(key, item);
    }

    /// The item the block at `key` was placed from, if it was more than its kind.
    pub fn placed(&self, key: BlockKey) -> Option<&Slot> {
        self.placed.get(&key)
    }

    /// The name the block at `key` was given on an anvil.
    pub fn name(&self, key: BlockKey) -> Option<&Nbt> {
        let mut added = self.placed.get(&key)?.added.iter();
        added.find_map(|component| match component {
            DataComponent::CustomName(name) => Some(name),
            _ => None,
        })
    }

    /// What somebody has to hold to open the block at `key`.
    pub fn lock(&self, key: BlockKey) -> Option<&Nbt> {
        let mut added = self.placed.get(&key)?.added.iter();
        added.find_map(|component| match component {
            DataComponent::Lock(lock) => Some(lock),
            _ => None,
        })
    }

    /// `block` at `key` is gone. `creative`: a player in Creative broke it.
    pub fn take(
        &mut self,
        key: BlockKey,
        block: &str,
        creative: bool,
        items: &ItemRegistry,
    ) -> Taken {
        self.stoves.remove(&key);
        let placed = self.placed.remove(&key);
        let mut held = self.chests.remove(&key).unwrap_or_default();
        if is_box(block) {
            return Taken {
                held: boxes::broken(block, held, placed, creative, items),
                placed: None,
            };
        }
        held.retain(|slot| !slot.is_empty());
        if block.ends_with("campfire") {
            // What lay on it is gone (`51_campfire`, `52_campfire_silk`, `53_campfire_creative`).
            held.clear();
        }
        Taken { held, placed }
    }

    pub(super) fn stove(&self, key: BlockKey) -> Stove {
        self.stoves.get(&key).copied().unwrap_or_default()
    }

    pub(super) fn wake_stove(&mut self, key: BlockKey) {
        if self.stoves.contains_key(&key) || self.stoves.len() < MAX_CONTAINERS {
            self.stoves.entry(key).or_default();
        }
    }

    pub(super) fn take_experience(&mut self, key: BlockKey) -> f32 {
        self.stoves
            .get_mut(&key)
            .map_or(0.0, |stove| std::mem::take(&mut stove.experience))
    }

    pub(super) fn stove_keys(&self) -> Vec<BlockKey> {
        let mut keys: Vec<BlockKey> = self.stoves.keys().copied().collect();
        keys.sort_unstable();
        keys
    }

    pub(super) fn tick_stove(
        &mut self,
        key: BlockKey,
        cooker: Cooker,
        recipes: &RecipeBook,
        items: &ItemRegistry,
    ) -> bool {
        let mut stove = self.stove(key);
        let mut rows = self.slots(key);
        let mut slots: [Slot; STOVE_SLOTS] = std::array::from_fn(|slot| rows[slot].clone());
        stove.tick(cooker, &mut slots, recipes, items);
        if rows[..STOVE_SLOTS] != slots {
            rows[..STOVE_SLOTS].clone_from_slice(&slots);
            self.set(key, &rows);
        }
        if stove.is_idle() {
            self.stoves.remove(&key);
        } else {
            self.stoves.insert(key, stove);
        }
        stove.lit()
    }

    pub fn len(&self) -> usize {
        self.chests.len()
    }

    pub fn is_empty(&self) -> bool {
        self.chests.is_empty()
    }

    pub fn to_saved(&self, items: &ItemRegistry) -> Vec<SavedContainerV774> {
        let mut budget = Budget::containers();
        let keys: BTreeSet<BlockKey> = self
            .chests
            .keys()
            .chain(self.stoves.keys())
            .copied()
            .collect();
        keys.into_iter()
            .map(|key| {
                budget.next_block();
                let (x, y, z) = key;
                let item = self.placed.get(&key);
                let item = item.map(|item| patch_of(item, &mut budget));
                SavedContainerV774 {
                    position: [x, y, z],
                    items: self
                        .chests
                        .get(&key)
                        .into_iter()
                        .flatten()
                        .enumerate()
                        .filter_map(|(index, slot)| {
                            Some(SavedSlotV774 {
                                slot: index as i64,
                                stack: to_saved(slot, items, &mut budget)?,
                            })
                        })
                        .collect(),
                    furnace: self
                        .stoves
                        .get(&key)
                        .filter(|stove| !stove.is_idle())
                        .map(|stove| SavedStoveV774 {
                            lit_left: stove.lit_left,
                            lit_total: stove.lit_total,
                            cook: stove.cook,
                            cook_total: stove.cook_total,
                            experience_hundredths: (f64::from(stove.experience) * 100.0).round()
                                as i64,
                        }),
                    item: item.filter(|patch| patch.data.is_some()),
                }
            })
            .filter(|container| {
                !container.items.is_empty()
                    || container.furnace.is_some()
                    || container.item.is_some()
            })
            .collect()
    }

    pub fn restore(saved: &[SavedContainerV774], items: &ItemRegistry) -> Self {
        let mut store = Self::new();
        for container in saved.iter().take(MAX_CONTAINERS) {
            let mut slots = vec![Slot::empty(); CHEST_SLOTS];
            for saved_slot in &container.items {
                let slot = usize::try_from(saved_slot.slot);
                if let Some(slot) = slot.ok().and_then(|index| slots.get_mut(index))
                    && let Some(stack) = from_saved(&saved_slot.stack, items)
                {
                    *slot = stack;
                }
            }
            let [x, y, z] = container.position;
            store.set((x, y, z), &slots);
            if let Some(patch) = &container.item {
                match from_patch(patch) {
                    Some(item) => store.keep((x, y, z), &item),
                    None => log::warn!("what the block at {x} {y} {z} was placed from is lost"),
                }
            }
            if let Some(furnace) = &container.furnace {
                let value = |value: i32| value.clamp(0, MAX_STOVE_VALUE);
                let experience = furnace.experience_hundredths.clamp(0, MAX_STOVE_EXPERIENCE);
                let input = &slots[0];
                store.stoves.insert(
                    (x, y, z),
                    Stove {
                        lit_left: value(furnace.lit_left),
                        lit_total: value(furnace.lit_total),
                        cook: value(furnace.cook),
                        cook_total: value(furnace.cook_total),
                        experience: (experience as f64 / 100.0) as f32,
                        input: if input.is_empty() { 0 } else { input.item_id },
                    },
                );
            }
        }
        store
    }
}

#[cfg(test)]
mod tests {
    use mako_protocol::v774::nbt::Nbt;
    use mako_protocol::v774::slot::{
        DataComponent, FilterableNbt, FilterableString, WrittenBookContent,
    };

    use super::*;
    use crate::v774::save::{read_containers, write_containers};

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
            added: vec![DataComponent::Damage(3)],
            removed: Vec::new(),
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

        let mut take = || store.take((1, 2, 3), "chest", false, &items);
        assert_eq!(take().held.len(), 1);
        assert_eq!(take(), Taken::default());
        assert!(store.is_empty());
    }

    #[test]
    fn a_block_keeps_its_item_until_it_is_taken() {
        let items = ItemRegistry::from_items_report(
            br#"{"minecraft:air": {}, "minecraft:dirt": {}, "minecraft:shulker_box": {}}"#,
        )
        .unwrap();
        let stack = |name: &str, count: i32| Slot {
            count,
            item_id: i32::from(items.index(name).unwrap()),
            ..Slot::empty()
        };
        let (at, mut store) = ((1, 2, 3), ChestStore::new());
        store.place(at, &stack("minecraft:shulker_box", 1));
        assert!(store.is_empty(), "a plain one has nothing to keep");

        let full = Slot {
            added: vec![
                DataComponent::CustomName(Nbt::String("Mine".into())),
                DataComponent::Container(vec![Slot::empty(), stack("minecraft:dirt", 9)]),
            ],
            ..stack("minecraft:shulker_box", 1)
        };
        store.place(at, &full);
        assert_eq!(store.slots(at)[1], stack("minecraft:dirt", 9));
        // Emptied and filled again, and through the save each time.
        let rows = store.slots(at);
        for rows in [vec![Slot::empty(); CHEST_SLOTS], rows] {
            store.set(at, &rows);
            let text = serde_json::to_string(&store.to_saved(&items)).unwrap();
            let saved: Vec<SavedContainerV774> = serde_json::from_str(&text).unwrap();
            store = ChestStore::restore(&saved, &items);
            assert_eq!(store.slots(at), rows);
            assert_eq!(store.name(at), Some(&Nbt::String("Mine".into())));
            assert_eq!(store.len(), 1);
        }
        assert_eq!(store.take(at, "shulker_box", false, &items).held, [full]);
        assert!(store.is_empty() && store.name(at).is_none());
        // The next box at this place has nothing of it.
        let plain = store.take(at, "shulker_box", false, &items);
        assert_eq!(plain.held, [stack("minecraft:shulker_box", 1)]);
    }

    #[test]
    fn a_full_store_says_so() {
        let mut store = ChestStore::new();
        let dirt = Slot {
            count: 1,
            item_id: 1,
            ..Slot::empty()
        };
        for x in 0..MAX_CONTAINERS as i32 {
            assert!(store.has_room((x, 0, 0)));
            store.set((x, 0, 0), std::slice::from_ref(&dirt));
        }
        assert!(store.has_room((5, 0, 0)));
        assert!(!store.has_room((5, 1, 0)));
    }

    #[test]
    fn a_chest_of_the_longest_books_keeps_every_page() {
        let items = items();
        let page = FilterableNbt {
            raw: Nbt::String("\u{66f8}".repeat(1024)),
            filtered: None,
        };
        let content = WrittenBookContent {
            title: FilterableString {
                raw: "Long".into(),
                filtered: None,
            },
            author: "Writer".into(),
            generation: 0,
            pages: vec![page; 100],
            resolved: true,
        };
        let book = Slot {
            count: 1,
            item_id: i32::from(items.index("minecraft:stone").unwrap()),
            added: vec![DataComponent::WrittenBookContent(Box::new(content))],
            removed: Vec::new(),
        };
        let mut store = ChestStore::new();
        store.set((1, 2, 3), &vec![book; CHEST_SLOTS]);
        let dir = tempfile::tempdir().unwrap();
        write_containers(dir.path(), &store.to_saved(&items)).unwrap();
        let restored = ChestStore::restore(&read_containers(dir.path()).unwrap(), &items);
        assert!(restored.slots((1, 2, 3)) == store.slots((1, 2, 3)));
    }

    #[test]
    fn a_stored_furnace_lights_smelts_and_goes_out() {
        let items = ItemRegistry::from_items_report(
            br#"{"minecraft:air": {}, "minecraft:charcoal": {}, "minecraft:oak_log": {},
                "minecraft:stick": {}}"#,
        )
        .unwrap();
        let recipe = r#"{"type":"minecraft:smelting","ingredient":"minecraft:oak_log","cookingtime":100,"result":{"id":"minecraft:charcoal"}}"#;
        let recipes = RecipeBook::load(&items, &[recipe.as_bytes().to_vec()], &mut |_| None);
        let stack = |name: &str| Slot {
            count: 1,
            item_id: i32::from(items.index(name).unwrap()),
            added: Vec::new(),
            removed: Vec::new(),
        };
        let mut rows = vec![Slot::empty(); CHEST_SLOTS];
        rows[0] = stack("minecraft:oak_log");
        rows[1] = stack("minecraft:stick");
        let mut store = ChestStore::new();
        store.set((0, 0, 0), &rows);
        store.wake_stove((0, 0, 0));
        let lit: Vec<bool> = (0..101)
            .map(|_| store.tick_stove((0, 0, 0), Cooker::Furnace, &recipes, &items))
            .collect();
        assert!(lit[0] && lit[99] && !lit[100]);
        let rows = store.slots((0, 0, 0));
        assert_eq!(rows[2], stack("minecraft:charcoal"));
        assert!(rows[0].is_empty() && rows[1].is_empty());
        assert!(store.stove_keys().is_empty());
    }

    #[test]
    fn a_furnace_keeps_its_fire_through_the_save() {
        let items = items();
        let mut store = ChestStore::new();
        store.wake_stove((4, 5, 6));
        let stove = Stove {
            lit_left: 30,
            lit_total: 1600,
            cook: 7,
            cook_total: 200,
            experience: 0.7,
            input: 0,
        };
        store.stoves.insert((4, 5, 6), stove);
        let restored = ChestStore::restore(&store.to_saved(&items), &items);
        assert_eq!(restored.stove((4, 5, 6)), stove);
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
        assert!(stores_items("furnace") && !has_lid("furnace"));
        assert!(stores_items("hopper") && !has_lid("hopper"));
        assert_eq!(menu_of("hopper", false), MenuKind::Hopper.id());
        assert_eq!(MenuKind::Hopper.container_slots(), 5);
        assert!(!stores_items("crafting_table"));
    }
}
