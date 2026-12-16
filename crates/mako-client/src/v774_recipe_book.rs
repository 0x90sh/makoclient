//! The recipe book of the 1.21.11 crafting screens: the recipes the server
//! announced, a page of them by category, the craftable filter, and the
//! packets a click sends. The book sits left of the inventory or crafting
//! table screen; opening it shifts that screen to the right.

use mako_protocol::v774::containers::SlotDisplay;
use mako_protocol::v774::play::serverbound::PlaceRecipe;
use mako_protocol::v774::recipe_book::clientbound::{
    PlaceGhostRecipe, RecipeBookAdd, RecipeBookSettings,
};
use mako_protocol::v774::recipe_book::serverbound::ChangeRecipeBookSettings;
use mako_protocol::v774::recipe_book::{
    BOOK_CRAFTING, CATEGORY_CRAFTING_BUILDING, CATEGORY_CRAFTING_EQUIPMENT, CATEGORY_CRAFTING_MISC,
    CATEGORY_CRAFTING_REDSTONE, RecipeDisplay,
};
use mako_protocol::v774::slot::HolderSet;
use mako_render::{Ui, Weight, rgb, rgba};
use mako_world_v774::inventory::CRAFTING_TABLE_CRAFT_SLOTS;
use mako_world_v774::{InventoryState, ItemRegistry, PLAYER_MENU_SLOTS, RegistryLookups};

use crate::v774_crafting::table_slot_rect;
use crate::v774_hud::{IconResolver, SlotIcon, draw_stack, inventory_slot_rect, item_icon};

const BOOK_WIDTH: f32 = 147.0;
const BOOK_HEIGHT: f32 = 166.0;
const BOOK_GAP: f32 = 2.0;
const SHIFT: f32 = 77.0;
const TAB_COUNT: usize = 5;
const TAB_WIDTH: f32 = 27.0;
const TAB_HEIGHT: f32 = 24.0;
const TAB_X: f32 = 4.0;
const TAB_Y: f32 = 4.0;
const GRID_X: f32 = 11.0;
const GRID_Y: f32 = 32.0;
const CELL: f32 = 25.0;
const COLUMNS: usize = 5;
const ROWS: usize = 4;
const PAGE_SIZE: usize = COLUMNS * ROWS;
const PAGER_Y: f32 = 136.0;
const ARROW_WIDTH: f32 = 22.0;
const ARROW_HEIGHT: f32 = 14.0;
const PREVIOUS_X: f32 = 11.0;
const NEXT_X: f32 = BOOK_WIDTH - 11.0 - ARROW_WIDTH;
const FILTER_X: f32 = 11.0;
const FILTER_Y: f32 = 154.0;
const FILTER_BOX: f32 = 10.0;
const BUTTON_WIDTH: f32 = 20.0;
const BUTTON_HEIGHT: f32 = 18.0;
const INVENTORY_BUTTON: (f32, f32) = (104.0, 58.0);
const TABLE_BUTTON: (f32, f32) = (5.0, 35.0);
const ICON: f32 = 16.0;
const TEXT_SIZE: f32 = 9.0;
const WHITE: u32 = 0xffffff;
const GRID_PLAYER: usize = 2;
const GRID_TABLE: usize = 3;
const FIRST_STORAGE: usize = 9;
const PLAYER_GRID: std::ops::Range<usize> = 1..5;
const TAB_ITEMS: [&str; TAB_COUNT] = [
    "minecraft:crafting_table",
    "minecraft:bricks",
    "minecraft:redstone",
    "minecraft:iron_sword",
    "minecraft:lava_bucket",
];
const BUTTON_ITEM: &str = "minecraft:knowledge_book";

/// Which crafting screen the book is attached to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Inventory,
    Table,
}

impl Screen {
    fn button(self) -> (f32, f32) {
        match self {
            Self::Inventory => INVENTORY_BUTTON,
            Self::Table => TABLE_BUTTON,
        }
    }

    fn grid_width(self) -> usize {
        match self {
            Self::Inventory => GRID_PLAYER,
            Self::Table => GRID_TABLE,
        }
    }
}

/// What a click on the book wants done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Press {
    /// Not on the book: the screen handles the click.
    Ignored,
    Handled,
    Settings(ChangeRecipeBookSettings),
    Place(PlaceRecipe),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Hit {
    Toggle,
    Tab(usize),
    Recipe(usize),
    Previous,
    Next,
    Filter,
    Panel,
}

#[derive(Debug)]
struct Entry {
    display_id: i32,
    category: i32,
    result: (i32, i32),
    /// The item sets the recipe needs, the smallest set first.
    needs: Vec<Box<[i32]>>,
}

#[derive(Debug)]
struct Ghost {
    width: usize,
    shapeless: bool,
    items: Vec<Option<i32>>,
}

#[derive(Debug, Clone, Copy)]
struct Cell {
    icon: SlotIcon,
    craftable: bool,
}

const EMPTY_CELL: Cell = Cell {
    icon: SlotIcon::EMPTY,
    craftable: false,
};

#[derive(Debug)]
pub struct RecipeBookUi {
    entries: Vec<Entry>,
    craftable: Vec<bool>,
    view: Vec<u32>,
    open: bool,
    filtering: bool,
    tab: usize,
    page: usize,
    dirty: bool,
    counts: Vec<(i32, i32)>,
    used: Vec<i32>,
    cells: [Cell; PAGE_SIZE],
    tab_icons: [SlotIcon; TAB_COUNT],
    button_icon: SlotIcon,
    page_label: String,
    ghost: Option<Ghost>,
    ghost_icons: [SlotIcon; GRID_TABLE * GRID_TABLE],
}

impl Default for RecipeBookUi {
    fn default() -> Self {
        Self::new()
    }
}

fn shown_item(display: &SlotDisplay, lookups: &RegistryLookups) -> Option<i32> {
    match display {
        SlotDisplay::Item(id) => Some(*id),
        SlotDisplay::ItemStack(slot) if !slot.is_empty() => Some(slot.item_id),
        SlotDisplay::Tag(tag) => lookups.item_tag(tag).and_then(|ids| ids.first().copied()),
        SlotDisplay::WithRemainder { input, .. } => shown_item(input, lookups),
        SlotDisplay::Composite(all) => all.iter().find_map(|d| shown_item(d, lookups)),
        _ => None,
    }
}

fn category_of_tab(tab: usize) -> Option<i32> {
    match tab {
        1 => Some(CATEGORY_CRAFTING_BUILDING),
        2 => Some(CATEGORY_CRAFTING_REDSTONE),
        3 => Some(CATEGORY_CRAFTING_EQUIPMENT),
        4 => Some(CATEGORY_CRAFTING_MISC),
        _ => None,
    }
}

fn inside(point: (f32, f32), x: f32, y: f32, w: f32, h: f32) -> bool {
    (x..x + w).contains(&point.0) && (y..y + h).contains(&point.1)
}

fn label_y(ui: &mut Ui, center: f32) -> f32 {
    center - ui.cap_middle(0.0, TEXT_SIZE, Weight::Regular)
}

impl RecipeBookUi {
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
            craftable: Vec::new(),
            view: Vec::new(),
            open: false,
            filtering: false,
            tab: 0,
            page: 0,
            dirty: true,
            counts: Vec::new(),
            used: Vec::new(),
            cells: [EMPTY_CELL; PAGE_SIZE],
            tab_icons: [SlotIcon::EMPTY; TAB_COUNT],
            button_icon: SlotIcon::EMPTY,
            page_label: String::new(),
            ghost: None,
            ghost_icons: [SlotIcon::EMPTY; GRID_TABLE * GRID_TABLE],
        }
    }

    /// How far the screen moves right while the book is open.
    pub fn shift(&self) -> f32 {
        if self.open { SHIFT } else { 0.0 }
    }

    pub fn add(&mut self, packet: &RecipeBookAdd, lookups: &RegistryLookups) {
        if packet.replace {
            self.entries.clear();
        }
        for entry in &packet.entries {
            if !(CATEGORY_CRAFTING_BUILDING..=CATEGORY_CRAFTING_MISC).contains(&entry.category)
                || !matches!(
                    entry.display,
                    RecipeDisplay::Shaped { .. } | RecipeDisplay::Shapeless { .. }
                )
            {
                continue;
            }
            let Some(result) = entry.display.result().shown_item() else {
                continue;
            };
            let mut needs: Vec<Box<[i32]>> = entry
                .requirements
                .iter()
                .flatten()
                .map(|set| match set {
                    HolderSet::Ids(ids) => {
                        let mut ids = ids.clone();
                        ids.sort_unstable();
                        ids.into()
                    }
                    HolderSet::Tag(tag) => {
                        let mut ids = lookups.item_tag(tag).unwrap_or_default().to_vec();
                        ids.sort_unstable();
                        ids.into()
                    }
                })
                .collect();
            needs.sort_by_key(|set| set.len());
            let kept = Entry {
                display_id: entry.display_id,
                category: entry.category,
                result,
                needs,
            };
            match self
                .entries
                .iter()
                .position(|known| known.display_id == entry.display_id)
            {
                Some(at) => self.entries[at] = kept,
                None => self.entries.push(kept),
            }
        }
        self.craftable.clear();
        self.craftable.resize(self.entries.len(), false);
        self.dirty = true;
    }

    pub fn remove(&mut self, display_ids: &[i32]) {
        self.entries
            .retain(|entry| !display_ids.contains(&entry.display_id));
        self.craftable.clear();
        self.craftable.resize(self.entries.len(), false);
        self.dirty = true;
    }

    pub fn settings(&mut self, packet: &RecipeBookSettings) {
        let book = packet.books[BOOK_CRAFTING as usize];
        self.open = book.open;
        self.filtering = book.filtering;
        self.dirty = true;
    }

    pub fn set_ghost(&mut self, packet: &PlaceGhostRecipe, lookups: &RegistryLookups) {
        let (width, shapeless, ingredients) = match &packet.display {
            RecipeDisplay::Shaped {
                width, ingredients, ..
            } => (
                usize::try_from(*width).unwrap_or(1).max(1),
                false,
                ingredients,
            ),
            RecipeDisplay::Shapeless { ingredients, .. } => (1, true, ingredients),
            _ => return,
        };
        self.ghost = Some(Ghost {
            width,
            shapeless,
            items: ingredients
                .iter()
                .map(|display| shown_item(display, lookups))
                .collect(),
        });
    }

    pub fn clear_ghost(&mut self) {
        self.ghost = None;
    }

    fn origin(&self, panel: (f32, f32)) -> (f32, f32) {
        (panel.0 - BOOK_GAP - BOOK_WIDTH, panel.1)
    }

    fn pages(&self) -> usize {
        self.view.len().div_ceil(PAGE_SIZE).max(1)
    }

    fn count_items(&mut self, inventory: &InventoryState) {
        self.counts.clear();
        let table = inventory
            .open_container
            .as_ref()
            .filter(|open| open.slots.len() >= CRAFTING_TABLE_CRAFT_SLOTS);
        let grid: &[mako_protocol::v774::slot::Slot] = match table {
            Some(open) => &open.slots[1..CRAFTING_TABLE_CRAFT_SLOTS],
            None => &inventory.player_slots[PLAYER_GRID],
        };
        let storage = &inventory.player_slots[FIRST_STORAGE..PLAYER_MENU_SLOTS];
        for stack in grid.iter().chain(storage) {
            if stack.is_empty() {
                continue;
            }
            match self.counts.iter_mut().find(|(id, _)| *id == stack.item_id) {
                Some((_, count)) => *count += stack.count,
                None => self.counts.push((stack.item_id, stack.count)),
            }
        }
    }

    fn can_craft(entry: &Entry, counts: &[(i32, i32)], used: &mut [i32]) -> bool {
        used.fill(0);
        entry.needs.iter().all(|set| {
            let found = counts
                .iter()
                .zip(used.iter_mut())
                .find(|((id, count), used)| set.binary_search(id).is_ok() && **used < *count);
            match found {
                Some((_, used)) => {
                    *used += 1;
                    true
                }
                None => false,
            }
        })
    }

    fn rebuild_view(&mut self) {
        self.view.clear();
        let wanted = category_of_tab(self.tab);
        let shown = |at: usize, entry: &Entry| {
            wanted.is_none_or(|category| entry.category == category)
                && (!self.filtering || self.craftable[at])
        };
        let first = self
            .entries
            .iter()
            .enumerate()
            .filter(|&(at, entry)| shown(at, entry) && self.craftable[at])
            .map(|(at, _)| at as u32);
        let second = self
            .entries
            .iter()
            .enumerate()
            .filter(|&(at, entry)| shown(at, entry) && !self.craftable[at])
            .map(|(at, _)| at as u32);
        let ordered: Vec<u32> = first.chain(second).collect();
        self.view = ordered;
        self.page = self.page.min(self.pages() - 1);
        self.page_label.clear();
        let label = format!("{}/{}", self.page + 1, self.pages());
        self.page_label.push_str(&label);
        self.dirty = false;
    }

    /// Updates what the next draw shows: which recipes the player can craft
    /// right now, the page, and the icons.
    pub fn prepare(
        &mut self,
        inventory: &InventoryState,
        lookups: &RegistryLookups,
        items: &ItemRegistry,
        resolve: IconResolver,
    ) {
        self.button_icon = icon_named(BUTTON_ITEM, lookups, items, resolve);
        if !self.open {
            return;
        }
        self.count_items(inventory);
        self.used.clear();
        self.used.resize(self.counts.len(), 0);
        for (at, entry) in self.entries.iter().enumerate() {
            let now = Self::can_craft(entry, &self.counts, &mut self.used);
            if self.craftable[at] != now {
                self.craftable[at] = now;
                self.dirty = true;
            }
        }
        if self.dirty {
            self.rebuild_view();
        }
        for (slot, name) in self.tab_icons.iter_mut().zip(TAB_ITEMS) {
            *slot = icon_named(name, lookups, items, &mut *resolve);
        }
        let first = self.page * PAGE_SIZE;
        for (index, cell) in self.cells.iter_mut().enumerate() {
            *cell = match self.view.get(first + index) {
                Some(&at) => {
                    let entry = &self.entries[at as usize];
                    Cell {
                        icon: item_icon(
                            entry.result.0,
                            entry.result.1,
                            lookups,
                            items,
                            &mut *resolve,
                        ),
                        craftable: self.craftable[at as usize],
                    }
                }
                None => EMPTY_CELL,
            };
        }
        for (index, icon) in self.ghost_icons.iter_mut().enumerate() {
            *icon = match &self.ghost {
                Some(ghost) => ghost
                    .items
                    .get(index)
                    .copied()
                    .flatten()
                    .map_or(SlotIcon::EMPTY, |id| {
                        item_icon(id, 1, lookups, items, &mut *resolve)
                    }),
                None => SlotIcon::EMPTY,
            };
        }
    }

    fn hit(&self, point: (f32, f32), panel: (f32, f32), screen: Screen) -> Option<Hit> {
        let (bx, by) = screen.button();
        if inside(
            point,
            panel.0 + bx,
            panel.1 + by,
            BUTTON_WIDTH,
            BUTTON_HEIGHT,
        ) {
            return Some(Hit::Toggle);
        }
        if !self.open {
            return None;
        }
        let (ox, oy) = self.origin(panel);
        if !inside(point, ox, oy, BOOK_WIDTH, BOOK_HEIGHT) {
            return None;
        }
        let local = (point.0 - ox, point.1 - oy);
        for tab in 0..TAB_COUNT {
            let x = TAB_X + tab as f32 * TAB_WIDTH;
            if inside(local, x, TAB_Y, TAB_WIDTH, TAB_HEIGHT) {
                return Some(Hit::Tab(tab));
            }
        }
        for index in 0..PAGE_SIZE {
            let x = GRID_X + (index % COLUMNS) as f32 * CELL;
            let y = GRID_Y + (index / COLUMNS) as f32 * CELL;
            if inside(local, x, y, CELL, CELL) {
                return Some(Hit::Recipe(index));
            }
        }
        if inside(local, PREVIOUS_X, PAGER_Y, ARROW_WIDTH, ARROW_HEIGHT) {
            return Some(Hit::Previous);
        }
        if inside(local, NEXT_X, PAGER_Y, ARROW_WIDTH, ARROW_HEIGHT) {
            return Some(Hit::Next);
        }
        if inside(
            local,
            FILTER_X,
            FILTER_Y,
            BOOK_WIDTH - 2.0 * FILTER_X,
            FILTER_BOX,
        ) {
            return Some(Hit::Filter);
        }
        Some(Hit::Panel)
    }

    fn settings_packet(&self) -> Press {
        Press::Settings(ChangeRecipeBookSettings {
            book: BOOK_CRAFTING,
            open: self.open,
            filtering: self.filtering,
        })
    }

    /// A left click at `point` on the screen whose panel starts at `panel`.
    pub fn press(
        &mut self,
        point: (f32, f32),
        panel: (f32, f32),
        screen: Screen,
        container_id: i32,
        make_all: bool,
    ) -> Press {
        self.ghost = None;
        let Some(hit) = self.hit(point, panel, screen) else {
            return Press::Ignored;
        };
        match hit {
            Hit::Toggle => {
                self.open = !self.open;
                self.dirty = true;
                self.settings_packet()
            }
            Hit::Tab(tab) => {
                self.tab = tab;
                self.page = 0;
                self.dirty = true;
                Press::Handled
            }
            Hit::Filter => {
                self.filtering = !self.filtering;
                self.page = 0;
                self.dirty = true;
                self.settings_packet()
            }
            Hit::Previous => {
                self.page = self.page.saturating_sub(1);
                self.dirty = true;
                Press::Handled
            }
            Hit::Next => {
                self.page = (self.page + 1).min(self.pages() - 1);
                self.dirty = true;
                Press::Handled
            }
            Hit::Recipe(index) => {
                let entry = self
                    .view
                    .get(self.page * PAGE_SIZE + index)
                    .map(|&at| &self.entries[at as usize]);
                match entry {
                    Some(entry) => Press::Place(PlaceRecipe {
                        container_id,
                        recipe: entry.display_id,
                        make_all,
                    }),
                    None => Press::Handled,
                }
            }
            Hit::Panel => Press::Handled,
        }
    }

    pub fn draw(&self, ui: &mut Ui, panel: (f32, f32), screen: Screen, mouse: (f32, f32)) {
        let hover = self.hit(mouse, panel, screen);
        let (bx, by) = screen.button();
        let (x, y) = (panel.0 + bx, panel.1 + by);
        let face = if hover == Some(Hit::Toggle) || self.open {
            0x4a4a4a
        } else {
            0x2c2c2c
        };
        ui.rect(x, y, BUTTON_WIDTH, BUTTON_HEIGHT, rgba(face, 0.95), 2.0);
        ui.stroke(
            x,
            y,
            BUTTON_WIDTH,
            BUTTON_HEIGHT,
            rgba(WHITE, 0.25),
            2.0,
            1.0,
        );
        draw_stack(ui, x + 2.0, y + 1.0, self.button_icon);
        if !self.open {
            return;
        }
        let (ox, oy) = self.origin(panel);
        ui.rect(ox, oy, BOOK_WIDTH, BOOK_HEIGHT, rgba(0x0c0c0c, 0.86), 2.0);
        ui.stroke(ox, oy, BOOK_WIDTH, BOOK_HEIGHT, rgba(WHITE, 0.14), 2.0, 1.0);
        for (tab, icon) in self.tab_icons.iter().enumerate() {
            let x = ox + TAB_X + tab as f32 * TAB_WIDTH;
            let selected = tab == self.tab;
            let face = if selected { 0x4a4a4a } else { 0x232323 };
            ui.rect(
                x,
                oy + TAB_Y,
                TAB_WIDTH - 1.0,
                TAB_HEIGHT,
                rgba(face, 0.95),
                2.0,
            );
            draw_stack(ui, x + 5.0, oy + TAB_Y + 4.0, *icon);
            if hover == Some(Hit::Tab(tab)) {
                ui.rect(
                    x,
                    oy + TAB_Y,
                    TAB_WIDTH - 1.0,
                    TAB_HEIGHT,
                    rgba(WHITE, 0.2),
                    2.0,
                );
            }
        }
        if self.view.is_empty() {
            let text = "No recipes";
            let width = ui.text_width(text, TEXT_SIZE, Weight::Regular);
            let top = label_y(ui, oy + GRID_Y + 12.0);
            ui.text(
                ox + (BOOK_WIDTH - width) / 2.0,
                top,
                text,
                TEXT_SIZE,
                Weight::Regular,
                rgb(0xa0a0a0),
            );
        }
        for (index, cell) in self.cells.iter().enumerate() {
            if cell.icon.is_empty() {
                continue;
            }
            let x = ox + GRID_X + (index % COLUMNS) as f32 * CELL;
            let y = oy + GRID_Y + (index / COLUMNS) as f32 * CELL;
            let face = if cell.craftable { 0x2a2a2a } else { 0x3b1f1f };
            ui.rect(x, y, CELL - 1.0, CELL - 1.0, rgba(face, 0.95), 1.0);
            draw_stack(ui, x + 4.0, y + 4.0, cell.icon);
            if hover == Some(Hit::Recipe(index)) {
                ui.rect(x, y, CELL - 1.0, CELL - 1.0, rgba(WHITE, 0.3), 1.0);
            }
        }
        for (x, glyph, target) in [(PREVIOUS_X, "<", Hit::Previous), (NEXT_X, ">", Hit::Next)] {
            let alpha = if hover == Some(target) { 0.95 } else { 0.7 };
            ui.rect(
                ox + x,
                oy + PAGER_Y,
                ARROW_WIDTH,
                ARROW_HEIGHT,
                rgba(0x3a3a3a, alpha),
                2.0,
            );
            let width = ui.text_width(glyph, TEXT_SIZE, Weight::Regular);
            let top = label_y(ui, oy + PAGER_Y + ARROW_HEIGHT / 2.0);
            ui.text(
                ox + x + (ARROW_WIDTH - width) / 2.0,
                top,
                glyph,
                TEXT_SIZE,
                Weight::Regular,
                rgb(WHITE),
            );
        }
        let width = ui.text_width(&self.page_label, TEXT_SIZE, Weight::Regular);
        let top = label_y(ui, oy + PAGER_Y + ARROW_HEIGHT / 2.0);
        ui.text(
            ox + (BOOK_WIDTH - width) / 2.0,
            top,
            &self.page_label,
            TEXT_SIZE,
            Weight::Regular,
            rgb(WHITE),
        );
        let (fx, fy) = (ox + FILTER_X, oy + FILTER_Y);
        ui.rect(fx, fy, FILTER_BOX, FILTER_BOX, rgba(0x1e1e1e, 0.95), 1.0);
        ui.stroke(fx, fy, FILTER_BOX, FILTER_BOX, rgba(WHITE, 0.4), 1.0, 1.0);
        if self.filtering {
            ui.rect(
                fx + 2.0,
                fy + 2.0,
                FILTER_BOX - 4.0,
                FILTER_BOX - 4.0,
                rgb(0x6fd36f),
                0.0,
            );
        }
        let top = label_y(ui, fy + FILTER_BOX / 2.0);
        ui.text(
            fx + FILTER_BOX + 4.0,
            top,
            "Craftable only",
            TEXT_SIZE,
            Weight::Regular,
            rgb(if hover == Some(Hit::Filter) {
                WHITE
            } else {
                0xc8c8c8
            }),
        );
    }

    /// The faint items of the recipe the server could not place, over the
    /// empty grid.
    pub fn draw_ghost(&self, ui: &mut Ui, panel: (f32, f32), screen: Screen) {
        let Some(ghost) = &self.ghost else {
            return;
        };
        let width = screen.grid_width();
        for (index, icon) in self.ghost_icons.iter().enumerate().take(ghost.items.len()) {
            if icon.is_empty() {
                continue;
            }
            let cell = if ghost.shapeless {
                index
            } else {
                (index / ghost.width) * width + index % ghost.width
            };
            let slot = 1 + cell;
            let at = match screen {
                Screen::Table => table_slot_rect(panel, slot),
                Screen::Inventory => inventory_slot_rect(panel, slot),
            };
            let Some((x, y)) = at else {
                continue;
            };
            match icon.slot {
                Some(slot) => ui.icon(x + 1.0, y + 1.0, ICON, ICON, slot, rgba(WHITE, 0.5)),
                None => ui.rect(x + 1.0, y + 1.0, ICON, ICON, rgba(icon.rgb, 0.5), 0.0),
            }
        }
    }
}

fn icon_named(
    name: &str,
    lookups: &RegistryLookups,
    items: &ItemRegistry,
    resolve: IconResolver,
) -> SlotIcon {
    match items.index(name) {
        Some(id) => item_icon(i32::from(id), 1, lookups, items, resolve),
        None => SlotIcon::EMPTY,
    }
}

#[cfg(test)]
mod tests {
    use mako_protocol::v774::recipe_book::{BookSetting, RecipeBookEntry};
    use mako_protocol::v774::slot::Slot;

    use super::*;

    const PANEL: (f32, f32) = (200.0, 40.0);

    fn stack(item_id: i32, count: i32) -> Slot {
        Slot {
            count,
            item_id,
            ..Slot::empty()
        }
    }

    fn entry(display_id: i32, category: i32, result: i32, needs: &[&[i32]]) -> RecipeBookEntry {
        RecipeBookEntry {
            display_id,
            display: RecipeDisplay::Shapeless {
                ingredients: Vec::new(),
                result: SlotDisplay::ItemStack(stack(result, 1)),
                station: SlotDisplay::Empty,
            },
            group: None,
            category,
            requirements: Some(
                needs
                    .iter()
                    .map(|set| HolderSet::Ids(set.to_vec()))
                    .collect(),
            ),
            flags: 0,
        }
    }

    fn book_with(entries: Vec<RecipeBookEntry>) -> RecipeBookUi {
        let mut book = RecipeBookUi::new();
        book.add(
            &RecipeBookAdd {
                entries,
                replace: true,
            },
            &RegistryLookups::empty(),
        );
        book.settings(&RecipeBookSettings {
            books: [
                BookSetting {
                    open: true,
                    filtering: false,
                },
                BookSetting::default(),
                BookSetting::default(),
                BookSetting::default(),
            ],
        });
        book
    }

    fn prepare(book: &mut RecipeBookUi, inventory: &InventoryState) {
        book.prepare(
            inventory,
            &RegistryLookups::empty(),
            &ItemRegistry::empty(),
            &mut |_| None,
        );
    }

    fn with_items(stacks: &[(usize, Slot)]) -> InventoryState {
        let mut inventory = InventoryState::default();
        for (slot, item) in stacks {
            inventory.player_slots[*slot] = item.clone();
        }
        inventory
    }

    fn visible(book: &RecipeBookUi) -> Vec<i32> {
        book.view
            .iter()
            .map(|&at| book.entries[at as usize].display_id)
            .collect()
    }

    #[test]
    fn only_crafting_recipes_with_a_shown_result_are_kept_and_adds_merge() {
        let furnace = RecipeBookEntry {
            display: RecipeDisplay::Stonecutter {
                ingredient: SlotDisplay::Empty,
                result: SlotDisplay::Item(1),
                station: SlotDisplay::Empty,
            },
            ..entry(7, CATEGORY_CRAFTING_MISC, 1, &[])
        };
        let mut book = book_with(vec![
            entry(1, CATEGORY_CRAFTING_MISC, 10, &[]),
            furnace,
            entry(2, 6, 11, &[]),
            RecipeBookEntry {
                display: RecipeDisplay::Shapeless {
                    ingredients: Vec::new(),
                    result: SlotDisplay::Empty,
                    station: SlotDisplay::Empty,
                },
                ..entry(3, CATEGORY_CRAFTING_MISC, 1, &[])
            },
        ]);
        assert_eq!(book.entries.len(), 1);
        book.add(
            &RecipeBookAdd {
                entries: vec![
                    entry(1, CATEGORY_CRAFTING_MISC, 12, &[]),
                    entry(4, CATEGORY_CRAFTING_BUILDING, 13, &[]),
                ],
                replace: false,
            },
            &RegistryLookups::empty(),
        );
        assert_eq!(book.entries.len(), 2);
        assert_eq!(book.entries[0].result, (12, 1), "the same id is replaced");
        book.remove(&[1]);
        assert_eq!(book.entries.len(), 1);
        assert_eq!(book.entries[0].display_id, 4);
    }

    #[test]
    fn craftable_recipes_count_the_grid_and_storage_and_come_first() {
        let mut book = book_with(vec![
            entry(1, CATEGORY_CRAFTING_MISC, 10, &[&[5], &[5]]),
            entry(2, CATEGORY_CRAFTING_MISC, 11, &[&[6]]),
        ]);
        let inventory = with_items(&[(36, stack(6, 1)), (1, stack(5, 1)), (10, stack(5, 1))]);
        prepare(&mut book, &inventory);
        assert_eq!(visible(&book), vec![1, 2], "both craftable, load order");
        let poor = with_items(&[(36, stack(6, 1)), (10, stack(5, 1))]);
        prepare(&mut book, &poor);
        assert_eq!(visible(&book), vec![2, 1], "craftable first");
        assert!(book.cells[0].craftable && !book.cells[1].craftable);
        let armor_only = with_items(&[(6, stack(5, 5))]);
        prepare(&mut book, &armor_only);
        assert!(
            book.craftable.iter().all(|&c| !c),
            "armor slots do not count"
        );
    }

    #[test]
    fn a_broad_ingredient_does_not_steal_what_a_narrow_one_needs() {
        let mut book = book_with(vec![entry(1, CATEGORY_CRAFTING_MISC, 10, &[&[5, 6], &[6]])]);
        prepare(
            &mut book,
            &with_items(&[(36, stack(5, 1)), (37, stack(6, 1))]),
        );
        assert!(book.craftable[0]);
        prepare(&mut book, &with_items(&[(36, stack(6, 1))]));
        assert!(!book.craftable[0]);
    }

    #[test]
    fn the_table_counts_its_own_grid() {
        let mut book = book_with(vec![entry(1, CATEGORY_CRAFTING_MISC, 10, &[&[5]])]);
        let mut inventory = InventoryState::default();
        let mut slots = vec![Slot::empty(); 46];
        slots[4] = stack(5, 1);
        inventory.open_container = Some(mako_world_v774::inventory::OpenContainer {
            id: 3,
            kind: mako_world_v774::inventory::MENU_CRAFTING,
            title: mako_protocol::v774::nbt::Nbt::String("Crafting".into()),
            state_id: 0,
            slots,
            properties: Default::default(),
        });
        prepare(&mut book, &inventory);
        assert!(book.craftable[0]);
    }

    #[test]
    fn tabs_and_the_craftable_filter_narrow_the_list() {
        let mut book = book_with(vec![
            entry(1, CATEGORY_CRAFTING_BUILDING, 10, &[&[5]]),
            entry(2, CATEGORY_CRAFTING_REDSTONE, 11, &[&[5]]),
            entry(3, CATEGORY_CRAFTING_BUILDING, 12, &[&[9]]),
        ]);
        let inventory = with_items(&[(36, stack(5, 1))]);
        prepare(&mut book, &inventory);
        assert_eq!(visible(&book), vec![1, 2, 3]);
        book.tab = 1;
        book.dirty = true;
        prepare(&mut book, &inventory);
        assert_eq!(visible(&book), vec![1, 3]);
        book.filtering = true;
        book.dirty = true;
        prepare(&mut book, &inventory);
        assert_eq!(visible(&book), vec![1]);
        book.tab = 4;
        book.dirty = true;
        prepare(&mut book, &inventory);
        assert!(visible(&book).is_empty());
    }

    #[test]
    fn pages_hold_twenty_recipes() {
        let entries = (0..45)
            .map(|id| entry(id, CATEGORY_CRAFTING_MISC, 10 + id, &[]))
            .collect();
        let mut book = book_with(entries);
        let inventory = InventoryState::default();
        prepare(&mut book, &inventory);
        assert_eq!(book.pages(), 3);
        assert_eq!(book.page_label, "1/3");
        let next = (
            PANEL.0 - BOOK_GAP - BOOK_WIDTH + NEXT_X + 2.0,
            PANEL.1 + PAGER_Y + 2.0,
        );
        for _ in 0..5 {
            book.press(next, PANEL, Screen::Inventory, 0, false);
            prepare(&mut book, &inventory);
        }
        assert_eq!(book.page, 2);
        assert_eq!(book.page_label, "3/3");
        assert_eq!(book.cells.iter().filter(|c| !c.icon.is_empty()).count(), 5);
    }

    fn book_point(x: f32, y: f32) -> (f32, f32) {
        (PANEL.0 - BOOK_GAP - BOOK_WIDTH + x, PANEL.1 + y)
    }

    #[test]
    fn clicking_a_recipe_sends_the_place_packet_with_the_container_and_shift() {
        let mut book = book_with(vec![
            entry(40, CATEGORY_CRAFTING_MISC, 10, &[]),
            entry(41, CATEGORY_CRAFTING_MISC, 11, &[]),
        ]);
        prepare(&mut book, &InventoryState::default());
        let second = book_point(GRID_X + CELL + 3.0, GRID_Y + 3.0);
        assert_eq!(
            book.press(second, PANEL, Screen::Table, 5, true),
            Press::Place(PlaceRecipe {
                container_id: 5,
                recipe: 41,
                make_all: true
            })
        );
        let empty = book_point(GRID_X + 4.0 * CELL + 3.0, GRID_Y + 3.0 * CELL + 3.0);
        assert_eq!(
            book.press(empty, PANEL, Screen::Table, 5, false),
            Press::Handled
        );
    }

    #[test]
    fn the_toggle_and_the_filter_send_the_book_settings() {
        let mut book = RecipeBookUi::new();
        let (bx, by) = Screen::Inventory.button();
        let toggle = (PANEL.0 + bx + 2.0, PANEL.1 + by + 2.0);
        assert_eq!(book.shift(), 0.0);
        let opened = book.press(toggle, PANEL, Screen::Inventory, 0, false);
        assert_eq!(
            opened,
            Press::Settings(ChangeRecipeBookSettings {
                book: BOOK_CRAFTING,
                open: true,
                filtering: false
            })
        );
        assert_eq!(book.shift(), SHIFT);
        let filter = book_point(FILTER_X + 2.0, FILTER_Y + 2.0);
        assert_eq!(
            book.press(filter, PANEL, Screen::Inventory, 0, false),
            Press::Settings(ChangeRecipeBookSettings {
                book: BOOK_CRAFTING,
                open: true,
                filtering: true
            })
        );
        let closed = book.press(toggle, PANEL, Screen::Inventory, 0, false);
        assert!(matches!(closed, Press::Settings(s) if !s.open));
        assert_eq!(book.shift(), 0.0);
    }

    #[test]
    fn clicks_outside_the_book_are_left_to_the_screen() {
        let mut book = book_with(vec![entry(1, CATEGORY_CRAFTING_MISC, 10, &[])]);
        assert_eq!(
            book.press(
                (PANEL.0 + 20.0, PANEL.1 + 100.0),
                PANEL,
                Screen::Inventory,
                0,
                false
            ),
            Press::Ignored
        );
        let closed = RecipeBookUi::new();
        let mut closed = closed;
        assert_eq!(
            closed.press(
                book_point(GRID_X + 3.0, GRID_Y + 3.0),
                PANEL,
                Screen::Inventory,
                0,
                false
            ),
            Press::Ignored,
            "a closed book has no panel to click"
        );
    }

    #[test]
    fn a_ghost_recipe_keeps_the_first_item_of_each_ingredient_and_any_click_clears_it() {
        let mut book = book_with(Vec::new());
        book.set_ghost(
            &PlaceGhostRecipe {
                container_id: 0,
                display: RecipeDisplay::Shaped {
                    width: 2,
                    height: 1,
                    ingredients: vec![
                        SlotDisplay::Composite(vec![SlotDisplay::Empty, SlotDisplay::Item(8)]),
                        SlotDisplay::Item(9),
                    ],
                    result: SlotDisplay::Item(1),
                    station: SlotDisplay::Empty,
                },
            },
            &RegistryLookups::empty(),
        );
        let ghost = book.ghost.as_ref().unwrap();
        assert_eq!(
            (ghost.width, ghost.items.clone()),
            (2, vec![Some(8), Some(9)])
        );
        book.press((0.0, 0.0), PANEL, Screen::Inventory, 0, false);
        assert!(book.ghost.is_none());
    }
}
