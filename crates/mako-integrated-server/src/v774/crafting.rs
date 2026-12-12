//! The crafting menus of the integrated server: the 2x2 grid of the player
//! menu (menu slots 0 to 4, kept in the player inventory) and the 3x3 grid of
//! a crafting table. Both share one slot layout: slot 0 is the result, the
//! grid follows, then the player's storage.

use mako_protocol::v774::slot::Slot;
use mako_world_v774::inventory::{
    CLICK_LEFT, CLICK_RIGHT, CRAFTING_TABLE_CRAFT_SLOTS, CRAFTING_TABLE_SLOTS, PLAYER_MENU_SLOTS,
    click_left, click_right, max_stack_size, same_kind,
};
use mako_world_v774::{InventoryState, ItemRegistry};

use super::recipes::RecipeBook;

pub const MODE_PICKUP: i32 = 0;
pub const MODE_QUICK_MOVE: i32 = 1;

const RESULT: usize = 0;
const PLAYER_GRID_WIDTH: usize = 2;
const TABLE_GRID_WIDTH: usize = 3;
const PLAYER_STORAGE_START: usize = 9;
const STORAGE_SLOTS: usize = 36;
const MAIN_SLOTS: usize = 27;
const MAX_CONTAINER_ID: i32 = 100;
// Items that stay behind in the grid when a recipe uses them up.
const REMAINDERS: [(&str, &str); 2] = [
    ("minecraft:milk_bucket", "minecraft:bucket"),
    ("minecraft:honey_bottle", "minecraft:glass_bottle"),
];

#[derive(Debug)]
struct Table {
    id: i32,
    state_id: i32,
    slots: Vec<Slot>,
}

/// The open crafting menu, the player's own or a crafting table.
#[derive(Debug, Default)]
pub struct Crafting {
    table: Option<Table>,
    last_id: i32,
}

struct Menu<'a> {
    inventory: &'a mut InventoryState,
    table: Option<&'a mut Vec<Slot>>,
}

fn note(changes: &mut Vec<usize>, slot: usize) {
    if !changes.contains(&slot) {
        changes.push(slot);
    }
}

impl Menu<'_> {
    fn grid_width(&self) -> usize {
        if self.table.is_some() {
            TABLE_GRID_WIDTH
        } else {
            PLAYER_GRID_WIDTH
        }
    }

    fn storage_start(&self) -> usize {
        if self.table.is_some() {
            CRAFTING_TABLE_CRAFT_SLOTS
        } else {
            PLAYER_STORAGE_START
        }
    }

    fn grid(&self) -> std::ops::Range<usize> {
        1..1 + self.grid_width() * self.grid_width()
    }

    fn main_slots(&self) -> std::ops::Range<usize> {
        self.storage_start()..self.storage_start() + MAIN_SLOTS
    }

    fn hotbar_slots(&self) -> std::ops::Range<usize> {
        self.storage_start() + MAIN_SLOTS..self.storage_start() + STORAGE_SLOTS
    }

    fn get(&self, slot: usize) -> &Slot {
        match &self.table {
            Some(table) if slot < CRAFTING_TABLE_CRAFT_SLOTS => &table[slot],
            Some(_) => &self.inventory.player_slots[slot - 1],
            None => &self.inventory.player_slots[slot],
        }
    }

    fn get_mut(&mut self, slot: usize) -> &mut Slot {
        match &mut self.table {
            Some(table) if slot < CRAFTING_TABLE_CRAFT_SLOTS => &mut table[slot],
            Some(_) => &mut self.inventory.player_slots[slot - 1],
            None => &mut self.inventory.player_slots[slot],
        }
    }

    /// Hotbar first, then the main grid: where vanilla puts returned items.
    fn inventory_order(&self) -> Vec<usize> {
        self.hotbar_slots().chain(self.main_slots()).collect()
    }

    fn refresh_result(&mut self, recipes: &RecipeBook, changes: &mut Vec<usize>) {
        let cells: Vec<Option<i32>> = self
            .grid()
            .map(|slot| {
                let stack = self.get(slot);
                (!stack.is_empty()).then_some(stack.item_id)
            })
            .collect();
        let result = match recipes.find(&cells, self.grid_width()) {
            Some(crafted) => Slot {
                count: crafted.count,
                item_id: crafted.item_id,
                ..Slot::empty()
            },
            None => Slot::empty(),
        };
        if *self.get(RESULT) != result {
            *self.get_mut(RESULT) = result;
            note(changes, RESULT);
        }
    }

    fn room_for(&self, order: &[usize], stack: &Slot, items: &ItemRegistry) -> bool {
        let max = max_stack_size(items, stack.item_id);
        let free: i32 = order
            .iter()
            .map(|&slot| {
                let held = self.get(slot);
                if held.is_empty() {
                    max
                } else if same_kind(held, stack) {
                    (max - held.count).max(0)
                } else {
                    0
                }
            })
            .sum();
        free >= stack.count
    }

    /// Merges into matching stacks first, then fills empty slots, both in
    /// `order`. Returns what did not fit.
    fn insert(
        &mut self,
        order: &[usize],
        mut stack: Slot,
        items: &ItemRegistry,
        changes: &mut Vec<usize>,
    ) -> Slot {
        let max = max_stack_size(items, stack.item_id);
        for &slot in order {
            if stack.is_empty() {
                break;
            }
            let held = self.get_mut(slot);
            if held.is_empty() || !same_kind(held, &stack) || held.count >= max {
                continue;
            }
            let moved = (max - held.count).min(stack.count);
            held.count += moved;
            stack.count -= moved;
            note(changes, slot);
        }
        for &slot in order {
            if stack.is_empty() {
                break;
            }
            if !self.get(slot).is_empty() {
                continue;
            }
            let moved = stack.count.min(max);
            *self.get_mut(slot) = Slot {
                count: moved,
                ..stack.clone()
            };
            stack.count -= moved;
            note(changes, slot);
        }
        if stack.is_empty() {
            Slot::empty()
        } else {
            stack
        }
    }

    /// One craft was taken: every grid slot gives up one item.
    fn consume_grid(&mut self, items: &ItemRegistry, changes: &mut Vec<usize>) {
        for slot in self.grid() {
            let held = self.get(slot);
            if held.is_empty() {
                continue;
            }
            let remainder = remainder_of(items, held.item_id);
            let held = self.get_mut(slot);
            held.count -= 1;
            let emptied = held.is_empty();
            if emptied {
                *held = Slot::empty();
            }
            note(changes, slot);
            let Some(item_id) = remainder else {
                continue;
            };
            let leftover = Slot {
                count: 1,
                item_id,
                ..Slot::empty()
            };
            if emptied {
                *self.get_mut(slot) = leftover;
            } else {
                let order = self.inventory_order();
                self.insert(&order, leftover, items, changes);
            }
        }
    }

    fn click_result(&mut self, recipes: &RecipeBook, items: &ItemRegistry) -> Vec<usize> {
        let mut changes = Vec::new();
        let result = self.get(RESULT).clone();
        if result.is_empty() {
            return changes;
        }
        let cursor = &mut self.inventory.cursor;
        if cursor.is_empty() {
            *cursor = result;
        } else if same_kind(cursor, &result)
            && cursor.count + result.count <= max_stack_size(items, result.item_id)
        {
            cursor.count += result.count;
        } else {
            return changes;
        }
        note(&mut changes, RESULT);
        self.consume_grid(items, &mut changes);
        self.refresh_result(recipes, &mut changes);
        changes
    }

    fn shift_result(&mut self, recipes: &RecipeBook, items: &ItemRegistry) -> Vec<usize> {
        let mut changes = Vec::new();
        let order: Vec<usize> = self.main_slots().chain(self.hotbar_slots()).rev().collect();
        loop {
            let result = self.get(RESULT).clone();
            if result.is_empty() || !self.room_for(&order, &result, items) {
                break;
            }
            self.insert(&order, result, items, &mut changes);
            self.consume_grid(items, &mut changes);
            self.refresh_result(recipes, &mut changes);
        }
        changes
    }

    fn pickup(
        &mut self,
        slot: usize,
        button: i8,
        recipes: &RecipeBook,
        items: &ItemRegistry,
    ) -> Vec<usize> {
        if slot == RESULT {
            return self.click_result(recipes, items);
        }
        let mut changes = Vec::new();
        let held = self.get(slot).clone();
        let cursor = self.inventory.cursor.clone();
        let (held_after, cursor_after) = if button == CLICK_LEFT {
            click_left(held.clone(), cursor.clone(), items)
        } else {
            click_right(held.clone(), cursor.clone(), items)
        };
        if held_after == held && cursor_after == cursor {
            return changes;
        }
        *self.get_mut(slot) = held_after;
        self.inventory.cursor = cursor_after;
        note(&mut changes, slot);
        if self.grid().contains(&slot) {
            self.refresh_result(recipes, &mut changes);
        }
        changes
    }

    fn quick_move(
        &mut self,
        slot: usize,
        recipes: &RecipeBook,
        items: &ItemRegistry,
    ) -> Vec<usize> {
        if slot == RESULT {
            return self.shift_result(recipes, items);
        }
        let mut changes = Vec::new();
        let stack = self.get(slot).clone();
        if stack.is_empty() {
            return changes;
        }
        let order: Vec<usize> = if self.main_slots().contains(&slot) {
            self.hotbar_slots().collect()
        } else if self.hotbar_slots().contains(&slot) {
            self.main_slots().collect()
        } else {
            self.inventory_order()
        };
        let rest = self.insert(&order, stack.clone(), items, &mut changes);
        if rest.count == stack.count {
            return changes;
        }
        *self.get_mut(slot) = rest;
        note(&mut changes, slot);
        if self.grid().contains(&slot) {
            self.refresh_result(recipes, &mut changes);
        }
        changes
    }

    /// Hands the grid and the cursor stack back to the inventory and returns
    /// what did not fit.
    fn give_back(&mut self, items: &ItemRegistry) -> Vec<Slot> {
        let order = self.inventory_order();
        let mut ignored = Vec::new();
        let mut stacks: Vec<Slot> = self.grid().map(|slot| self.get(slot).clone()).collect();
        stacks.push(std::mem::replace(&mut self.inventory.cursor, Slot::empty()));
        for slot in self.grid().chain([RESULT]) {
            *self.get_mut(slot) = Slot::empty();
        }
        stacks
            .into_iter()
            .filter(|stack| !stack.is_empty())
            .map(|stack| self.insert(&order, stack, items, &mut ignored))
            .filter(|rest| !rest.is_empty())
            .collect()
    }
}

fn remainder_of(items: &ItemRegistry, item_id: i32) -> Option<i32> {
    let name = u16::try_from(item_id).ok().and_then(|id| items.name(id))?;
    let (_, remainder) = REMAINDERS.iter().find(|(used, _)| *used == name)?;
    items.index(remainder).map(i32::from)
}

impl Crafting {
    fn menu<'a>(&'a mut self, inventory: &'a mut InventoryState) -> Menu<'a> {
        Menu {
            inventory,
            table: self.table.as_mut().map(|table| &mut table.slots),
        }
    }

    /// The container id clients use: 0 for the player menu.
    pub fn container_id(&self) -> i32 {
        self.table.as_ref().map_or(0, |table| table.id)
    }

    pub fn state_id(&self, inventory: &InventoryState) -> i32 {
        self.table
            .as_ref()
            .map_or(inventory.player_state_id, |table| table.state_id)
    }

    pub fn bump_state_id(&mut self, inventory: &mut InventoryState) -> i32 {
        match &mut self.table {
            Some(table) => {
                table.state_id = table.state_id.wrapping_add(1);
                table.state_id
            }
            None => {
                inventory.bump_state_id();
                inventory.player_state_id
            }
        }
    }

    pub fn slot(&self, inventory: &InventoryState, slot: usize) -> Slot {
        match &self.table {
            Some(table) if slot < CRAFTING_TABLE_CRAFT_SLOTS => table.slots[slot].clone(),
            Some(_) => inventory.player_slots[slot - 1].clone(),
            None => inventory.player_slots[slot].clone(),
        }
    }

    /// Every slot of the open menu, as a content packet carries them.
    pub fn contents(&self, inventory: &InventoryState) -> Vec<Slot> {
        match &self.table {
            Some(table) => table
                .slots
                .iter()
                .chain(&inventory.player_slots[PLAYER_STORAGE_START..PLAYER_MENU_SLOTS - 1])
                .cloned()
                .collect(),
            None => inventory.player_slots.clone(),
        }
    }

    pub fn open_table(&mut self) -> i32 {
        self.last_id = self.last_id % MAX_CONTAINER_ID + 1;
        self.table = Some(Table {
            id: self.last_id,
            state_id: 0,
            slots: vec![Slot::empty(); CRAFTING_TABLE_CRAFT_SLOTS],
        });
        self.last_id
    }

    /// Applies a click and returns the menu slots that changed. Only pick-up
    /// and shift clicks are handled.
    pub fn click(
        &mut self,
        inventory: &mut InventoryState,
        recipes: &RecipeBook,
        items: &ItemRegistry,
        slot: i16,
        button: i8,
        mode: i32,
    ) -> Vec<usize> {
        let Some(slot) = usize::try_from(slot)
            .ok()
            .filter(|&slot| slot < CRAFTING_TABLE_SLOTS)
        else {
            return Vec::new();
        };
        if button != CLICK_LEFT && button != CLICK_RIGHT {
            return Vec::new();
        }
        let mut menu = self.menu(inventory);
        match mode {
            MODE_PICKUP => menu.pickup(slot, button, recipes, items),
            MODE_QUICK_MOVE => menu.quick_move(slot, recipes, items),
            _ => Vec::new(),
        }
    }

    /// Closes the open menu: the grid and the cursor stack go back to the
    /// inventory. Returns the stacks that did not fit.
    pub fn close(&mut self, inventory: &mut InventoryState, items: &ItemRegistry) -> Vec<Slot> {
        let rest = self.menu(inventory).give_back(items);
        self.table = None;
        rest
    }
}
