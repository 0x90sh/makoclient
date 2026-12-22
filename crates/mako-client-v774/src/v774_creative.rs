//! The creative inventory: a scrollable, searchable grid of every item, plus
//! the player's hotbar. Clicks become `SetCreativeModeSlot` writes that the
//! caller sends and applies.

use std::collections::HashMap;

use mako_protocol::v774::slot::{
    DataComponent, EitherHolder, PotionContents, RegistryHolder, Slot, SuspiciousStewEffect,
};
use mako_render::{Ui, Weight, rgb, rgba};
use mako_world_v774::{ItemRegistry, RegistryLookups, max_stack_size};
use winit::keyboard::KeyCode;

use crate::v774_containers::{Background, ContainerTextures, Sprite};
use crate::v774_hud::{MENU_HOTBAR_FIRST, SlotIcon, draw_stack};

const PANEL_WIDTH: f32 = 195.0;
const PANEL_HEIGHT: f32 = 136.0;
const CELL: f32 = 18.0;
const COLUMNS: usize = 9;
const ROWS: usize = 5;
/// Where the item of the first slot sits. A slot's frame starts one pixel before its item.
const GRID_X: f32 = 9.0;
const GRID_Y: f32 = 18.0;
const GRID_HEIGHT: f32 = ROWS as f32 * CELL;
const HOTBAR_Y: f32 = 112.0;
const TRASH: (f32, f32) = (173.0, 112.0);
const BAR_X: f32 = 175.0;
const BAR_WIDTH: f32 = 14.0;
const BAR_HEIGHT: f32 = 112.0;
const BAR_THUMB: f32 = 15.0;
const SEARCH_X: f32 = 82.0;
const SEARCH_Y: f32 = 6.0;
const SEARCH_WIDTH: f32 = 80.0;
const SEARCH_HEIGHT: f32 = 9.0;
const SEARCH_MAX_CHARS: usize = 32;
const TEXT_SIZE: f32 = 8.0;
const BUTTON_LEFT: i8 = 0;
const BUTTON_RIGHT: i8 = 1;
const HOTBAR_SLOTS: usize = 9;

#[derive(Debug, PartialEq, Eq)]
enum Hit {
    Grid(usize),
    Hotbar(usize),
    Search,
    /// A tab of the strip: a category, or `None` for the search tab.
    Tab(Option<usize>),
    Bar,
    /// The saved hotbars tab (0) or the survival inventory tab (1) of the sixth column.
    Extra(usize),
    Panel,
    Outside,
}

struct Entry {
    id: i32,
    /// The kind of a variant (a potion, enchanted book, painting) the real list shows beside
    /// the plain item; drawn with the plain item's icon.
    variant: Option<String>,
    /// The plain item's name for a variant (`potion`).
    kind: Option<String>,
    /// What the variant adds to the item (potion, stored enchantment), from [`Creative::resolve_variants`].
    components: Vec<DataComponent>,
    label: String,
    search: String,
}

/// One of the real creative tabs: its name, icon item and the items it lists.
#[derive(Clone)]
struct Tab {
    name: String,
    icon: i32,
    items: Vec<usize>,
}

/// The vanilla tabs as the real 1.21.11 client lists them (`1.21.11-creative` oracle dump),
/// without the operator, saved hotbars and survival inventory tabs.
const TAB_DATA: &str = include_str!("../data/creative_tabs.json");
const TAB_WIDTH: f32 = 26.0;
/// The part of a tab that shows outside the panel.
const TAB_HEIGHT: f32 = 28.0;
const TAB_STEP: f32 = 27.0;
const EXTRA_TOP_X: f32 = 142.0;
const EXTRA_BOTTOM_X: f32 = 169.0;
const TOP_ROW_TABS: usize = 5;
const SEARCH_ICON: &str = "minecraft:compass";
#[cfg(test)]
const OPERATOR_TAB: &str = "Operator Utilities";

pub struct Creative {
    entries: Vec<Entry>,
    tabs: Vec<Tab>,
    /// The operator items tab, listed after the categories only for an operator.
    operator_tab: Option<Tab>,
    /// What the search tab lists with an empty query (the real client's own list).
    search_list: Vec<usize>,
    operator: bool,
    /// The saved hotbars tab is open: nine rows of placeholders, nothing to take.
    hotbars: bool,
    /// The survival inventory tab is open: armour, offhand, 27 slots and the hotbar.
    survival: bool,
    /// The game draws the item tooltip itself (set by `resolve_variants`).
    resolved: bool,
    hotbars_title: String,
    paper_entry: usize,
    blank_entry: usize,
    paper_icon: i32,
    search_icon: i32,
    chest_icon: i32,
    bookshelf_icon: i32,
    /// The selected category, or `None` on the search tab.
    tab: Option<usize>,
    shown: Vec<usize>,
    query: String,
    typing: bool,
    scroll: usize,
    dragging: bool,
    cursor: Slot,
}

/// The translation key of a vanilla tab by its English name (Minecraft Wiki, Language: `itemGroup.*`).
fn tab_key(english: &str) -> Option<&'static str> {
    Some(match english {
        "Building Blocks" => "itemGroup.buildingBlocks",
        "Colored Blocks" => "itemGroup.coloredBlocks",
        "Natural Blocks" => "itemGroup.natural",
        "Functional Blocks" => "itemGroup.functional",
        "Redstone Blocks" => "itemGroup.redstone",
        "Tools & Utilities" => "itemGroup.tools",
        "Combat" => "itemGroup.combat",
        "Food & Drinks" => "itemGroup.foodAndDrink",
        "Ingredients" => "itemGroup.ingredients",
        "Spawn Eggs" => "itemGroup.spawnEggs",
        "Operator Utilities" => "itemGroup.op",
        _ => return None,
    })
}

fn title_case(path: &str) -> String {
    path.split('_')
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().chain(chars).collect(),
                None => String::new(),
            }
        })
        .collect::<Vec<String>>()
        .join(" ")
}

fn stack(item_id: i32, count: i32) -> Slot {
    Slot {
        count,
        item_id,
        added: Vec::new(),
        removed: Vec::new(),
    }
}

const MODEL_FEET: (f32, f32) = (89.0, 47.0);
const MODEL_LOOK: (f32, f32) = (89.0, 17.0);
const MODEL_SCALE: f32 = 20.0;

/// The player model's feet, the point it looks from and its pixels per block.
pub struct PlayerModel {
    pub feet: (f32, f32),
    pub look: (f32, f32),
    pub scale: f32,
}

fn origin(width: f32, height: f32) -> (f32, f32) {
    (
        ((width - PANEL_WIDTH) / 2.0).floor(),
        ((height - PANEL_HEIGHT) / 2.0).floor(),
    )
}

fn inside(point: (f32, f32), x: f32, y: f32, w: f32, h: f32) -> bool {
    point.0 >= x && point.0 < x + w && point.1 >= y && point.1 < y + h
}

impl Creative {
    pub fn new(items: &ItemRegistry, language: &HashMap<String, String>) -> Self {
        let entries: Vec<Entry> = (1..items.item_count())
            .filter_map(|id| {
                let id = u16::try_from(id).ok()?;
                let path = items.name(id)?.trim_start_matches("minecraft:");
                let label = ["item", "block"]
                    .iter()
                    .find_map(|kind| language.get(&format!("{kind}.minecraft.{path}")))
                    .cloned()
                    .unwrap_or_else(|| title_case(path));
                Some(Entry {
                    id: i32::from(id),
                    variant: None,
                    kind: None,
                    components: Vec::new(),
                    search: format!("{} {path}", label.to_lowercase()),
                    label,
                })
            })
            .collect();
        let mut entries = entries;
        let mut by_name: HashMap<String, usize> = HashMap::new();
        for (index, entry) in entries.iter().enumerate() {
            if let Some(name) = items.name(entry.id as u16) {
                by_name.insert(name.trim_start_matches("minecraft:").to_string(), index);
            }
        }
        let mut variants: HashMap<String, usize> = HashMap::new();
        // The entry of a listed item: the plain one, or a variant entry made on first use.
        let mut entry_of = |item: &str, entries: &mut Vec<Entry>| -> Option<usize> {
            let Some((name, variant)) = item.split_once('#') else {
                return by_name.get(item).copied();
            };
            let base = *by_name.get(name)?;
            Some(*variants.entry(item.to_string()).or_insert_with(|| {
                let plain = &entries[base];
                let words = variant.replace('_', " ");
                let entry = Entry {
                    id: plain.id,
                    variant: Some(variant.to_string()),
                    kind: Some(name.to_string()),
                    components: Vec::new(),
                    label: plain.label.clone(),
                    search: format!("{} {words}", plain.search),
                };
                entries.push(entry);
                entries.len() - 1
            }))
        };
        let parsed: Vec<serde_json::Value> = serde_json::from_str(TAB_DATA).unwrap_or_default();
        let mut tabs: Vec<Tab> = Vec::new();
        let mut operator_tab = None;
        let mut search_list = Vec::new();
        for tab in &parsed {
            let (Some(name), Some(kind), Some(listed)) = (
                tab["name"].as_str(),
                tab["kind"].as_str(),
                tab["items"].as_array(),
            ) else {
                continue;
            };
            let icon = tab["icon"]
                .as_str()
                .unwrap_or_default()
                .trim_start_matches("minecraft:");
            let listed: Vec<usize> = listed
                .iter()
                .filter_map(|item| entry_of(item.as_str()?, &mut entries))
                .collect();
            let icon = by_name.get(icon).map_or(0, |&index| entries[index].id);
            match kind {
                "search" => search_list = listed,
                "category" | "operator" if !listed.is_empty() => {
                    let made = Tab {
                        name: tab_key(name)
                            .and_then(|key| language.get(key))
                            .map_or_else(|| name.to_string(), Clone::clone),
                        icon,
                        items: listed,
                    };
                    if kind == "operator" {
                        operator_tab = Some(made);
                    } else {
                        tabs.push(made);
                    }
                }
                _ => {}
            }
        }
        let hotbars_title = language
            .get("itemGroup.hotbar")
            .cloned()
            .unwrap_or_else(|| "Saved Hotbars".to_string());
        let paper_icon = items.index("minecraft:paper").map_or(0, i32::from);
        let blank_entry = entries.len();
        entries.push(Entry {
            id: 0,
            variant: None,
            kind: None,
            components: Vec::new(),
            label: String::new(),
            search: String::new(),
        });
        let paper_entry = entries.len();
        entries.push(Entry {
            id: paper_icon,
            variant: None,
            kind: None,
            components: Vec::new(),
            label: String::new(),
            search: String::new(),
        });
        let search_icon = items.index(SEARCH_ICON).map_or(0, i32::from);
        let bookshelf_icon = items.index("minecraft:bookshelf").map_or(0, i32::from);
        let chest_icon = items.index("minecraft:chest").map_or(0, i32::from);
        let tab = (!tabs.is_empty()).then_some(0);
        let shown = match tab {
            Some(index) => tabs[index].items.clone(),
            None => Self::search_all(&search_list, blank_entry),
        };
        Self {
            entries,
            tabs,
            operator_tab,
            search_list,
            operator: false,
            hotbars: false,
            survival: false,
            resolved: false,
            hotbars_title,
            paper_entry,
            blank_entry,
            paper_icon,
            search_icon,
            chest_icon,
            bookshelf_icon,
            tab,
            shown,
            query: String::new(),
            typing: false,
            scroll: 0,
            dragging: false,
            cursor: Slot::empty(),
        }
    }

    pub fn cursor(&self) -> &Slot {
        &self.cursor
    }

    pub fn typing(&self) -> bool {
        self.typing
    }

    pub fn stop_typing(&mut self) -> bool {
        std::mem::take(&mut self.typing)
    }

    fn total_rows(&self) -> usize {
        self.shown.len().div_ceil(COLUMNS)
    }

    fn max_scroll(&self) -> usize {
        self.total_rows().saturating_sub(ROWS)
    }

    pub fn scroll(&mut self, notches: i32) {
        let target = self.scroll as i64 - i64::from(notches);
        self.scroll = target.clamp(0, self.max_scroll() as i64) as usize;
    }

    fn thumb_height(&self) -> f32 {
        let rows = self.total_rows().max(1) as f32;
        let _ = rows;
        BAR_THUMB
    }

    fn thumb_top(&self) -> f32 {
        let max = self.max_scroll();
        if max == 0 {
            return 0.0;
        }
        (BAR_HEIGHT - self.thumb_height()) * self.scroll as f32 / max as f32
    }

    fn scroll_to(&mut self, local_y: f32) {
        let travel = BAR_HEIGHT - self.thumb_height();
        if travel <= 0.0 {
            return;
        }
        let fraction = ((local_y - GRID_Y - self.thumb_height() / 2.0) / travel).clamp(0.0, 1.0);
        self.scroll = (fraction * self.max_scroll() as f32).round() as usize;
    }

    /// The search tab's list: the real one, or every plain item without it.
    fn search_all(list: &[usize], count: usize) -> Vec<usize> {
        if list.is_empty() {
            (0..count).collect()
        } else {
            list.to_vec()
        }
    }

    /// Tells the screen whether the player is an operator: the operator items tab shows after
    /// the other categories only then.
    pub fn set_operator(&mut self, operator: bool) {
        if operator == self.operator {
            return;
        }
        self.operator = operator;
        if operator {
            if let Some(tab) = self.operator_tab.clone() {
                self.tabs.push(tab);
            }
        } else if self.operator_tab.is_some() {
            self.tabs.pop();
            if self.tab.is_some_and(|tab| tab >= self.tabs.len()) {
                self.select_tab(Some(0));
            }
        }
    }

    /// The saved hotbars tab lists nine rows of nine; the real client's empty store shows a
    /// paper in the slot of each row's own number (run 50561435637, frame cr10).
    fn hotbar_rows(&self) -> Vec<usize> {
        (0..9 * 9)
            .map(|cell| {
                if cell % 9 == cell / 9 {
                    self.paper_entry
                } else {
                    self.blank_entry
                }
            })
            .collect()
    }

    fn refilter(&mut self) {
        if self.hotbars {
            self.shown = self.hotbar_rows();
            self.scroll = 0;
            return;
        }
        self.shown = match self.tab {
            Some(tab) => self.tabs[tab].items.clone(),
            None => {
                let query = self.query.trim().to_lowercase();
                Self::search_all(&self.search_list, self.blank_entry)
                    .into_iter()
                    .filter(|&index| self.entries[index].search.contains(&query))
                    .collect()
            }
        };
        self.scroll = 0;
    }

    /// Where a tab of the strip sits, relative to the panel: the first five categories
    /// along the top, the rest along the bottom, search at the top right.
    fn tab_pos(&self, tab: Option<usize>) -> (f32, f32) {
        match tab {
            None => (PANEL_WIDTH - TAB_STEP + 1.0, -TAB_HEIGHT),
            Some(index) if index < TOP_ROW_TABS => (index as f32 * TAB_STEP, -TAB_HEIGHT),
            Some(index) => ((index - TOP_ROW_TABS) as f32 * TAB_STEP, PANEL_HEIGHT),
        }
    }

    fn tab_at(&self, (x, y): (f32, f32)) -> Option<Option<usize>> {
        if self.tabs.is_empty() {
            return None;
        }
        std::iter::once(None)
            .chain((0..self.tabs.len()).map(Some))
            .find(|&tab| {
                let (tx, ty) = self.tab_pos(tab);
                inside((x, y), tx, ty, TAB_WIDTH, TAB_HEIGHT)
            })
    }

    /// Where the survival inventory tab's player model goes on a screen of `size` (measured on
    /// run 50561435637, cr12).
    pub fn player_model(&self, size: (f32, f32)) -> Option<PlayerModel> {
        self.survival.then(|| {
            let (ox, oy) = origin(size.0, size.1);
            PlayerModel {
                feet: (ox + MODEL_FEET.0, oy + MODEL_FEET.1),
                look: (ox + MODEL_LOOK.0, oy + MODEL_LOOK.1),
                scale: MODEL_SCALE,
            }
        })
    }

    fn select_survival(&mut self) {
        self.survival = true;
        self.hotbars = false;
        self.typing = false;
        self.shown.clear();
        self.scroll = 0;
    }

    fn select_hotbars(&mut self) {
        self.survival = false;
        self.hotbars = true;
        self.typing = false;
        self.refilter();
    }

    /// The tab the screen shows, kept between openings as the real client keeps it:
    /// the category (`None` is search) and whether the saved hotbars tab is open.
    pub fn memory(&self) -> (Option<usize>, bool) {
        (self.tab, self.hotbars)
    }

    pub fn remember(&mut self, (tab, hotbars): (Option<usize>, bool)) {
        if tab.is_some_and(|tab| tab >= self.tabs.len()) {
            return;
        }
        self.select_tab(tab);
        if hotbars {
            self.select_hotbars();
        }
    }

    fn select_tab(&mut self, tab: Option<usize>) {
        self.hotbars = false;
        self.survival = false;
        self.tab = tab;
        // The search field has the focus as soon as its tab opens.
        self.typing = tab.is_none();
        self.refilter();
    }

    /// The item ids of the tab icons: each category in order, then the search tab.
    pub fn tab_icon_ids(&self) -> Vec<i32> {
        let mut ids: Vec<i32> = self.tabs.iter().map(|tab| tab.icon).collect();
        if !self.tabs.is_empty() {
            ids.push(self.search_icon);
            // The saved hotbars and survival inventory tabs, which only draw.
            ids.push(self.bookshelf_icon);
            ids.push(self.chest_icon);
            ids.push(self.paper_icon);
        }
        ids
    }

    pub fn key(&mut self, code: KeyCode, text: Option<&str>) {
        match code {
            KeyCode::Backspace => {
                self.query.pop();
            }
            KeyCode::Enter | KeyCode::NumpadEnter => {
                self.typing = false;
                return;
            }
            _ => {
                for ch in text
                    .unwrap_or_default()
                    .chars()
                    .filter(|ch| !ch.is_control())
                {
                    if self.query.chars().count() < SEARCH_MAX_CHARS {
                        self.query.push(ch);
                    }
                }
            }
        }
        self.refilter();
    }

    fn hit(&self, point: (f32, f32), size: (f32, f32)) -> Hit {
        let (ox, oy) = origin(size.0, size.1);
        let (x, y) = (point.0 - ox, point.1 - oy);
        if self.tab_at((x, y)).is_none() && !self.tabs.is_empty() {
            for (extra, ex, ey) in [
                (0, EXTRA_TOP_X, -TAB_HEIGHT),
                (1, EXTRA_BOTTOM_X, PANEL_HEIGHT),
            ] {
                if inside((x, y), ex, ey, TAB_WIDTH, TAB_HEIGHT) {
                    return Hit::Extra(extra);
                }
            }
        }
        if let Some(tab) = self.tab_at((x, y)) {
            return Hit::Tab(tab);
        }
        if !inside((x, y), 0.0, 0.0, PANEL_WIDTH, PANEL_HEIGHT) {
            return Hit::Outside;
        }
        if self.tab.is_none() && inside((x, y), SEARCH_X, SEARCH_Y, SEARCH_WIDTH, SEARCH_HEIGHT) {
            return Hit::Search;
        }
        if inside((x, y), BAR_X, GRID_Y, BAR_WIDTH, BAR_HEIGHT) {
            return Hit::Bar;
        }
        let (x, y) = (x + 1.0, y + 1.0);
        let column = ((x - GRID_X) / CELL).floor();
        if (0.0..COLUMNS as f32).contains(&column) {
            if inside((x, y), GRID_X, GRID_Y, COLUMNS as f32 * CELL, GRID_HEIGHT) {
                let row = ((y - GRID_Y) / CELL) as usize;
                let index = (self.scroll + row) * COLUMNS + column as usize;
                if index < self.shown.len() {
                    return Hit::Grid(index);
                }
            }
            if inside((x, y), GRID_X, HOTBAR_Y, COLUMNS as f32 * CELL, CELL) {
                return Hit::Hotbar(column as usize);
            }
        }
        Hit::Panel
    }

    /// Handles a mouse press. Returns the hotbar writes it caused as
    /// `(menu slot, item)` pairs.
    pub fn press(
        &mut self,
        point: (f32, f32),
        size: (f32, f32),
        button: i8,
        shift: bool,
        hotbar: &[Slot],
        items: &ItemRegistry,
    ) -> Vec<(i16, Slot)> {
        let hit = self.hit(point, size);
        self.typing = hit == Hit::Search;
        match hit {
            Hit::Tab(tab) => {
                self.select_tab(tab);
                Vec::new()
            }
            Hit::Grid(_) if self.hotbars => Vec::new(),
            Hit::Grid(index) => self.press_grid(index, button, shift, hotbar, items),
            Hit::Hotbar(column) => self.press_hotbar(column, button, hotbar),
            Hit::Bar => {
                self.dragging = true;
                self.scroll_to(point.1 - origin(size.0, size.1).1);
                Vec::new()
            }
            Hit::Outside => {
                self.cursor = Slot::empty();
                Vec::new()
            }
            Hit::Extra(0) => {
                self.select_hotbars();
                Vec::new()
            }
            Hit::Extra(_) => {
                self.select_survival();
                Vec::new()
            }
            Hit::Search | Hit::Panel => Vec::new(),
        }
    }

    pub fn drag(&mut self, point: (f32, f32), size: (f32, f32)) {
        if self.dragging {
            self.scroll_to(point.1 - origin(size.0, size.1).1);
        }
    }

    pub fn release(&mut self) {
        self.dragging = false;
    }

    fn press_grid(
        &mut self,
        index: usize,
        button: i8,
        shift: bool,
        hotbar: &[Slot],
        items: &ItemRegistry,
    ) -> Vec<(i16, Slot)> {
        let entry = self.shown[index];
        let id = self.entries[entry].id;
        let max = max_stack_size(items, id);
        if shift {
            return match hotbar.iter().take(HOTBAR_SLOTS).position(Slot::is_empty) {
                Some(column) => vec![(hotbar_menu(column), self.entry_slot(entry, max))],
                None => Vec::new(),
            };
        }
        let held = (self.cursor.item_id == id
            && self.cursor.added == self.entries[entry].components
            && !self.cursor.is_empty())
        .then_some(self.cursor.count);
        let count = match (button, held) {
            (BUTTON_RIGHT, Some(count)) => (count + 1).min(max),
            (BUTTON_RIGHT, None) => 1,
            _ => max,
        };
        self.cursor = self.entry_slot(entry, count);
        Vec::new()
    }

    fn press_hotbar(&mut self, column: usize, button: i8, hotbar: &[Slot]) -> Vec<(i16, Slot)> {
        let Some(current) = hotbar.get(column) else {
            return Vec::new();
        };
        let menu = hotbar_menu(column);
        if self.cursor.is_empty() {
            if button != BUTTON_LEFT || current.is_empty() {
                return Vec::new();
            }
            self.cursor = current.clone();
            return vec![(menu, Slot::empty())];
        }
        if button == BUTTON_RIGHT {
            let same = current.item_id == self.cursor.item_id && !current.is_empty();
            if !current.is_empty() && !same {
                return Vec::new();
            }
            let placed = stack(self.cursor.item_id, current.count.max(0) + 1);
            self.cursor.count -= 1;
            if self.cursor.is_empty() {
                self.cursor = Slot::empty();
            }
            return vec![(menu, placed)];
        }
        let placed = std::mem::replace(&mut self.cursor, current.clone());
        vec![(menu, placed)]
    }

    /// The icons of the grid cells currently on screen, row by row.
    pub fn grid_icons(&self, icon_for: &mut dyn FnMut(&Slot) -> SlotIcon) -> Vec<SlotIcon> {
        self.shown
            .iter()
            .skip(self.scroll * COLUMNS)
            .take(ROWS * COLUMNS)
            .map(|&index| {
                // The saved hotbars' empty slots hold nothing.
                if index == self.blank_entry {
                    SlotIcon::EMPTY
                } else {
                    icon_for(&self.entry_slot(index, 1))
                }
            })
            .collect()
    }

    /// The stack a grid entry gives: the item with its variant's components.
    fn entry_slot(&self, index: usize, count: i32) -> Slot {
        let entry = &self.entries[index];
        Slot {
            count,
            item_id: entry.id,
            added: entry.components.clone(),
            removed: Vec::new(),
        }
    }

    /// The stack under `point`, for the item tooltip.
    pub fn hovered_slot(&self, point: (f32, f32), size: (f32, f32)) -> Option<Slot> {
        match self.hit(point, size) {
            Hit::Grid(index) if !self.hotbars => Some(self.entry_slot(self.shown[index], 1)),
            _ => None,
        }
    }

    /// The names of the tabs that list the stack under `point`: the search tab's tooltip shows
    /// them under the item's name (run 50577188211, frames cr15 and cr16).
    pub fn hovered_tabs(&self, point: (f32, f32), size: (f32, f32)) -> Vec<&str> {
        let Hit::Grid(index) = self.hit(point, size) else {
            return Vec::new();
        };
        if self.tab.is_some() || self.hotbars {
            return Vec::new();
        }
        // A tab lists the item when it holds any variant of it (the real tooltip of a level II
        // book names the Ingredients tab, which lists only level III).
        let id = self.entries[self.shown[index]].id;
        self.tabs
            .iter()
            .filter(|tab| tab.items.iter().any(|&entry| self.entries[entry].id == id))
            .map(|tab| tab.name.as_str())
            .collect()
    }

    /// Fills in what the variants of potions, tipped arrows and enchanted books hold, with the
    /// ids of the server's registries; after this the screen leaves the tooltip to the game.
    pub fn resolve_variants(
        &mut self,
        lookups: &RegistryLookups,
        text_of: &dyn Fn(&Slot) -> String,
    ) {
        for entry in &mut self.entries {
            let variant = entry.variant.as_deref().unwrap_or_default();
            let component = match entry.kind.as_deref().unwrap_or_default() {
                "potion" | "splash_potion" | "lingering_potion" | "tipped_arrow" => lookups
                    .id("minecraft:potion", &format!("minecraft:{variant}"))
                    .map(|id| {
                        DataComponent::PotionContents(Box::new(PotionContents {
                            potion_id: i32::try_from(id).ok(),
                            custom_color: None,
                            custom_effects: Vec::new(),
                            custom_name: None,
                        }))
                    }),
                "enchanted_book" => variant.split_once(':').and_then(|(name, level)| {
                    let id = lookups.id("minecraft:enchantment", &format!("minecraft:{name}"))?;
                    Some(DataComponent::StoredEnchantments(vec![(
                        i32::try_from(id).ok()?,
                        level.parse().ok()?,
                    )]))
                }),
                "suspicious_stew" => variant.split_once(':').and_then(|(name, ticks)| {
                    let id = lookups.id("minecraft:mob_effect", &format!("minecraft:{name}"))?;
                    Some(DataComponent::SuspiciousStewEffects(vec![
                        SuspiciousStewEffect {
                            effect_id: i32::try_from(id).ok()?,
                            duration: ticks.parse().ok()?,
                        },
                    ]))
                }),
                "ominous_bottle" => variant
                    .parse()
                    .ok()
                    .map(DataComponent::OminousBottleAmplifier),
                "goat_horn" => lookups
                    .id("minecraft:instrument", &format!("minecraft:{variant}"))
                    .and_then(|id| i32::try_from(id).ok())
                    .map(|id| {
                        DataComponent::Instrument(Box::new(EitherHolder::Holder(
                            RegistryHolder::Registry(id),
                        )))
                    }),
                "painting" => lookups
                    .id(
                        "minecraft:painting_variant",
                        &format!("minecraft:{variant}"),
                    )
                    .and_then(|id| i32::try_from(id).ok())
                    .map(|id| {
                        DataComponent::PaintingVariant(Box::new(RegistryHolder::Registry(id)))
                    }),
                _ => None,
            };
            entry.components = component.into_iter().collect();
            if entry.id == 0 || entry.label.is_empty() {
                continue;
            }
            // The real search matches the whole tooltip text of a stack, so a music disc is
            // found by its song.
            let slot = Slot {
                count: 1,
                item_id: entry.id,
                added: entry.components.clone(),
                removed: Vec::new(),
            };
            let text = text_of(&slot).to_lowercase();
            if entry.components.is_empty() {
                entry.search = format!("{} {text}", entry.search);
            } else {
                entry.search = text;
            }
        }
        self.resolved = true;
    }

    /// The tab sprite of `tab`: top or bottom row, selected or not, and its column in the row.
    fn tab_sprite(&self, tab: Option<usize>) -> Sprite {
        const TABS: [[Sprite; 7]; 4] = [
            [
                Sprite::TabTopUnselected1,
                Sprite::TabTopUnselected2,
                Sprite::TabTopUnselected3,
                Sprite::TabTopUnselected4,
                Sprite::TabTopUnselected5,
                Sprite::TabTopUnselected6,
                Sprite::TabTopUnselected7,
            ],
            [
                Sprite::TabTopSelected1,
                Sprite::TabTopSelected2,
                Sprite::TabTopSelected3,
                Sprite::TabTopSelected4,
                Sprite::TabTopSelected5,
                Sprite::TabTopSelected6,
                Sprite::TabTopSelected7,
            ],
            [
                Sprite::TabBottomUnselected1,
                Sprite::TabBottomUnselected2,
                Sprite::TabBottomUnselected3,
                Sprite::TabBottomUnselected4,
                Sprite::TabBottomUnselected5,
                Sprite::TabBottomUnselected6,
                Sprite::TabBottomUnselected7,
            ],
            [
                Sprite::TabBottomSelected1,
                Sprite::TabBottomSelected2,
                Sprite::TabBottomSelected3,
                Sprite::TabBottomSelected4,
                Sprite::TabBottomSelected5,
                Sprite::TabBottomSelected6,
                Sprite::TabBottomSelected7,
            ],
        ];
        let (row, column) = match tab {
            None => (0, 6),
            Some(index) if index < TOP_ROW_TABS => (0, index),
            Some(index) => (2, index - TOP_ROW_TABS),
        };
        TABS[row + usize::from(self.tab == tab && !self.hotbars && !self.survival)][column.min(6)]
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &self,
        ui: &mut Ui,
        mouse: (f32, f32),
        textures: &ContainerTextures,
        grid: &[SlotIcon],
        hotbar: &[SlotIcon],
        menu: &[SlotIcon],
        tab_icons: &[SlotIcon],
        cursor: SlotIcon,
    ) {
        crate::v774_containers::draw_dim(ui);
        let size = ui.size();
        let (ox, oy) = origin(size.0, size.1);
        let panel = if self.survival {
            Background::CreativeInventory
        } else if self.tab.is_none() {
            Background::CreativeSearch
        } else {
            Background::CreativeItems
        };
        let sheet = textures.sheet(panel);
        self.draw_tabs(ui, ox, oy, tab_icons, textures, false);
        match sheet {
            Some(src) => ui.sprite(ox, oy, PANEL_WIDTH, PANEL_HEIGHT, src, rgb(0xffffff)),
            None => {
                ui.rect(ox, oy, PANEL_WIDTH, PANEL_HEIGHT, rgba(0x0c0c0c, 0.86), 2.0);
                ui.stroke(
                    ox,
                    oy,
                    PANEL_WIDTH,
                    PANEL_HEIGHT,
                    rgba(0xffffff, 0.14),
                    2.0,
                    1.0,
                );
            }
        }
        self.draw_tabs(ui, ox, oy, tab_icons, textures, true);
        if self.survival {
            self.draw_survival(
                ui,
                (ox, oy),
                mouse,
                textures,
                hotbar,
                menu,
                cursor,
                sheet.is_some(),
            );
            return;
        }
        if self.tab.is_none() {
            let color = if sheet.is_some() { 0x404040 } else { 0xdddddd };
            crate::v774_containers::label(ui, ox + 8.0, oy + 6.0, "Search Items", color, false);
            self.draw_search(ui, ox, oy, sheet.is_some());
        } else if self.hotbars {
            let color = if sheet.is_some() { 0x404040 } else { 0xdddddd };
            crate::v774_containers::label(
                ui,
                ox + 8.0,
                oy + 6.0,
                &self.hotbars_title,
                color,
                false,
            );
        } else if let Some(tab) = self.tab {
            let color = if sheet.is_some() { 0x404040 } else { 0xdddddd };
            crate::v774_containers::label(
                ui,
                ox + 8.0,
                oy + 6.0,
                &self.tabs[tab].name,
                color,
                false,
            );
        }
        let hit = self.hit(mouse, size);
        for row in 0..ROWS {
            for column in 0..COLUMNS {
                let (x, y) = (
                    ox + GRID_X + column as f32 * CELL,
                    oy + GRID_Y + row as f32 * CELL,
                );
                if sheet.is_none() {
                    draw_cell(ui, x, y);
                }
                let hovered = slot_hovered(mouse, x, y);
                textures.highlight_back(ui, x, y, hovered);
                if let Some(icon) = grid.get(row * COLUMNS + column) {
                    draw_stack(ui, x, y, *icon);
                }
                textures.highlight_front(ui, x, y, hovered);
            }
        }
        for (column, icon) in hotbar.iter().take(HOTBAR_SLOTS).enumerate() {
            let (x, y) = (ox + GRID_X + column as f32 * CELL, oy + HOTBAR_Y);
            if sheet.is_none() {
                draw_cell(ui, x, y);
            }
            let hovered = slot_hovered(mouse, x, y);
            textures.highlight_back(ui, x, y, hovered);
            draw_stack(ui, x, y, *icon);
            textures.highlight_front(ui, x, y, hovered);
        }
        self.draw_bar(ui, ox, oy, textures);
        if let Hit::Grid(index) = hit
            && !self.hotbars
            && !self.resolved
        {
            let entry = &self.entries[self.shown[index]];
            // A variant shows its kind beside the item's name (the real client builds the
            // full name from the components, which the list does not carry yet).
            match &entry.variant {
                Some(kind) => {
                    let label = format!("{} ({})", entry.label, kind.replace('_', " "));
                    self.draw_tooltip(ui, mouse, &label);
                }
                None => self.draw_tooltip(ui, mouse, &entry.label),
            }
        }
        draw_stack(ui, mouse.0 - 8.0, mouse.1 - 8.0, cursor);
    }

    /// Draws the selected tab or the others: those go under the panel, the selected one over it.
    fn draw_tabs(
        &self,
        ui: &mut Ui,
        ox: f32,
        oy: f32,
        icons: &[SlotIcon],
        textures: &ContainerTextures,
        selected: bool,
    ) {
        let all = (0..self.tabs.len()).map(Some).chain(std::iter::once(None));
        for (position, tab) in all.enumerate() {
            if self.tabs.is_empty() {
                break;
            }
            if (self.tab == tab && !self.hotbars && !self.survival) != selected {
                continue;
            }
            let (x, y) = self.tab_pos(tab);
            let top_row = y < 0.0;
            match textures.sprite(self.tab_sprite(tab)) {
                // The sprite is 32 high; the rows show 28 of it, the rest is under the panel.
                Some(src) => {
                    let sprite_y = if top_row { y } else { y - 4.0 };
                    ui.sprite(ox + x, oy + sprite_y, src[2], src[3], src, rgb(0xffffff));
                }
                None => {
                    let shade = if selected { 0x2e2e2e } else { 0x161616 };
                    ui.rect(
                        ox + x,
                        oy + y,
                        TAB_WIDTH,
                        TAB_HEIGHT,
                        rgba(shade, 0.95),
                        2.0,
                    );
                }
            }
            if let Some(icon) = icons.get(position) {
                let icon_y = if top_row { y + 9.0 } else { y + 3.0 };
                draw_stack(ui, ox + x + 5.0, oy + icon_y, *icon);
            }
        }
        if self.tabs.is_empty() {
            return;
        }
        // The real client also shows the saved hotbars tab (top) and the survival inventory tab
        // (bottom) in the sixth column; they are not listings yet.
        let count = self.tabs.len() + 1;
        let top = if self.hotbars {
            Sprite::TabTopSelected6
        } else {
            Sprite::TabTopUnselected6
        };
        for (extra, open, sprite, x, y) in [
            (count, self.hotbars, top, EXTRA_TOP_X, -TAB_HEIGHT),
            (
                count + 1,
                self.survival,
                if self.survival {
                    Sprite::TabBottomSelected7
                } else {
                    Sprite::TabBottomUnselected7
                },
                EXTRA_BOTTOM_X,
                PANEL_HEIGHT,
            ),
        ] {
            if open != selected {
                continue;
            }
            if let Some(src) = textures.sprite(sprite) {
                let sprite_y = if y < 0.0 { y } else { y - 4.0 };
                ui.sprite(ox + x, oy + sprite_y, src[2], src[3], src, rgb(0xffffff));
            }
            if let Some(icon) = icons.get(extra) {
                let icon_y = if y < 0.0 { y + 9.0 } else { y + 3.0 };
                draw_stack(ui, ox + x + 5.0, oy + icon_y, *icon);
            }
        }
    }

    /// The survival inventory tab: the player's armour, offhand, 27 slots and hotbar on the
    /// `tab_inventory` sheet (positions measured on run 50561435637, frame cr12).
    #[allow(clippy::too_many_arguments)]
    fn draw_survival(
        &self,
        ui: &mut Ui,
        (ox, oy): (f32, f32),
        mouse: (f32, f32),
        textures: &ContainerTextures,
        hotbar: &[SlotIcon],
        menu: &[SlotIcon],
        cursor: SlotIcon,
        sheet: bool,
    ) {
        // The player model is drawn by the GPU between the panel and the slots.
        ui.split_for_models();
        let slot = |ui: &mut Ui, x: f32, y: f32, icon: Option<&SlotIcon>, empty: Option<Sprite>| {
            let (x, y) = (ox + x, oy + y);
            if !sheet {
                draw_cell(ui, x, y);
            }
            let hovered = slot_hovered(mouse, x, y);
            textures.highlight_back(ui, x, y, hovered);
            match icon {
                Some(icon) if !icon.is_empty() => draw_stack(ui, x, y, *icon),
                _ => {
                    if let Some(src) = empty.and_then(|s| textures.sprite(s)) {
                        ui.sprite(x, y, 16.0, 16.0, src, rgb(0xffffff));
                    }
                }
            }
            textures.highlight_front(ui, x, y, hovered);
        };
        for (menu_slot, x, y, sprite) in [
            (5, 54.0, 6.0, Sprite::EmptyHelmet),
            (6, 54.0, 33.0, Sprite::EmptyChestplate),
            (7, 108.0, 6.0, Sprite::EmptyLeggings),
            (8, 108.0, 33.0, Sprite::EmptyBoots),
            (45, 35.0, 20.0, Sprite::EmptyShield),
        ] {
            slot(ui, x, y, menu.get(menu_slot), Some(sprite));
        }
        for cell in 0..27 {
            let (x, y) = (
                GRID_X + (cell % COLUMNS) as f32 * CELL,
                54.0 + (cell / COLUMNS) as f32 * CELL,
            );
            slot(ui, x, y, menu.get(9 + cell), None);
        }
        for (column, icon) in hotbar.iter().take(HOTBAR_SLOTS).enumerate() {
            slot(
                ui,
                GRID_X + column as f32 * CELL,
                HOTBAR_Y,
                Some(icon),
                None,
            );
        }
        slot(ui, TRASH.0, TRASH.1, None, None);
        draw_stack(ui, mouse.0 - 8.0, mouse.1 - 8.0, cursor);
    }

    fn draw_search(&self, ui: &mut Ui, ox: f32, oy: f32, sprite_panel: bool) {
        let (x, y) = (ox + SEARCH_X, oy + SEARCH_Y);
        if !sprite_panel {
            ui.rect(x, y, SEARCH_WIDTH, SEARCH_HEIGHT, rgba(0x000000, 0.6), 0.0);
            let border = if self.typing { 0xffffff } else { 0x555555 };
            ui.stroke(x, y, SEARCH_WIDTH, SEARCH_HEIGHT, rgb(border), 0.0, 1.0);
        }
        let middle = ui.cap_middle(0.0, TEXT_SIZE, Weight::Regular);
        let top = y + SEARCH_HEIGHT / 2.0 - middle;
        if self.query.is_empty() && !self.typing {
            ui.text(
                x + 3.0,
                top,
                "Search",
                TEXT_SIZE,
                Weight::Regular,
                rgb(0x777777),
            );
            return;
        }
        let caret = if self.typing { "_" } else { "" };
        ui.text(
            x + 3.0,
            top,
            &format!("{}{caret}", self.query),
            TEXT_SIZE,
            Weight::Regular,
            rgb(0xffffff),
        );
    }

    fn draw_bar(&self, ui: &mut Ui, ox: f32, oy: f32, textures: &ContainerTextures) {
        let (x, y) = (ox + BAR_X, oy + GRID_Y);
        let scroller = if self.max_scroll() == 0 {
            Sprite::CreativeScrollerDisabled
        } else {
            Sprite::CreativeScroller
        };
        if let Some(src) = textures.sprite(scroller) {
            ui.sprite(x, y + self.thumb_top(), src[2], src[3], src, rgb(0xffffff));
            return;
        }
        ui.rect(x, y, BAR_WIDTH, BAR_HEIGHT, rgba(0x000000, 0.5), 0.0);
        let color = if self.max_scroll() == 0 {
            0x555555
        } else {
            0xc0c0c0
        };
        ui.rect(
            x + 1.0,
            y + self.thumb_top(),
            BAR_WIDTH - 2.0,
            self.thumb_height(),
            rgb(color),
            0.0,
        );
    }

    fn draw_tooltip(&self, ui: &mut Ui, mouse: (f32, f32), label: &str) {
        let width = ui.text_width(label, TEXT_SIZE, Weight::Regular);
        let (x, y) = (mouse.0 + 8.0, mouse.1 - 14.0);
        ui.rect(x - 3.0, y, width + 6.0, 12.0, rgba(0x100010, 0.92), 0.0);
        ui.stroke(x - 3.0, y, width + 6.0, 12.0, rgba(0x5000a0, 0.9), 0.0, 1.0);
        let top = y + 6.0 - ui.cap_middle(0.0, TEXT_SIZE, Weight::Regular);
        ui.text(x, top, label, TEXT_SIZE, Weight::Regular, rgb(0xffffff));
    }
}

fn hotbar_menu(column: usize) -> i16 {
    (MENU_HOTBAR_FIRST + column) as i16
}

/// Whether the mouse is on the slot whose item sits at `(x, y)`.
fn slot_hovered(mouse: (f32, f32), x: f32, y: f32) -> bool {
    inside(mouse, x - 1.0, y - 1.0, CELL, CELL)
}

/// The frame of a slot, for when the game's own panel is missing.
fn draw_cell(ui: &mut Ui, x: f32, y: f32) {
    let (x, y) = (x - 1.0, y - 1.0);
    ui.rect(x, y, CELL, CELL, rgba(0x1e1e1e, 0.92), 0.0);
    ui.stroke(x, y, CELL, CELL, rgba(0x3a3a3a, 0.9), 0.0, 1.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: (f32, f32) = (427.0, 240.0);

    fn registry(count: usize) -> ItemRegistry {
        let body: Vec<String> = (0..count)
            .map(|index| format!(r#""minecraft:item_{index:03}": {{}}"#))
            .collect();
        let report = format!("{{{}}}", body.join(","));
        ItemRegistry::from_items_report(report.as_bytes()).unwrap()
    }

    fn creative(count: usize) -> (Creative, ItemRegistry) {
        let items = registry(count);
        (Creative::new(&items, &HashMap::new()), items)
    }

    fn grid_cell(column: usize, row: usize) -> (f32, f32) {
        let (ox, oy) = origin(SIZE.0, SIZE.1);
        (
            ox + GRID_X + column as f32 * CELL + 4.0,
            oy + GRID_Y + row as f32 * CELL + 4.0,
        )
    }

    fn hotbar_cell(column: usize) -> (f32, f32) {
        let (ox, oy) = origin(SIZE.0, SIZE.1);
        (
            ox + GRID_X + column as f32 * CELL + 4.0,
            oy + HOTBAR_Y + 4.0,
        )
    }

    fn empty_hotbar() -> Vec<Slot> {
        vec![Slot::empty(); HOTBAR_SLOTS]
    }

    #[test]
    fn the_grid_lists_every_item_but_air_in_registry_order() {
        let (creative, _) = creative(100);
        // The grid's items plus the two entries the saved hotbars tab draws.
        assert_eq!(creative.entries.len(), 99 + 2);
        assert_eq!(creative.entries[0].id, 1);
        assert_eq!(creative.entries[0].label, "Item 001");
        assert_eq!(creative.total_rows(), 11);
    }

    #[test]
    fn tab_names_follow_the_language() {
        let items = ItemRegistry::from_items_report(
            br#"{"minecraft:air": {}, "minecraft:oak_log": {}, "minecraft:bricks": {}}"#,
        )
        .unwrap();
        let english = Creative::new(&items, &HashMap::new());
        assert_eq!(english.tabs[0].name, "Building Blocks");
        let language = HashMap::from([(
            "itemGroup.buildingBlocks".to_string(),
            "Stavebni bloky".to_string(),
        )]);
        let translated = Creative::new(&items, &language);
        assert_eq!(translated.tabs[0].name, "Stavebni bloky");
    }

    #[test]
    fn labels_come_from_the_language_file() {
        let items = registry(3);
        let language =
            HashMap::from([("item.minecraft.item_001".to_string(), "Fancy".to_string())]);
        let creative = Creative::new(&items, &language);
        assert_eq!(creative.entries[0].label, "Fancy");
    }

    #[test]
    fn the_wheel_scrolls_whole_rows_and_clamps() {
        let (mut creative, _) = creative(100);
        creative.scroll(-2);
        assert_eq!(creative.scroll, 2);
        creative.scroll(1);
        assert_eq!(creative.scroll, 1);
        creative.scroll(-50);
        assert_eq!(creative.scroll, creative.max_scroll());
        assert_eq!(creative.max_scroll(), 6);
        creative.scroll(50);
        assert_eq!(creative.scroll, 0);
    }

    #[test]
    fn clicking_an_item_puts_a_full_stack_on_the_cursor() {
        let (mut creative, items) = creative(100);
        let writes = creative.press(
            grid_cell(1, 0),
            SIZE,
            BUTTON_LEFT,
            false,
            &empty_hotbar(),
            &items,
        );
        assert!(writes.is_empty());
        assert_eq!(creative.cursor().item_id, 2);
        assert_eq!(creative.cursor().count, max_stack_size(&items, 2));
        creative.press(
            grid_cell(0, 0),
            SIZE,
            BUTTON_RIGHT,
            false,
            &empty_hotbar(),
            &items,
        );
        assert_eq!(creative.cursor().item_id, 1);
        assert_eq!(creative.cursor().count, 1, "right click takes one");
        creative.press(
            grid_cell(0, 0),
            SIZE,
            BUTTON_RIGHT,
            false,
            &empty_hotbar(),
            &items,
        );
        assert_eq!(creative.cursor().count, 2, "and adds one more of the same");
    }

    #[test]
    fn scrolling_changes_which_item_a_cell_holds() {
        let (mut creative, items) = creative(100);
        creative.scroll(-1);
        creative.press(
            grid_cell(0, 0),
            SIZE,
            BUTTON_LEFT,
            false,
            &empty_hotbar(),
            &items,
        );
        assert_eq!(creative.cursor().item_id, 10);
    }

    #[test]
    fn shift_click_fills_the_first_empty_hotbar_slot() {
        let (mut creative, items) = creative(100);
        let mut hotbar = empty_hotbar();
        hotbar[0] = stack(5, 3);
        let writes = creative.press(grid_cell(2, 1), SIZE, BUTTON_LEFT, true, &hotbar, &items);
        assert_eq!(writes, vec![(37, stack(12, max_stack_size(&items, 12)))]);
        assert!(creative.cursor().is_empty());
        let full = vec![stack(5, 1); HOTBAR_SLOTS];
        assert!(
            creative
                .press(grid_cell(2, 1), SIZE, BUTTON_LEFT, true, &full, &items)
                .is_empty()
        );
    }

    #[test]
    fn clicking_the_hotbar_places_swaps_and_picks_up() {
        let (mut creative, items) = creative(100);
        creative.press(
            grid_cell(0, 0),
            SIZE,
            BUTTON_LEFT,
            false,
            &empty_hotbar(),
            &items,
        );
        let placed = stack(1, max_stack_size(&items, 1));
        let writes = creative.press(
            hotbar_cell(4),
            SIZE,
            BUTTON_LEFT,
            false,
            &empty_hotbar(),
            &items,
        );
        assert_eq!(writes, vec![(40, placed.clone())]);
        assert!(creative.cursor().is_empty());
        let mut hotbar = empty_hotbar();
        hotbar[4] = placed.clone();
        let picked = creative.press(hotbar_cell(4), SIZE, BUTTON_LEFT, false, &hotbar, &items);
        assert_eq!(picked, vec![(40, Slot::empty())]);
        assert_eq!(creative.cursor(), &placed);
        creative.press(grid_cell(1, 0), SIZE, BUTTON_LEFT, false, &hotbar, &items);
        let swapped = creative.press(hotbar_cell(4), SIZE, BUTTON_LEFT, false, &hotbar, &items);
        assert_eq!(swapped, vec![(40, stack(2, max_stack_size(&items, 2)))]);
        assert_eq!(
            creative.cursor(),
            &placed,
            "the old stack is now on the cursor"
        );
    }

    #[test]
    fn right_clicking_the_hotbar_places_one_item() {
        let (mut creative, items) = creative(100);
        creative.press(
            grid_cell(0, 0),
            SIZE,
            BUTTON_RIGHT,
            false,
            &empty_hotbar(),
            &items,
        );
        creative.press(
            grid_cell(0, 0),
            SIZE,
            BUTTON_RIGHT,
            false,
            &empty_hotbar(),
            &items,
        );
        let writes = creative.press(
            hotbar_cell(0),
            SIZE,
            BUTTON_RIGHT,
            false,
            &empty_hotbar(),
            &items,
        );
        assert_eq!(writes, vec![(36, stack(1, 1))]);
        assert_eq!(creative.cursor().count, 1);
        let mut hotbar = empty_hotbar();
        hotbar[0] = stack(9, 1);
        assert!(
            creative
                .press(hotbar_cell(0), SIZE, BUTTON_RIGHT, false, &hotbar, &items)
                .is_empty(),
            "a different item blocks the placement"
        );
    }

    #[test]
    fn clicking_outside_the_panel_throws_the_cursor_stack_away() {
        let (mut creative, items) = creative(100);
        creative.press(
            grid_cell(0, 0),
            SIZE,
            BUTTON_LEFT,
            false,
            &empty_hotbar(),
            &items,
        );
        assert!(!creative.cursor().is_empty());
        creative.press(
            (1.0, 1.0),
            SIZE,
            BUTTON_LEFT,
            false,
            &empty_hotbar(),
            &items,
        );
        assert!(creative.cursor().is_empty());
    }

    #[test]
    fn empty_cells_past_the_last_item_do_nothing() {
        let (mut creative, items) = creative(4);
        creative.press(
            grid_cell(5, 3),
            SIZE,
            BUTTON_LEFT,
            false,
            &empty_hotbar(),
            &items,
        );
        assert!(creative.cursor().is_empty());
    }

    #[test]
    fn typing_in_the_search_box_filters_the_grid() {
        let (mut creative, items) = creative(100);
        let (ox, oy) = origin(SIZE.0, SIZE.1);
        creative.press(
            (ox + 100.0, oy + 10.0),
            SIZE,
            BUTTON_LEFT,
            false,
            &empty_hotbar(),
            &items,
        );
        assert!(creative.typing());
        creative.key(KeyCode::Digit4, Some("4"));
        creative.key(KeyCode::Digit2, Some("2"));
        assert_eq!(creative.shown, vec![41]);
        creative.key(KeyCode::Backspace, None);
        assert_eq!(
            creative.shown.len(),
            19,
            "items 040 to 049 plus 004, 014 ... match '4'"
        );
        creative.key(KeyCode::Enter, None);
        assert!(!creative.typing());
        creative.press(
            grid_cell(0, 0),
            SIZE,
            BUTTON_LEFT,
            false,
            &empty_hotbar(),
            &items,
        );
        assert_eq!(creative.cursor().item_id, 4);
        assert!(!creative.stop_typing());
    }

    #[test]
    fn the_scroll_bar_jumps_and_drags() {
        let (mut creative, items) = creative(100);
        let (ox, oy) = origin(SIZE.0, SIZE.1);
        let bottom = (ox + BAR_X + 4.0, oy + GRID_Y + BAR_HEIGHT - 1.0);
        creative.press(bottom, SIZE, BUTTON_LEFT, false, &empty_hotbar(), &items);
        assert_eq!(creative.scroll, creative.max_scroll());
        creative.drag((bottom.0, oy + GRID_Y), SIZE);
        assert_eq!(creative.scroll, 0);
        creative.release();
        creative.drag(bottom, SIZE);
        assert_eq!(creative.scroll, 0, "a released bar ignores the mouse");
    }

    #[test]
    fn a_slot_is_hit_from_its_frame_one_pixel_around_the_item() {
        let (creative, _) = creative(100);
        let (ox, oy) = origin(SIZE.0, SIZE.1);
        let (x, y) = (ox + GRID_X, oy + GRID_Y);
        assert_eq!(creative.hit((x - 1.0, y - 1.0), SIZE), Hit::Grid(0));
        assert_eq!(creative.hit((x + 16.9, y + 16.9), SIZE), Hit::Grid(0));
        assert_eq!(creative.hit((x + 17.0, y), SIZE), Hit::Grid(1));
        assert_eq!(creative.hit((x - 1.1, y), SIZE), Hit::Panel);
        let hotbar = oy + HOTBAR_Y;
        assert_eq!(creative.hit((x - 1.0, hotbar - 1.0), SIZE), Hit::Hotbar(0));
        assert!(slot_hovered((x + 16.9, y - 1.0), x, y));
        assert!(!slot_hovered((x + 17.0, y), x, y));
    }

    #[test]
    fn the_screen_draws_the_panel_cells_and_the_held_stack() {
        let (creative, _) = creative(100);
        let icon = SlotIcon {
            rgb: 0x808080,
            count: 1,
            slot: None,
            glint: false,
            bar: None,
            cooldown: 0,
        };
        let grid = creative.grid_icons(&mut |_| icon);
        assert_eq!(grid.len(), ROWS * COLUMNS);
        let mut ui = Ui::new();
        ui.begin(1280, 720, 3.0);
        let bare = {
            creative.draw(
                &mut ui,
                (0.0, 0.0),
                &ContainerTextures::empty(),
                &[],
                &[SlotIcon::EMPTY; 9],
                &[],
                &[],
                SlotIcon::EMPTY,
            );
            ui.vertex_count()
        };
        let mut ui = Ui::new();
        ui.begin(1280, 720, 3.0);
        creative.draw(
            &mut ui,
            (0.0, 0.0),
            &ContainerTextures::empty(),
            &grid,
            &[icon; 9],
            &[],
            &[],
            icon,
        );
        assert_eq!(
            (ui.vertex_count() - bare) / 4,
            grid.len() + 9 + 1,
            "one quad per item icon, hotbar icon and the cursor stack"
        );
    }

    #[test]
    fn the_tabs_list_the_items_the_real_client_lists() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../mako-difftest/traces/1.21.11-creative");
        let list: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.join("items.json")).unwrap()).unwrap();
        let listing: Vec<_> = list
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| {
                (
                    entry["name"].as_str().unwrap().to_string(),
                    i32::try_from(entry["max"].as_i64().unwrap()).unwrap(),
                    serde_json::Map::new(),
                )
            })
            .collect();
        let items = ItemRegistry::from_listing(listing);
        let creative = Creative::new(&items, &HashMap::new());
        let dump: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.join("creative_tabs.json")).unwrap())
                .unwrap();
        let real: Vec<&serde_json::Value> = dump
            .as_array()
            .unwrap()
            .iter()
            .filter(|tab| tab["type"] == "CATEGORY" && tab["name"] != OPERATOR_TAB)
            .collect();
        assert_eq!(creative.tabs.len(), real.len());
        for (tab, real) in creative.tabs.iter().zip(&real) {
            assert_eq!(real["name"].as_str().unwrap(), tab.name);
            let mut wanted: Vec<&str> = Vec::new();
            for item in real["items"].as_array().unwrap() {
                let name = item.as_str().unwrap().split([' ', '*']).next().unwrap();
                wanted.push(name);
            }
            let ours: Vec<String> = tab
                .items
                .iter()
                .map(|&index| {
                    format!(
                        "minecraft:{}",
                        items
                            .name(creative.entries[index].id as u16)
                            .unwrap()
                            .trim_start_matches("minecraft:")
                    )
                })
                .collect();
            assert_eq!(ours, wanted, "{}", tab.name);
        }
    }

    #[test]
    fn pressing_a_tab_switches_the_listing_and_hides_search() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../mako-difftest/traces/1.21.11-creative");
        let list: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.join("items.json")).unwrap()).unwrap();
        let listing: Vec<_> = list
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| {
                (
                    entry["name"].as_str().unwrap().to_string(),
                    i32::try_from(entry["max"].as_i64().unwrap()).unwrap(),
                    serde_json::Map::new(),
                )
            })
            .collect();
        let items = ItemRegistry::from_listing(listing);
        let mut creative = Creative::new(&items, &HashMap::new());
        assert_eq!(creative.tab, Some(0));
        let first = creative.shown.len();
        let (ox, oy) = origin(SIZE.0, SIZE.1);
        let (x, y) = creative.tab_pos(Some(5));
        creative.press((ox + x + 3.0, oy + y + 3.0), SIZE, 0, false, &[], &items);
        assert_eq!(creative.tab, Some(5));
        assert_ne!(creative.shown.len(), first);
        let (x, y) = creative.tab_pos(None);
        creative.press((ox + x + 3.0, oy + y + 3.0), SIZE, 0, false, &[], &items);
        assert_eq!(creative.tab, None);
        assert!(creative.shown.len() > 1500);
    }
}
