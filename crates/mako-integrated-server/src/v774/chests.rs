//! Container storage of the integrated server: up to 27 slots per block, shared by every player
//! through the server config, saved with the world. Clicks in the open window are played out by
//! the same `MenuCopy` the client predicts them with.

use std::collections::{BTreeSet, HashMap};

use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::slot::{DataComponent, Slot};
use mako_world_v774::inventory::stack_limit;
use mako_world_v774::{ItemRegistry, MenuKind};

use super::boxes::{self, is_box};
use super::doubled::is_chest;
use super::furnace::{Cooker, STOVE_SLOTS, Stove};
use super::item_data::{Budget, from_patch, from_saved, patch_of, to_saved};
use super::recipes::RecipeBook;
use super::save::{SavedContainerV774, SavedSlotV774, SavedStoveV774};
use super::session::data_size;

pub const CHEST_SLOTS: usize = 27;
pub const MAX_CONTAINERS: usize = 65_536;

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
    block == "barrel" || is_box(block) || is_chest(block)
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

/// How large the blocks may get in the file of the world. It may have 128 MiB, or it would not open
/// any more. What is left is for furnaces, which go on without anybody who could be told.
const MAX_STORE_BYTES: usize = 108 * 1024 * 1024;
/// A block and a slot in that file without the data of items, rounded up.
const BLOCK_BYTES: usize = 128;
const SLOT_BYTES: usize = 128;

/// One slot or the item of a block, as `item_data.rs` writes it.
fn saved_bytes(slot: &Slot) -> usize {
    if slot.added.is_empty() && slot.removed.is_empty() {
        return SLOT_BYTES;
    }
    // Base64. What cannot be written is saved without its data.
    SLOT_BYTES + data_size(slot).map_or(0, |bytes| bytes.div_ceil(3) * 4)
}

#[derive(Debug)]
struct Stored {
    /// None at all stand for empty ones.
    slots: Vec<Slot>,
    /// The item the block was placed from, if it was more than its kind, without what lay in it.
    placed: Option<Slot>,
    /// In the file of the world.
    bytes: usize,
}

impl Stored {
    fn new(slots: &[Slot], placed: Option<Slot>) -> Self {
        let slots = if slots.iter().all(Slot::is_empty) {
            Vec::new()
        } else {
            let mut slots = slots.to_vec();
            slots.resize(CHEST_SLOTS, Slot::empty());
            slots
        };
        let filled = slots.iter().filter(|slot| !slot.is_empty());
        let bytes = BLOCK_BYTES + filled.chain(&placed).map(saved_bytes).sum::<usize>();
        Self {
            slots,
            placed,
            bytes,
        }
    }

    /// A block placed from `item`, with what lay in that. No stack is larger than it may be.
    fn of(item: &Slot, items: &ItemRegistry) -> Self {
        let mut held = Vec::new();
        let mut placed = Slot {
            count: 1,
            ..item.clone()
        };
        placed.added.retain_mut(|component| match component {
            DataComponent::Container(slots) => {
                held = std::mem::take(slots);
                false
            }
            _ => true,
        });
        let container = DataComponent::Container(Vec::new()).id();
        placed.removed.retain(|&id| id != container);
        for slot in &mut held {
            slot.count = slot.count.min(stack_limit(items, slot));
        }
        let plain = placed.added.is_empty() && placed.removed.is_empty();
        Self::new(&held, (!plain).then_some(placed))
    }

    fn is_plain(&self) -> bool {
        self.slots.is_empty() && self.placed.is_none()
    }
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
    /// Without the blocks that have nothing to keep.
    chests: HashMap<BlockKey, Stored>,
    /// The sum of `chests`.
    bytes: usize,
    stoves: HashMap<BlockKey, Stove>,
}

impl ChestStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// The 27 slots of the block at `key`, empty for a new chest.
    pub fn slots(&self, key: BlockKey) -> Vec<Slot> {
        let stored = self.chests.get(&key);
        let mut slots = stored.map_or_else(Vec::new, |stored| stored.slots.clone());
        slots.resize(CHEST_SLOTS, Slot::empty());
        slots
    }

    /// Whether the store took them: it has limits, because its file has some.
    pub fn set(&mut self, key: BlockKey, slots: &[Slot]) -> bool {
        self.set_all(&[(key, slots)])
    }

    /// All of these blocks, or none of them.
    pub fn set_all(&mut self, blocks: &[(BlockKey, &[Slot])]) -> bool {
        let blocks: Vec<(BlockKey, Stored)> = blocks
            .iter()
            .map(|&(key, slots)| (key, self.refilled(key, slots)))
            .collect();
        if !self.fits(&blocks) {
            return false;
        }
        for (key, stored) in blocks {
            self.insert(key, stored);
        }
        true
    }

    fn refilled(&self, key: BlockKey, slots: &[Slot]) -> Stored {
        let placed = self.chests.get(&key).and_then(|old| old.placed.clone());
        Stored::new(slots, placed)
    }

    /// Whether the file can still be written with these blocks in it. Less than before always fits.
    fn fits(&self, blocks: &[(BlockKey, Stored)]) -> bool {
        let (mut bytes, mut more) = (self.bytes, 0);
        for (key, stored) in blocks.iter().filter(|(_, stored)| !stored.is_plain()) {
            bytes += stored.bytes;
            more += usize::from(!self.chests.contains_key(key) && !self.stoves.contains_key(key));
        }
        let before = blocks.iter().filter_map(|(key, _)| self.chests.get(key));
        bytes -= before.map(|stored| stored.bytes).sum::<usize>();
        (bytes <= MAX_STORE_BYTES || bytes <= self.bytes)
            && (more == 0 || self.blocks() + more <= MAX_CONTAINERS)
    }

    /// All that the file has an entry for.
    fn blocks(&self) -> usize {
        let stoves = self.stoves.keys();
        let alone = stoves.filter(|key| !self.chests.contains_key(key));
        self.chests.len() + alone.count()
    }

    fn insert(&mut self, key: BlockKey, stored: Stored) {
        self.remove(key);
        if !stored.is_plain() {
            self.bytes += stored.bytes;
            self.chests.insert(key, stored);
        }
    }

    fn remove(&mut self, key: BlockKey) -> Option<Stored> {
        let stored = self.chests.remove(&key)?;
        self.bytes -= stored.bytes;
        Some(stored)
    }

    /// Whether the store can take what a block at `key` is placed with.
    pub fn has_room(&self, key: BlockKey, item: &Slot, items: &ItemRegistry) -> bool {
        self.fits(&[(key, Stored::of(item, items))])
    }

    /// The block at `key` was placed from `item` and has what lay in it.
    pub fn place(&mut self, key: BlockKey, item: &Slot, items: &ItemRegistry) {
        self.insert(key, Stored::of(item, items));
    }

    fn component<T>(
        &self,
        key: BlockKey,
        find: impl Fn(&DataComponent) -> Option<&T>,
    ) -> Option<&T> {
        self.placed(key)?.added.iter().find_map(find)
    }

    /// The item the block at `key` was placed from, if it was more than its kind.
    pub fn placed(&self, key: BlockKey) -> Option<&Slot> {
        self.chests.get(&key)?.placed.as_ref()
    }

    /// The name the block at `key` was given on an anvil.
    pub fn name(&self, key: BlockKey) -> Option<&Nbt> {
        self.component(key, |component| match component {
            DataComponent::CustomName(name) => Some(name),
            _ => None,
        })
    }

    /// What somebody has to hold to open the block at `key`.
    pub fn lock(&self, key: BlockKey) -> Option<&Nbt> {
        self.component(key, |component| match component {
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
        let (mut held, placed) = self
            .remove(key)
            .map_or_else(Default::default, |stored| (stored.slots, stored.placed));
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
        let known = self.stoves.contains_key(&key) || self.chests.contains_key(&key);
        if known || self.blocks() < MAX_CONTAINERS {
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
            // Nobody is there who could be told that there is no room.
            self.insert(key, self.refilled(key, &rows));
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

    /// No room for anything more.
    #[cfg(test)]
    pub fn fill_up(&mut self) {
        self.bytes = MAX_STORE_BYTES;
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
                let stored = self.chests.get(&key);
                let item = stored.and_then(|stored| stored.placed.as_ref());
                let item = item.map(|item| patch_of(item, &mut budget));
                SavedContainerV774 {
                    position: [x, y, z],
                    items: stored
                        .into_iter()
                        .flat_map(|stored| &stored.slots)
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
            let placed = container.item.as_ref().and_then(|patch| {
                let item = from_patch(patch);
                if item.is_none() {
                    log::warn!("what the block at {x} {y} {z} was placed from is lost");
                }
                Stored::of(&item?, items).placed
            });
            store.insert((x, y, z), Stored::new(&slots, placed));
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
    use crate::v774::save::{MAX_CONTAINER_BYTES, read_containers, write_containers};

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
        store.place(at, &stack("minecraft:shulker_box", 1), &items);
        assert!(store.is_empty(), "a plain one has nothing to keep");

        let full = Slot {
            added: vec![
                DataComponent::CustomName(Nbt::String("Mine".into())),
                DataComponent::Container(vec![Slot::empty(), stack("minecraft:dirt", 9)]),
            ],
            ..stack("minecraft:shulker_box", 1)
        };
        store.place(at, &full, &items);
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
        let items = items();
        let mut store = ChestStore::new();
        let dirt = Slot {
            count: 1,
            item_id: 1,
            ..Slot::empty()
        };
        let one = std::slice::from_ref(&dirt);
        for x in 0..MAX_CONTAINERS as i32 - 1 {
            assert!(store.set((x, 0, 0), one));
        }
        // A burning furnace has its place in the file too.
        store.wake_stove((1, 1, 0));
        store.wake_stove((2, 1, 0));
        assert_eq!(store.stove_keys(), [(1, 1, 0)]);
        assert!(!store.set((5, 1, 0), one));
        assert!(!store.set_all(&[((5, 0, 0), &[]), ((5, 1, 0), one), ((6, 1, 0), one)]));
        assert_eq!(store.slots((5, 0, 0))[0], dirt, "all or nothing");
        assert!(store.set((5, 0, 0), &[dirt.clone(), dirt.clone()]));
        assert!(store.set((1, 1, 0), one));

        // So large that its file could not be written with more in it.
        let named = Slot {
            added: vec![
                DataComponent::CustomName(Nbt::String("Mine".into())),
                DataComponent::Container(vec![dirt.clone()]),
            ],
            ..dirt.clone()
        };
        let mut store = ChestStore::new();
        assert!(store.set((0, 0, 0), &[dirt.clone(), dirt.clone()]));
        store.fill_up();
        assert!(!store.set((1, 0, 0), one));
        assert!(!store.has_room((1, 0, 0), &named, &items));
        assert!(store.has_room((1, 0, 0), &dirt, &items), "nothing to keep");
        assert!(store.set((0, 0, 0), one), "there is less than before");
        assert!(store.set((1, 0, 0), &[]));
    }

    /// The store counts at least what the file takes, and furnaces that go on have room as well.
    #[test]
    fn the_file_of_a_full_store_can_be_written() {
        let listing = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../mako-difftest/traces/1.21.11-creative-clicks/items.json"
        );
        let listing = std::fs::read(listing).unwrap();
        let listing: serde_json::Value = serde_json::from_slice(&listing).unwrap();
        let names = listing.as_array().unwrap().iter();
        let names = names.map(|item| item["name"].as_str().unwrap());
        let longest = names.max_by_key(|name| name.len()).unwrap();
        let report = format!(r#"{{"minecraft:air": {{}}, "{longest}": {{}}}}"#);
        let items = ItemRegistry::from_items_report(report.as_bytes()).unwrap();
        let named = Slot {
            count: 99,
            item_id: 1,
            added: vec![DataComponent::CustomName(Nbt::String("n".repeat(1000)))],
            removed: vec![5],
        };
        let plain = Slot {
            added: Vec::new(),
            removed: Vec::new(),
            ..named.clone()
        };
        let far = (-29_999_999, -64, -29_999_999);
        let stove = Stove {
            lit_left: MAX_STOVE_VALUE,
            lit_total: MAX_STOVE_VALUE,
            cook: MAX_STOVE_VALUE,
            cook_total: MAX_STOVE_VALUE,
            experience: 1_000_000.0,
            input: 1,
        };
        let size = |store: &ChestStore| {
            let saved = store.to_saved(&items);
            assert_eq!(saved.len(), 1);
            serde_json::to_vec(&saved).unwrap().len()
        };
        let mut store = ChestStore::new();
        for slot in [&plain, &named] {
            store.place(far, &named, &items);
            assert!(store.set(far, &vec![slot.clone(); CHEST_SLOTS]));
            assert!(
                size(&store) <= store.bytes,
                "{} {}",
                size(&store),
                store.bytes
            );
        }
        let mut store = ChestStore::new();
        store.stoves.insert(far, stove);
        let furnaces = (size(&store) + SLOT_BYTES) * MAX_CONTAINERS;
        assert!(MAX_STORE_BYTES + furnaces <= MAX_CONTAINER_BYTES as usize);
    }

    #[test]
    fn no_stack_is_placed_larger_than_it_may_be() {
        let items = items();
        let stone = i32::from(items.index("minecraft:stone").unwrap());
        let stack = |count: i32, added: Vec<DataComponent>| Slot {
            count,
            item_id: stone,
            added,
            removed: Vec::new(),
        };
        let held = vec![
            stack(1_000_000, Vec::new()),
            stack(-3, Vec::new()),
            stack(7, Vec::new()),
        ];
        let item = stack(1, vec![DataComponent::Container(held)]);
        let mut store = ChestStore::new();
        store.place((0, 0, 0), &item, &items);
        let counts: Vec<i32> = store
            .slots((0, 0, 0))
            .iter()
            .map(|slot| slot.count)
            .collect();
        assert_eq!(counts[0], stack_limit(&items, &stack(1, Vec::new())));
        assert_eq!(counts[2], 7);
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
