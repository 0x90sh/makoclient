//! Container storage of the integrated server: up to 27 slots per block, shared by every player
//! through the server config, saved with the world. Clicks in the open window are played out by
//! the same `MenuCopy` the client predicts them with.

use std::collections::{BTreeSet, HashMap};

use mako_protocol::v774::slot::Slot;
use mako_world_v774::{ItemRegistry, MenuKind};

use super::brewing::{BREW_TICKS, Brew, Brewed, INGREDIENT, MOST_FUEL, STAND, STAND_SLOTS};
use super::crafter::GRID_SLOTS;
use super::doubled::is_chest;
use super::furnace::{Cooker, STOVE_SLOTS, Stove};
use super::item_data::{Budget, from_saved, to_saved};
use super::recipes::RecipeBook;
use super::save::{
    SavedBrewV774, SavedContainerV774, SavedCrafterV774, SavedSlotV774, SavedStoveV774,
};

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
            "dispenser" => "container.dispenser",
            "dropper" => "container.dropper",
            "crafter" => "container.crafter",
            STAND => "container.brewing",
            _ if self.second.is_some() => "container.chestDouble",
            _ => "container.chest",
        }
    }
}

/// Whether a click on the block opens its window.
pub fn stores_items(block: &str) -> bool {
    has_lid(block)
        || matches!(
            block,
            "hopper" | "dispenser" | "dropper" | "crafter" | STAND
        )
        || Cooker::of(block).is_some()
}

/// Whether the block sounds and moves when it is looked into.
pub fn has_lid(block: &str) -> bool {
    block == "barrel" || is_chest(block)
}

/// The `minecraft:menu` number of the window of a block.
pub fn menu_of(block: &str, double: bool) -> i32 {
    let kind = match Cooker::of(block) {
        Some(Cooker::Furnace) => MenuKind::Furnace,
        Some(Cooker::BlastFurnace) => MenuKind::BlastFurnace,
        Some(Cooker::Smoker) => MenuKind::Smoker,
        None if block == "hopper" => MenuKind::Hopper,
        None if matches!(block, "dispenser" | "dropper") => MenuKind::Generic3x3,
        None if block == "crafter" => MenuKind::Crafter,
        None if block == STAND => MenuKind::BrewingStand,
        None => MenuKind::Generic {
            rows: if double { 6 } else { 3 },
        },
    };
    kind.id()
}

#[derive(Debug, Default)]
pub struct ChestStore {
    chests: HashMap<BlockKey, Vec<Slot>>,
    stoves: HashMap<BlockKey, Stove>,
    /// The slots that are turned off in a crafter, as bits. One with all turned on is not in here.
    crafters: HashMap<BlockKey, u16>,
    /// Brewing stands at work or with fuel left.
    brews: HashMap<BlockKey, Brew>,
    /// The stands in which the next tick may do something.
    awake: BTreeSet<BlockKey>,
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
        if !self.has_room(key) {
            return;
        }
        let mut stored = slots.to_vec();
        stored.resize(CHEST_SLOTS, Slot::empty());
        self.chests.insert(key, stored);
    }

    /// Every block that has something to keep.
    fn keys(&self) -> BTreeSet<BlockKey> {
        let others = self.stoves.keys().chain(self.crafters.keys());
        let others = others.chain(self.brews.keys());
        self.chests.keys().chain(others).copied().collect()
    }

    /// Whether the block at `key` can keep something. A save takes no more than `MAX_CONTAINERS`.
    pub fn has_room(&self, key: BlockKey) -> bool {
        let known = self.chests.contains_key(&key)
            || self.stoves.contains_key(&key)
            || self.crafters.contains_key(&key)
            || self.brews.contains_key(&key);
        let most = self.chests.len() + self.stoves.len() + self.crafters.len() + self.brews.len();
        known || most < MAX_CONTAINERS || self.keys().len() < MAX_CONTAINERS
    }

    /// Empties the block at `key` (broken): returns the stacks to drop.
    pub fn take(&mut self, key: BlockKey) -> Vec<Slot> {
        self.stoves.remove(&key);
        self.crafters.remove(&key);
        self.brews.remove(&key);
        self.awake.remove(&key);
        self.chests
            .remove(&key)
            .unwrap_or_default()
            .into_iter()
            .filter(|slot| !slot.is_empty())
            .collect()
    }

    pub(super) fn stove(&self, key: BlockKey) -> Stove {
        self.stoves.get(&key).copied().unwrap_or_default()
    }

    pub(super) fn wake_stove(&mut self, key: BlockKey) {
        if self.has_room(key) {
            self.stoves.entry(key).or_default();
        }
    }

    /// The slots of the crafter at `key` that are turned off, as bits.
    pub(super) fn turned_off(&self, key: BlockKey) -> u16 {
        self.crafters.get(&key).copied().unwrap_or_default()
    }

    /// Turns a slot of the crafter at `key` on or off. One with something in it stays as it is.
    pub(super) fn turn(&mut self, key: BlockKey, slot: i32, on: bool) {
        let Some(slot) = usize::try_from(slot).ok().filter(|&slot| slot < GRID_SLOTS) else {
            return;
        };
        let full = self.chests.get(&key).and_then(|slots| slots.get(slot));
        if full.is_some_and(|stack| !stack.is_empty()) || !self.has_room(key) {
            return;
        }
        let bit = 1 << slot;
        let off = self.turned_off(key);
        self.keep_turned_off(key, if on { off & !bit } else { off | bit });
    }

    fn keep_turned_off(&mut self, key: BlockKey, off: u16) {
        if off == 0 {
            self.crafters.remove(&key);
        } else {
            self.crafters.insert(key, off);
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

    pub(super) fn brew(&self, key: BlockKey) -> Brew {
        self.brews.get(&key).copied().unwrap_or_default()
    }

    /// Lets the stand at `key` look into its slots in the next tick.
    pub(super) fn wake_stand(&mut self, key: BlockKey) {
        self.awake.insert(key);
    }

    pub(super) fn awake_stands(&self) -> impl Iterator<Item = BlockKey> + use<'_> {
        self.awake.iter().copied()
    }

    pub(super) fn tick_stand(&mut self, key: BlockKey, items: &ItemRegistry) -> Brewed {
        let mut brew = self.brew(key);
        let mut rows = self.slots(key);
        let mut slots: [Slot; STAND_SLOTS] = std::array::from_fn(|slot| rows[slot].clone());
        let brewed = brew.tick(&mut slots, items);
        if rows[..STAND_SLOTS] != slots {
            rows[..STAND_SLOTS].clone_from_slice(&slots);
            self.set(key, &rows);
        }
        if !brew.goes_on(&slots, items) {
            self.awake.remove(&key);
        }
        if brew.left == 0 && brew.fuel == 0 {
            self.brews.remove(&key);
        } else {
            self.brews.insert(key, brew);
        }
        brewed
    }

    pub fn len(&self) -> usize {
        self.chests.len()
    }

    pub fn is_empty(&self) -> bool {
        self.chests.is_empty()
    }

    pub fn to_saved(&self, items: &ItemRegistry) -> Vec<SavedContainerV774> {
        let mut budget = Budget::containers();
        self.keys()
            .into_iter()
            .map(|key| {
                budget.next_block();
                let (x, y, z) = key;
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
                    crafter: self.crafters.get(&key).map(|off| SavedCrafterV774 {
                        off: (0..GRID_SLOTS as i64)
                            .filter(|slot| off & 1 << slot != 0)
                            .collect(),
                    }),
                    brewing: (self.brews.contains_key(&key) || self.awake.contains(&key)).then(
                        || {
                            let brew = self.brew(key);
                            SavedBrewV774 {
                                left: brew.left,
                                fuel: brew.fuel,
                            }
                        },
                    ),
                }
            })
            .filter(|container| {
                !container.items.is_empty()
                    || container.furnace.is_some()
                    || container.crafter.is_some()
                    || container.brewing.is_some()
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
            if let Some(crafter) = &container.crafter {
                let known = crafter.off.iter();
                let known = known.filter(|slot| (0..GRID_SLOTS as i64).contains(slot));
                store.keep_turned_off((x, y, z), known.fold(0, |off, slot| off | 1 << slot));
            }
            if let Some(brewing) = &container.brewing {
                let brew = Brew {
                    left: brewing.left.clamp(0, BREW_TICKS),
                    fuel: brewing.fuel.clamp(0, MOST_FUEL),
                    ingredient: slots[INGREDIENT].item_id,
                };
                if brew.left > 0 || brew.fuel > 0 {
                    store.brews.insert((x, y, z), brew);
                }
                store.wake_stand((x, y, z));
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

        assert_eq!(store.take((1, 2, 3)).len(), 1);
        assert!(store.is_empty());
        assert!(store.take((1, 2, 3)).is_empty());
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
    fn a_crafter_keeps_the_slots_that_are_turned_off() {
        let items = items();
        let at = (4, 5, 6);
        let mut store = ChestStore::new();
        for slot in [0, 8, 9, -1, i32::MAX] {
            store.turn(at, slot, false);
        }
        assert_eq!(store.turned_off(at), 0b1_0000_0001);
        let mut saved = store.to_saved(&items);
        assert_eq!(saved.len(), 1, "also with nothing in it");
        let text = serde_json::to_string(&saved).unwrap();
        assert!(text.contains(r#""crafter":{"off":[0,8]}"#), "{text}");
        saved[0].crafter.as_mut().unwrap().off.extend([9, 64, -1]);
        let mut restored = ChestStore::restore(&saved, &items);
        assert_eq!(restored.turned_off(at), 0b1_0000_0001);
        restored.turn(at, 0, true);
        assert_eq!(restored.turned_off(at), 0b1_0000_0000);
        restored.turn(at, 8, true);
        assert!(restored.to_saved(&items).is_empty());
        store.take(at);
        assert!(store.to_saved(&items).is_empty());
    }

    #[test]
    fn a_stand_keeps_its_work_and_sleeps_when_it_has_none() {
        let items = ItemRegistry::from_items_report(
            br#"{"minecraft:air": {}, "minecraft:blaze_powder": {}, "minecraft:sugar": {}}"#,
        )
        .unwrap();
        let stack = |name: &str, count: i32| Slot {
            count,
            item_id: i32::from(items.index(name).unwrap()),
            ..Slot::empty()
        };
        let at = (4, 5, 6);
        let through_the_save = |store: &ChestStore| {
            let text = serde_json::to_string(&store.to_saved(&items)).unwrap();
            let saved: Vec<SavedContainerV774> = serde_json::from_str(&text).unwrap();
            ChestStore::restore(&saved, &items)
        };
        let mut rows = vec![Slot::empty(); CHEST_SLOTS];
        rows[4] = stack("minecraft:blaze_powder", 2);
        let mut store = ChestStore::new();
        store.set(at, &rows);
        store.wake_stand(at);
        // Saved before the first tick, it still takes its fuel after the load.
        store = through_the_save(&store);
        assert_eq!(store.awake_stands().collect::<Vec<_>>(), [at]);
        store.tick_stand(at, &items);
        assert_eq!(
            (store.brew(at).fuel, store.slots(at)[4].count),
            (MOST_FUEL, 1)
        );
        assert_eq!(store.awake_stands().count(), 0, "nothing to brew");

        rows[3] = stack("minecraft:sugar", 1);
        store.set(at, &rows);
        let brew = Brew {
            left: 77,
            fuel: 5,
            ingredient: rows[3].item_id,
        };
        store.brews.insert(at, brew);
        assert_eq!(through_the_save(&store).brew(at), brew);
        let mut saved = store.to_saved(&items);
        saved[0].brewing = Some(SavedBrewV774 {
            left: i32::MAX,
            fuel: -3,
        });
        let brew = ChestStore::restore(&saved, &items).brew(at);
        assert_eq!((brew.left, brew.fuel), (BREW_TICKS, 0));

        // Fuel alone stays, and nothing of it is left for the next stand.
        store.set(at, &[]);
        assert_eq!(through_the_save(&store).brew(at).fuel, 5);
        store.take(at);
        assert!(store.to_saved(&items).is_empty());
    }

    /// The reader takes no more containers than that, so there must not be more, whatever they keep.
    #[test]
    fn a_full_store_takes_nothing_new() {
        let dirt = [Slot {
            count: 1,
            item_id: 1,
            ..Slot::empty()
        }];
        let mut store = ChestStore::new();
        for x in 0..MAX_CONTAINERS as i32 {
            match x % 4 {
                0 => store.set((x, 0, 0), &dirt),
                1 => store.turn((x, 0, 0), 4, false),
                2 => store.wake_stove((x, 0, 0)),
                _ => {
                    let fuel = Brew {
                        fuel: 1,
                        ..Brew::default()
                    };
                    store.brews.insert((x, 0, 0), fuel);
                }
            }
        }
        // More of a block that is known already.
        store.turn((0, 0, 0), 4, false);
        store.set((1, 0, 0), &dirt);
        assert!(store.has_room((1, 0, 0)) && !store.has_room((1, 1, 0)));
        store.set((1, 1, 0), &dirt);
        store.turn((1, 1, 0), 4, false);
        store.wake_stove((1, 1, 0));
        assert_eq!(store.keys().len(), MAX_CONTAINERS);
        store.take((2, 0, 0));
        assert!(store.has_room((1, 1, 0)));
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
        for (block, title, kind) in [
            ("dispenser", "container.dispenser", MenuKind::Generic3x3),
            ("dropper", "container.dropper", MenuKind::Generic3x3),
            ("crafter", "container.crafter", MenuKind::Crafter),
        ] {
            assert!(stores_items(block) && !has_lid(block));
            assert_eq!(one.title(block), title);
            assert_eq!(menu_of(block, false), kind.id());
        }
        assert!(stores_items(STAND) && !has_lid(STAND));
        assert_eq!(one.title(STAND), "container.brewing");
        assert_eq!(menu_of(STAND, false), MenuKind::BrewingStand.id());
        assert!(!stores_items("crafting_table"));
    }
}
