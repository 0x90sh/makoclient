//! The creative inventory: a scrollable, searchable grid of every item, plus
//! the player's hotbar. Clicks become `SetCreativeModeSlot` writes that the
//! caller sends and applies.

use std::collections::HashMap;

use mako_protocol::v774::slot::Slot;
use mako_render::{Ui, Weight, rgb, rgba};
use mako_world_v774::{ItemRegistry, max_stack_size};
use winit::keyboard::KeyCode;

use crate::v774_hud::{MENU_HOTBAR_FIRST, SlotIcon, draw_stack};

const PANEL_WIDTH: f32 = 194.0;
const PANEL_HEIGHT: f32 = 142.0;
const CELL: f32 = 18.0;
const COLUMNS: usize = 9;
const ROWS: usize = 5;
const GRID_X: f32 = 8.0;
const GRID_Y: f32 = 22.0;
const HOTBAR_Y: f32 = 118.0;
const BAR_X: f32 = GRID_X + COLUMNS as f32 * CELL + 4.0;
const BAR_WIDTH: f32 = 12.0;
const BAR_HEIGHT: f32 = ROWS as f32 * CELL;
const BAR_MIN_THUMB: f32 = 16.0;
const SEARCH_X: f32 = GRID_X;
const SEARCH_Y: f32 = 6.0;
const SEARCH_WIDTH: f32 = COLUMNS as f32 * CELL;
const SEARCH_HEIGHT: f32 = 12.0;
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
    Bar,
    Panel,
    Outside,
}

struct Entry {
    id: i32,
    label: String,
    search: String,
}

pub struct Creative {
    entries: Vec<Entry>,
    shown: Vec<usize>,
    query: String,
    typing: bool,
    scroll: usize,
    dragging: bool,
    cursor: Slot,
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
                    search: format!("{} {path}", label.to_lowercase()),
                    label,
                })
            })
            .collect();
        let shown = (0..entries.len()).collect();
        Self {
            entries,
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
        (BAR_HEIGHT * ROWS as f32 / rows).clamp(BAR_MIN_THUMB, BAR_HEIGHT)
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

    fn refilter(&mut self) {
        let query = self.query.trim().to_lowercase();
        self.shown = (0..self.entries.len())
            .filter(|&index| self.entries[index].search.contains(&query))
            .collect();
        self.scroll = 0;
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
        if !inside((x, y), 0.0, 0.0, PANEL_WIDTH, PANEL_HEIGHT) {
            return Hit::Outside;
        }
        if inside((x, y), SEARCH_X, SEARCH_Y, SEARCH_WIDTH, SEARCH_HEIGHT) {
            return Hit::Search;
        }
        if inside((x, y), BAR_X, GRID_Y, BAR_WIDTH, BAR_HEIGHT) {
            return Hit::Bar;
        }
        let column = ((x - GRID_X) / CELL).floor();
        if (0.0..COLUMNS as f32).contains(&column) {
            if inside((x, y), GRID_X, GRID_Y, COLUMNS as f32 * CELL, BAR_HEIGHT) {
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
        let id = self.entries[self.shown[index]].id;
        let max = max_stack_size(items, id);
        if shift {
            return match hotbar.iter().take(HOTBAR_SLOTS).position(Slot::is_empty) {
                Some(column) => vec![(hotbar_menu(column), stack(id, max))],
                None => Vec::new(),
            };
        }
        let held =
            (self.cursor.item_id == id && !self.cursor.is_empty()).then_some(self.cursor.count);
        let count = match (button, held) {
            (BUTTON_RIGHT, Some(count)) => (count + 1).min(max),
            (BUTTON_RIGHT, None) => 1,
            _ => max,
        };
        self.cursor = stack(id, count);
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
    pub fn grid_icons(&self, icon_for: &mut dyn FnMut(i32) -> SlotIcon) -> Vec<SlotIcon> {
        self.shown
            .iter()
            .skip(self.scroll * COLUMNS)
            .take(ROWS * COLUMNS)
            .map(|&index| icon_for(self.entries[index].id))
            .collect()
    }

    pub fn draw(
        &self,
        ui: &mut Ui,
        mouse: (f32, f32),
        grid: &[SlotIcon],
        hotbar: &[SlotIcon],
        cursor: SlotIcon,
    ) {
        let size = ui.size();
        let (ox, oy) = origin(size.0, size.1);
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
        self.draw_search(ui, ox, oy);
        let hit = self.hit(mouse, size);
        for row in 0..ROWS {
            for column in 0..COLUMNS {
                let (x, y) = (
                    ox + GRID_X + column as f32 * CELL,
                    oy + GRID_Y + row as f32 * CELL,
                );
                draw_cell(ui, x, y);
                if let Some(icon) = grid.get(row * COLUMNS + column) {
                    draw_stack(ui, x + 1.0, y + 1.0, *icon);
                }
            }
        }
        for (column, icon) in hotbar.iter().take(HOTBAR_SLOTS).enumerate() {
            let (x, y) = (ox + GRID_X + column as f32 * CELL, oy + HOTBAR_Y);
            draw_cell(ui, x, y);
            draw_stack(ui, x + 1.0, y + 1.0, *icon);
            if hit == Hit::Hotbar(column) {
                ui.rect(x, y, CELL, CELL, rgba(0xffffff, 0.35), 0.0);
            }
        }
        self.draw_bar(ui, ox, oy);
        if let Hit::Grid(index) = hit {
            let cell = index - self.scroll * COLUMNS;
            let (x, y) = (
                ox + GRID_X + (cell % COLUMNS) as f32 * CELL,
                oy + GRID_Y + (cell / COLUMNS) as f32 * CELL,
            );
            ui.rect(x, y, CELL, CELL, rgba(0xffffff, 0.35), 0.0);
            self.draw_tooltip(ui, mouse, &self.entries[self.shown[index]].label);
        }
        draw_stack(ui, mouse.0 - 8.0, mouse.1 - 8.0, cursor);
    }

    fn draw_search(&self, ui: &mut Ui, ox: f32, oy: f32) {
        let (x, y) = (ox + SEARCH_X, oy + SEARCH_Y);
        ui.rect(x, y, SEARCH_WIDTH, SEARCH_HEIGHT, rgba(0x000000, 0.6), 0.0);
        let border = if self.typing { 0xffffff } else { 0x555555 };
        ui.stroke(x, y, SEARCH_WIDTH, SEARCH_HEIGHT, rgb(border), 0.0, 1.0);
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

    fn draw_bar(&self, ui: &mut Ui, ox: f32, oy: f32) {
        let (x, y) = (ox + BAR_X, oy + GRID_Y);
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

fn draw_cell(ui: &mut Ui, x: f32, y: f32) {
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
        assert_eq!(creative.entries.len(), 99);
        assert_eq!(creative.entries[0].id, 1);
        assert_eq!(creative.entries[0].label, "Item 001");
        assert_eq!(creative.total_rows(), 11);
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
            (ox + 20.0, oy + 10.0),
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
    fn the_screen_draws_the_panel_cells_and_the_held_stack() {
        let (creative, _) = creative(100);
        let icon = SlotIcon {
            rgb: 0x808080,
            count: 1,
            slot: None,
        };
        let grid = creative.grid_icons(&mut |_| icon);
        assert_eq!(grid.len(), ROWS * COLUMNS);
        let mut ui = Ui::new();
        ui.begin(1280, 720, 3.0);
        let bare = {
            creative.draw(
                &mut ui,
                (0.0, 0.0),
                &[],
                &[SlotIcon::EMPTY; 9],
                SlotIcon::EMPTY,
            );
            ui.vertex_count()
        };
        let mut ui = Ui::new();
        ui.begin(1280, 720, 3.0);
        creative.draw(&mut ui, (0.0, 0.0), &grid, &[icon; 9], icon);
        assert_eq!(
            (ui.vertex_count() - bare) / 4,
            grid.len() + 9 + 1,
            "one quad per item icon, hotbar icon and the cursor stack"
        );
    }
}
