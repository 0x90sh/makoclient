//! The recipe book of the 1.21.11 crafting screens, laid out like the real
//! client: the book panel left of the screen, category tabs on its left edge,
//! a search box, the craftable filter, a 5 x 4 page of recipes and the page
//! arrows. The panel texture and every sprite come from the player's jar. The
//! book sits left of the inventory or crafting table screen; opening it moves
//! that screen to the right.

use std::collections::HashMap;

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
use winit::keyboard::KeyCode;

use crate::v774_containers::{Background, ContainerTextures, Sprite, draw_item, item_label};
use crate::v774_crafting::table_slot_rect;
use crate::v774_hud::{
    IconResolver, SlotIcon, inventory_origin, inventory_slot_rect, item_icon, layout_width,
};

const BOOK_WIDTH: f32 = 147.0;
const BOOK_HEIGHT: f32 = 166.0;
const BOOK_OFFSET: i32 = 86;
const NARROW_WIDTH: i32 = 379;
const PANEL_HEIGHT: i32 = 166;
const TAB_COUNT: usize = 5;
const TAB_X: f32 = -30.0;
const TAB_Y: f32 = 3.0;
const TAB_WIDTH: f32 = 35.0;
const TAB_HEIGHT: f32 = 27.0;
const TAB_SELECTED_SHIFT: f32 = 2.0;
const SEARCH_X: f32 = 25.0;
const SEARCH_Y: f32 = 13.0;
const SEARCH_WIDTH: f32 = 81.0;
const SEARCH_HEIGHT: f32 = 14.0;
const FILTER_X: f32 = 110.0;
const FILTER_Y: f32 = 12.0;
const FILTER_WIDTH: f32 = 26.0;
const FILTER_HEIGHT: f32 = 16.0;
const GRID_X: f32 = 11.0;
const GRID_Y: f32 = 31.0;
const CELL: f32 = 25.0;
const COLUMNS: usize = 5;
const ROWS: usize = 4;
const PAGE_SIZE: usize = COLUMNS * ROWS;
const PAGE_BUTTON_Y: f32 = 137.0;
const FORWARD_X: f32 = 93.0;
const BACKWARD_X: f32 = 38.0;
const PAGE_BUTTON_WIDTH: f32 = 12.0;
const PAGE_BUTTON_HEIGHT: f32 = 17.0;
const PAGE_LABEL_CENTER: f32 = 73.0;
const PAGE_LABEL_Y: f32 = 145.0;
const BUTTON_WIDTH: f32 = 20.0;
const BUTTON_HEIGHT: f32 = 18.0;
const INVENTORY_BUTTON: (f32, f32) = (104.0, 61.0);
const TABLE_BUTTON: (f32, f32) = (5.0, 34.0);
const ICON: f32 = 16.0;
const TEXT_SIZE: f32 = 10.0;
const WHITE: u32 = 0xffffff;
const HINT: u32 = 0x909090;
const SEARCH_BORDER: u32 = 0xa0a0a0;
const MAX_SEARCH_CHARS: usize = 50;
const GRID_PLAYER: usize = 2;
const GRID_TABLE: usize = 3;
const FIRST_STORAGE: usize = 9;
const PLAYER_GRID: std::ops::Range<usize> = 1..5;
const BOOK_SHEET_ORIGIN: f32 = 1.0;
/// Tab icons: the first item, and a second one for tabs that show two.
const TAB_ITEMS: [(&str, Option<&str>); TAB_COUNT] = [
    ("minecraft:compass", None),
    ("minecraft:iron_axe", Some("minecraft:golden_sword")),
    ("minecraft:bricks", None),
    ("minecraft:lava_bucket", Some("minecraft:apple")),
    ("minecraft:redstone", None),
];
const TAB_CATEGORIES: [Option<i32>; TAB_COUNT] = [
    None,
    Some(CATEGORY_CRAFTING_EQUIPMENT),
    Some(CATEGORY_CRAFTING_BUILDING),
    Some(CATEGORY_CRAFTING_MISC),
    Some(CATEGORY_CRAFTING_REDSTONE),
];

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
    Backward,
    Forward,
    Filter,
    Search,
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
    search: String,
    focused: bool,
    names: Vec<String>,
    dirty: bool,
    counts: Vec<(i32, i32)>,
    used: Vec<i32>,
    cells: [Cell; PAGE_SIZE],
    tab_icons: [[SlotIcon; 2]; TAB_COUNT],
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

fn inside(point: (f32, f32), x: f32, y: f32, w: f32, h: f32) -> bool {
    (x..x + w).contains(&point.0) && (y..y + h).contains(&point.1)
}

/// The book's top-left corner for a screen of `size` (vanilla integer maths).
fn book_origin(size: (f32, f32)) -> (f32, f32) {
    let (width, height) = (size.0.ceil() as i32, size.1.ceil() as i32);
    let offset = if width < NARROW_WIDTH { 0 } else { BOOK_OFFSET };
    (
        ((width - BOOK_WIDTH as i32) / 2 - offset) as f32,
        ((height - PANEL_HEIGHT) / 2) as f32,
    )
}

fn sprite_or_fill(
    ui: &mut Ui,
    textures: &ContainerTextures,
    sprite: Sprite,
    (x, y): (f32, f32),
    (w, h): (f32, f32),
    fallback: u32,
) {
    match textures.sprite(sprite) {
        Some(src) => ui.sprite(x, y, w, h, src, rgb(WHITE)),
        None => ui.rect(x, y, w, h, rgb(fallback), 0.0),
    }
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
            search: String::new(),
            focused: false,
            names: Vec::new(),
            dirty: true,
            counts: Vec::new(),
            used: Vec::new(),
            cells: [EMPTY_CELL; PAGE_SIZE],
            tab_icons: [[SlotIcon::EMPTY; 2]; TAB_COUNT],
            page_label: String::new(),
            ghost: None,
            ghost_icons: [SlotIcon::EMPTY; GRID_TABLE * GRID_TABLE],
        }
    }

    /// Whether key presses go to the search box.
    pub fn typing(&self) -> bool {
        self.open && self.focused
    }

    /// A crafting screen opened: an open book starts with the search box
    /// ready for typing, like the real client.
    pub fn screen_opened(&mut self) {
        self.focused = self.open;
        self.ghost = None;
    }

    /// The width the screen lays itself out in: wider while the book is open.
    pub fn layout(&self, width: f32) -> f32 {
        layout_width(width, self.open)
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
        self.entries_changed();
    }

    pub fn remove(&mut self, display_ids: &[i32]) {
        self.entries
            .retain(|entry| !display_ids.contains(&entry.display_id));
        self.entries_changed();
    }

    fn entries_changed(&mut self) {
        self.craftable.clear();
        self.craftable.resize(self.entries.len(), false);
        self.names.clear();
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

    fn rebuild_view(
        &mut self,
        lookups: &RegistryLookups,
        items: &ItemRegistry,
        language: &HashMap<String, String>,
    ) {
        let query = self.search.trim().to_lowercase();
        if !query.is_empty() && self.names.len() != self.entries.len() {
            self.names = self
                .entries
                .iter()
                .map(|entry| item_label(entry.result.0, lookups, items, language).to_lowercase())
                .collect();
        }
        self.view.clear();
        let wanted = TAB_CATEGORIES[self.tab];
        for (at, entry) in self.entries.iter().enumerate() {
            let shown = wanted.is_none_or(|category| entry.category == category)
                && (!self.filtering || self.craftable[at])
                && (query.is_empty() || self.names[at].contains(&query));
            if shown {
                self.view.push(at as u32);
            }
        }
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
        language: &HashMap<String, String>,
        resolve: IconResolver,
    ) {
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
            self.rebuild_view(lookups, items, language);
        }
        for (icons, (first, second)) in self.tab_icons.iter_mut().zip(TAB_ITEMS) {
            icons[0] = icon_named(first, lookups, items, &mut *resolve);
            icons[1] = second.map_or(SlotIcon::EMPTY, |name| {
                icon_named(name, lookups, items, &mut *resolve)
            });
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

    fn panel(&self, size: (f32, f32)) -> (f32, f32) {
        inventory_origin(self.layout(size.0), size.1)
    }

    fn tab_rect(&self, book: (f32, f32), tab: usize) -> (f32, f32) {
        let shift = if tab == self.tab {
            TAB_SELECTED_SHIFT
        } else {
            0.0
        };
        (
            book.0 + TAB_X - shift,
            book.1 + TAB_Y + tab as f32 * TAB_HEIGHT,
        )
    }

    fn hit(&self, point: (f32, f32), size: (f32, f32), screen: Screen) -> Option<Hit> {
        let panel = self.panel(size);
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
        let book = book_origin(size);
        for tab in 0..TAB_COUNT {
            let (x, y) = self.tab_rect(book, tab);
            if inside(point, x, y, TAB_WIDTH, TAB_HEIGHT) {
                return Some(Hit::Tab(tab));
            }
        }
        if !inside(point, book.0, book.1, BOOK_WIDTH, BOOK_HEIGHT) {
            return None;
        }
        let local = (point.0 - book.0, point.1 - book.1);
        if inside(local, SEARCH_X, SEARCH_Y, SEARCH_WIDTH, SEARCH_HEIGHT) {
            return Some(Hit::Search);
        }
        if inside(local, FILTER_X, FILTER_Y, FILTER_WIDTH, FILTER_HEIGHT) {
            return Some(Hit::Filter);
        }
        for index in 0..PAGE_SIZE {
            let x = GRID_X + (index % COLUMNS) as f32 * CELL;
            let y = GRID_Y + (index / COLUMNS) as f32 * CELL;
            if inside(local, x, y, CELL, CELL) {
                return Some(Hit::Recipe(index));
            }
        }
        if self.page > 0
            && inside(
                local,
                BACKWARD_X,
                PAGE_BUTTON_Y,
                PAGE_BUTTON_WIDTH,
                PAGE_BUTTON_HEIGHT,
            )
        {
            return Some(Hit::Backward);
        }
        if self.page + 1 < self.pages()
            && inside(
                local,
                FORWARD_X,
                PAGE_BUTTON_Y,
                PAGE_BUTTON_WIDTH,
                PAGE_BUTTON_HEIGHT,
            )
        {
            return Some(Hit::Forward);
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

    /// A left click at `point` on a screen of `size`.
    pub fn press(
        &mut self,
        point: (f32, f32),
        size: (f32, f32),
        screen: Screen,
        container_id: i32,
        make_all: bool,
    ) -> Press {
        self.ghost = None;
        let hit = self.hit(point, size, screen);
        self.focused = self.open && hit == Some(Hit::Search);
        let Some(hit) = hit else {
            return Press::Ignored;
        };
        match hit {
            Hit::Toggle => {
                self.open = !self.open;
                self.focused = self.open;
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
            Hit::Backward => {
                self.page = self.page.saturating_sub(1);
                self.dirty = true;
                Press::Handled
            }
            Hit::Forward => {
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
            Hit::Search | Hit::Panel => Press::Handled,
        }
    }

    /// A key press while the search box has the focus. True when the box took it.
    pub fn key(&mut self, code: KeyCode, text: Option<&str>) -> bool {
        if !self.typing() {
            return false;
        }
        let before = self.search.len();
        match code {
            KeyCode::Backspace => {
                self.search.pop();
            }
            KeyCode::Enter | KeyCode::NumpadEnter => self.focused = false,
            KeyCode::Escape => return false,
            _ => {
                for ch in text.unwrap_or("").chars().filter(|c| !c.is_control()) {
                    if self.search.chars().count() < MAX_SEARCH_CHARS {
                        self.search.push(ch);
                    }
                }
            }
        }
        if self.search.len() != before {
            self.page = 0;
            self.dirty = true;
        }
        true
    }

    /// The book button, over the crafting screen.
    pub fn draw_button(
        &self,
        ui: &mut Ui,
        textures: &ContainerTextures,
        screen: Screen,
        mouse: (f32, f32),
    ) {
        let size = ui.size();
        let panel = self.panel(size);
        let (bx, by) = screen.button();
        let button = if self.hit(mouse, size, screen) == Some(Hit::Toggle) {
            Sprite::BookButtonHighlighted
        } else {
            Sprite::BookButton
        };
        sprite_or_fill(
            ui,
            textures,
            button,
            (panel.0 + bx, panel.1 + by),
            (BUTTON_WIDTH, BUTTON_HEIGHT),
            0x4a4a4a,
        );
    }

    /// The panel with everything on it, when the book is open.
    pub fn draw(
        &self,
        ui: &mut Ui,
        textures: &ContainerTextures,
        screen: Screen,
        mouse: (f32, f32),
    ) {
        if !self.open {
            return;
        }
        let size = ui.size();
        let hover = self.hit(mouse, size, screen);
        let book = book_origin(size);
        match textures.sheet(Background::RecipeBook) {
            Some([u, v, _, _]) => ui.sprite(
                book.0,
                book.1,
                BOOK_WIDTH,
                BOOK_HEIGHT,
                [
                    u + BOOK_SHEET_ORIGIN,
                    v + BOOK_SHEET_ORIGIN,
                    BOOK_WIDTH,
                    BOOK_HEIGHT,
                ],
                rgb(WHITE),
            ),
            None => ui.rect(book.0, book.1, BOOK_WIDTH, BOOK_HEIGHT, rgb(0x373737), 0.0),
        }
        for tab in 0..TAB_COUNT {
            let (x, y) = self.tab_rect(book, tab);
            let sprite = if tab == self.tab {
                Sprite::BookTabSelected
            } else {
                Sprite::BookTab
            };
            sprite_or_fill(
                ui,
                textures,
                sprite,
                (x, y),
                (TAB_WIDTH, TAB_HEIGHT),
                0x6b6b6b,
            );
            let [first, second] = self.tab_icons[tab];
            let shift = if tab == self.tab {
                -TAB_SELECTED_SHIFT
            } else {
                0.0
            };
            let base = book.0 + TAB_X + shift;
            if second.is_empty() {
                draw_item(ui, base + 9.0, y + 5.0, first);
            } else {
                draw_item(ui, base + 3.0, y + 5.0, first);
                draw_item(ui, base + 14.0, y + 5.0, second);
            }
        }
        self.draw_search(ui, book);
        let filter = match (self.filtering, hover == Some(Hit::Filter)) {
            (true, false) => Sprite::BookFilterOn,
            (true, true) => Sprite::BookFilterOnHighlighted,
            (false, false) => Sprite::BookFilterOff,
            (false, true) => Sprite::BookFilterOffHighlighted,
        };
        sprite_or_fill(
            ui,
            textures,
            filter,
            (book.0 + FILTER_X, book.1 + FILTER_Y),
            (FILTER_WIDTH, FILTER_HEIGHT),
            0x4a4a4a,
        );
        for (index, cell) in self.cells.iter().enumerate() {
            if cell.icon.is_empty() {
                continue;
            }
            let x = book.0 + GRID_X + (index % COLUMNS) as f32 * CELL;
            let y = book.1 + GRID_Y + (index / COLUMNS) as f32 * CELL;
            let sprite = if cell.craftable {
                Sprite::BookSlotCraftable
            } else {
                Sprite::BookSlotUncraftable
            };
            sprite_or_fill(ui, textures, sprite, (x, y), (CELL, CELL), 0x8b8b8b);
            draw_item(ui, x + 4.0, y + 4.0, cell.icon);
        }
        for (shown, x, normal, lit, target) in [
            (
                self.page > 0,
                BACKWARD_X,
                Sprite::BookBackward,
                Sprite::BookBackwardHighlighted,
                Hit::Backward,
            ),
            (
                self.page + 1 < self.pages(),
                FORWARD_X,
                Sprite::BookForward,
                Sprite::BookForwardHighlighted,
                Hit::Forward,
            ),
        ] {
            if shown {
                let sprite = if hover == Some(target) { lit } else { normal };
                sprite_or_fill(
                    ui,
                    textures,
                    sprite,
                    (book.0 + x, book.1 + PAGE_BUTTON_Y),
                    (PAGE_BUTTON_WIDTH, PAGE_BUTTON_HEIGHT),
                    0xa0a0a0,
                );
            }
        }
        if self.pages() > 1 {
            let width = ui.text_width(&self.page_label, TEXT_SIZE, Weight::Regular);
            let top = book.1 + PAGE_LABEL_Y - ui.cap_middle(0.0, TEXT_SIZE, Weight::Regular);
            let left = book.0 + PAGE_LABEL_CENTER - width / 2.0;
            ui.text(
                left + 1.0,
                top + 1.0,
                &self.page_label,
                TEXT_SIZE,
                Weight::Regular,
                rgb(0x3f3f3f),
            );
            ui.text(
                left,
                top,
                &self.page_label,
                TEXT_SIZE,
                Weight::Regular,
                rgb(WHITE),
            );
        }
    }

    fn draw_search(&self, ui: &mut Ui, book: (f32, f32)) {
        let (x, y) = (book.0 + SEARCH_X, book.1 + SEARCH_Y);
        let border = if self.typing() { WHITE } else { SEARCH_BORDER };
        ui.rect(x, y, SEARCH_WIDTH, SEARCH_HEIGHT, rgb(border), 0.0);
        ui.rect(
            x + 1.0,
            y + 1.0,
            SEARCH_WIDTH - 2.0,
            SEARCH_HEIGHT - 2.0,
            rgb(0x000000),
            0.0,
        );
        let top = y + SEARCH_HEIGHT / 2.0 - ui.cap_middle(0.0, TEXT_SIZE, Weight::Regular);
        if self.search.is_empty() {
            ui.text(
                x + 4.0,
                top,
                "Search...",
                TEXT_SIZE,
                Weight::Regular,
                rgb(HINT),
            );
            if self.typing() {
                ui.rect(x + 4.0, y + 3.0, 5.0, 1.0, rgb(0xe0e0e0), 0.0);
                ui.rect(
                    x + 4.0,
                    y + SEARCH_HEIGHT - 4.0,
                    5.0,
                    1.0,
                    rgb(0xe0e0e0),
                    0.0,
                );
            }
            return;
        }
        ui.text(
            x + 4.0,
            top,
            &self.search,
            TEXT_SIZE,
            Weight::Regular,
            rgb(0xe0e0e0),
        );
        if self.typing() {
            let width = ui.text_width(&self.search, TEXT_SIZE, Weight::Regular);
            ui.rect(x + 4.0 + width, y + 3.0, 5.0, 1.0, rgb(0xe0e0e0), 0.0);
            ui.rect(
                x + 4.0 + width,
                y + SEARCH_HEIGHT - 4.0,
                5.0,
                1.0,
                rgb(0xe0e0e0),
                0.0,
            );
        }
    }

    /// The faint items of the recipe the server could not place, over the
    /// empty grid.
    pub fn draw_ghost(&self, ui: &mut Ui, screen: Screen) {
        let Some(ghost) = &self.ghost else {
            return;
        };
        let panel = self.panel(ui.size());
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

    const SIZE: (f32, f32) = (640.0, 360.0);
    const BOOK: (f32, f32) = (160.0, 97.0);
    const CLOSED_PANEL: (f32, f32) = (232.0, 97.0);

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
            &HashMap::new(),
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
    fn craftable_recipes_count_the_grid_and_storage() {
        let mut book = book_with(vec![
            entry(1, CATEGORY_CRAFTING_MISC, 10, &[&[5], &[5]]),
            entry(2, CATEGORY_CRAFTING_MISC, 11, &[&[6]]),
        ]);
        let inventory = with_items(&[(36, stack(6, 1)), (1, stack(5, 1)), (10, stack(5, 1))]);
        prepare(&mut book, &inventory);
        assert_eq!(visible(&book), vec![1, 2]);
        let poor = with_items(&[(36, stack(6, 1)), (10, stack(5, 1))]);
        prepare(&mut book, &poor);
        assert_eq!(visible(&book), vec![1, 2], "the server's order is kept");
        assert!(!book.cells[0].craftable && book.cells[1].craftable);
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
        book.tab = 2;
        book.dirty = true;
        prepare(&mut book, &inventory);
        assert_eq!(visible(&book), vec![1, 3]);
        book.filtering = true;
        book.dirty = true;
        prepare(&mut book, &inventory);
        assert_eq!(visible(&book), vec![1]);
        book.tab = 3;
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
        let next = book_point(FORWARD_X + 2.0, PAGE_BUTTON_Y + 2.0);
        for _ in 0..5 {
            book.press(next, SIZE, Screen::Inventory, 0, false);
            prepare(&mut book, &inventory);
        }
        assert_eq!(book.page, 2);
        assert_eq!(book.page_label, "3/3");
        assert_eq!(book.cells.iter().filter(|c| !c.icon.is_empty()).count(), 5);
    }

    fn book_point(x: f32, y: f32) -> (f32, f32) {
        (BOOK.0 + x, BOOK.1 + y)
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
            book.press(second, SIZE, Screen::Table, 5, true),
            Press::Place(PlaceRecipe {
                container_id: 5,
                recipe: 41,
                make_all: true
            })
        );
        let empty = book_point(GRID_X + 4.0 * CELL + 3.0, GRID_Y + 3.0 * CELL + 3.0);
        assert_eq!(
            book.press(empty, SIZE, Screen::Table, 5, false),
            Press::Handled
        );
    }

    #[test]
    fn the_toggle_and_the_filter_send_the_book_settings() {
        let mut book = RecipeBookUi::new();
        let (bx, by) = Screen::Inventory.button();
        let toggle = (CLOSED_PANEL.0 + bx + 2.0, CLOSED_PANEL.1 + by + 2.0);
        assert_eq!(book.layout(SIZE.0), 640.0);
        let opened = book.press(toggle, SIZE, Screen::Inventory, 0, false);
        assert_eq!(
            opened,
            Press::Settings(ChangeRecipeBookSettings {
                book: BOOK_CRAFTING,
                open: true,
                filtering: false
            })
        );
        assert_eq!(book.layout(SIZE.0), 2.0 * 309.0 + 176.0);
        let filter = book_point(FILTER_X + 2.0, FILTER_Y + 2.0);
        assert_eq!(
            book.press(filter, SIZE, Screen::Inventory, 0, false),
            Press::Settings(ChangeRecipeBookSettings {
                book: BOOK_CRAFTING,
                open: true,
                filtering: true
            })
        );
        let toggle = (309.0 + bx + 2.0, 97.0 + by + 2.0);
        let closed = book.press(toggle, SIZE, Screen::Inventory, 0, false);
        assert!(matches!(closed, Press::Settings(s) if !s.open));
        assert_eq!(book.layout(SIZE.0), 640.0);
    }

    #[test]
    fn clicks_outside_the_book_are_left_to_the_screen() {
        let mut book = book_with(vec![entry(1, CATEGORY_CRAFTING_MISC, 10, &[])]);
        assert_eq!(
            book.press(
                (309.0 + 20.0, 97.0 + 100.0),
                SIZE,
                Screen::Inventory,
                0,
                false
            ),
            Press::Ignored
        );
        let mut closed = RecipeBookUi::new();
        assert_eq!(
            closed.press(
                book_point(GRID_X + 3.0, GRID_Y + 3.0),
                SIZE,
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
        book.press((0.0, 0.0), SIZE, Screen::Inventory, 0, false);
        assert!(book.ghost.is_none());
    }

    #[test]
    fn typing_in_the_search_box_filters_by_the_item_name() {
        let items = ItemRegistry::from_items_report(
            br#"{"minecraft:air": {}, "minecraft:stick": {}, "minecraft:torch": {}}"#,
        )
        .unwrap();
        let stick = i32::from(items.index("minecraft:stick").unwrap());
        let torch = i32::from(items.index("minecraft:torch").unwrap());
        let mut book = book_with(vec![
            entry(1, CATEGORY_CRAFTING_MISC, stick, &[]),
            entry(2, CATEGORY_CRAFTING_MISC, torch, &[]),
        ]);
        let language = HashMap::from([
            ("item.minecraft.stick".to_string(), "Stick".to_string()),
            ("item.minecraft.torch".to_string(), "Torch".to_string()),
        ]);
        let inventory = InventoryState::default();
        let run = |book: &mut RecipeBookUi| {
            book.prepare(
                &inventory,
                &RegistryLookups::empty(),
                &items,
                &language,
                &mut |_| None,
            );
        };
        assert!(
            !book.key(KeyCode::KeyS, Some("s")),
            "an unfocused box ignores keys"
        );
        book.screen_opened();
        assert!(book.typing());
        for (code, text) in [(KeyCode::KeyT, "T"), (KeyCode::KeyO, "o")] {
            assert!(book.key(code, Some(text)));
        }
        run(&mut book);
        assert_eq!(visible(&book), vec![2]);
        assert!(book.key(KeyCode::Backspace, None));
        assert!(book.key(KeyCode::Backspace, None));
        run(&mut book);
        assert_eq!(visible(&book), vec![1, 2]);
        assert!(!book.key(KeyCode::Escape, None), "escape closes the screen");
        book.press(
            book_point(FILTER_X - 5.0, FILTER_Y - 6.0),
            SIZE,
            Screen::Inventory,
            0,
            false,
        );
        assert!(!book.typing(), "a click elsewhere drops the focus");
        let search = book_point(SEARCH_X + 3.0, SEARCH_Y + 3.0);
        assert_eq!(
            book.press(search, SIZE, Screen::Inventory, 0, false),
            Press::Handled
        );
        assert!(book.typing());
    }
}
