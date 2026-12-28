use std::ops::Range;
use std::sync::Arc;

use mako_assets::{GUI_BACKGROUND, Image, ResourcePack, VersionJar, decode_png};
use mako_render::{Ui, rgb, rgba};

use crate::chat::{self, Format, Span, Translations};
use crate::font::{BitmapFont, LINE};
use crate::importer::{PACK_ICON_BASE, PACK_ICON_SLOTS};
use crate::text::{draw_spans, spans_width, wrap_spans};
use crate::widgets::{self, BUTTON_H, List, Rect};

pub const PACK_ICON_X: u32 = 128;
pub const PACK_ICON_Y: u32 = 288;
pub const PACK_ICON_WIDTH: u32 = 128;
pub const PACK_ICON_HEIGHT: u32 = 224;
const CONTROLS_HEIGHT: u32 = 64;
const ICON_ROWS_HEIGHT: u32 = PACK_ICON_HEIGHT - CONTROLS_HEIGHT;

const ICON: f32 = 32.0;
const SLOT_ICONS: usize = PACK_ICON_SLOTS as usize;
const ROW: f32 = 36.0;
const LIST_TOP: f32 = 32.0;
const ENTRY_TOP: f32 = 44.0;
const DOWNLOAD_W: f32 = 104.0;
const WHITE: u32 = 0xffffff;
const GRAY: u32 = 0x808080;

pub struct PackEntry {
    pub name: String,
    pub description: String,
    pub format: u32,
    pub icon: Option<Arc<Image>>,
}

impl From<&ResourcePack> for PackEntry {
    fn from(pack: &ResourcePack) -> Self {
        Self {
            name: pack.name.clone(),
            description: pack.description.clone(),
            format: pack.format,
            icon: pack.icon.clone(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackAction {
    None,
    Click,
    OpenFolder,
    Download,
    Done,
}

pub struct PackMenu {
    entries: Vec<PackEntry>,
    descriptions: Vec<Vec<Span>>,
    columns: [Vec<usize>; 2],
    default_icon: Option<Image>,
    fallback_icon: Option<Image>,
    controls: Option<Image>,
    cursor: (f32, f32),
    scroll: [f32; 2],
    drag: Option<(usize, f32, f32)>,
    confirm: Option<usize>,
    error: Option<String>,
}

impl PackMenu {
    pub fn new(entries: Vec<PackEntry>, selected: &[String]) -> Self {
        let mut available: Vec<_> = (0..entries.len()).collect();
        let mut active = Vec::new();
        for name in selected {
            if let Some(i) = available.iter().position(|&i| entries[i].name == *name) {
                active.push(available.remove(i));
            }
        }
        let descriptions = entries
            .iter()
            .map(|entry| chat::legacy(limit_text(&entry.description), rgb(GRAY)))
            .collect();
        Self {
            entries,
            descriptions,
            columns: [available, active],
            default_icon: None,
            fallback_icon: None,
            controls: None,
            cursor: (-1.0, -1.0),
            scroll: [0.0; 2],
            drag: None,
            confirm: None,
            error: None,
        }
    }

    pub fn load_vanilla_art(&mut self, jar: &mut VersionJar) {
        let mut read_png = |path| {
            jar.read(path)
                .ok()
                .and_then(|bytes| decode_png(&bytes).ok())
        };
        self.default_icon = read_png("pack.png");
        self.fallback_icon = read_png("assets/minecraft/textures/misc/unknown_pack.png");
        self.controls = read_png("assets/minecraft/textures/gui/resource_packs.png")
            .filter(|image| image.width == image.height && image.width % 256 == 0);
    }

    pub fn selected(&self) -> Vec<String> {
        self.columns[1]
            .iter()
            .map(|&i| self.entries[i].name.clone())
            .collect()
    }

    pub fn set_error(&mut self, error: String) {
        self.error = Some(error);
    }

    /// `true` when a scrollbar drag brought other rows into view.
    pub fn set_cursor(&mut self, cursor: (f32, f32), size: (f32, f32)) -> bool {
        self.cursor = cursor;
        let Some((column, mouse_y, scroll)) = self.drag else {
            return false;
        };
        let list = self.list(size, column);
        let Some(thumb) = list.scrollbar_thumb() else {
            return false;
        };
        let track = list.bottom - list.top - thumb;
        let next = list.clamp(scroll + (cursor.1 - mouse_y) * list.max_scroll() / track);
        let shown = self.visible(size, column);
        self.scroll[column] = next;
        // The caller redraws the picture sheet, which only depends on which rows show.
        self.visible(size, column) != shown
    }

    pub fn release(&mut self) {
        self.drag = None;
    }

    pub fn cancel_confirmation(&mut self) -> bool {
        self.confirm.take().is_some()
    }

    fn columns((w, _): (f32, f32)) -> (f32, [f32; 2]) {
        let cx = (w / 2.0).floor();
        let width = (cx - 4.0).clamp(0.0, 200.0);
        (width, [cx - 4.0 - width, cx + 4.0])
    }

    fn list(&self, size: (f32, f32), column: usize) -> List {
        let (width, x) = Self::columns(size);
        List {
            top: ENTRY_TOP,
            bottom: (size.1.floor() - 50.0).max(ENTRY_TOP),
            slot: ROW,
            rows: self.columns[column].len() + column,
            bar_x: x[column] + width - 6.0,
            lead: 0.0,
        }
    }

    fn column_at(&self, size: (f32, f32)) -> Option<usize> {
        let (width, xs) = Self::columns(size);
        xs.iter().position(|&x| {
            Rect::new(x, LIST_TOP, width, self.list(size, 0).bottom - LIST_TOP)
                .contains(self.cursor)
        })
    }

    fn visible(&self, size: (f32, f32), column: usize) -> Range<usize> {
        let list = self.list(size, column);
        if list.bottom <= list.top {
            return 0..0;
        }
        let first_y = list.row_y(0, list.clamp(self.scroll[column]));
        let first = ((list.top - first_y - ICON) / ROW).floor() as isize + 1;
        let end = ((list.bottom - first_y) / ROW).ceil() as usize;
        first.max(0) as usize..end.min(list.rows)
    }

    fn download_button((w, _): (f32, f32)) -> Rect {
        Rect::new(
            (w.floor() - DOWNLOAD_W - 6.0).max(0.0),
            6.0,
            DOWNLOAD_W,
            BUTTON_H,
        )
    }

    pub fn refresh(&mut self, entries: Vec<PackEntry>, enable: &str) {
        let mut selected = self.selected();
        if !selected.iter().any(|name| name == enable)
            && entries.iter().any(|e| e.name == enable && e.format == 1)
        {
            selected.insert(0, enable.to_string());
        }
        let fresh = Self::new(entries, &selected);
        self.entries = fresh.entries;
        self.descriptions = fresh.descriptions;
        self.columns = fresh.columns;
        self.scroll[1] = 0.0;
        self.confirm = None;
        self.error = None;
    }

    fn buttons((w, h): (f32, f32)) -> [Rect; 2] {
        buttons_gap(w, h.floor() - 48.0, 4.0)
    }

    fn row_rect(&self, size: (f32, f32), column: usize, row: usize) -> Rect {
        let (width, x) = Self::columns(size);
        let list = self.list(size, column);
        Rect::new(
            x[column] + 2.0,
            list.row_y(row, list.clamp(self.scroll[column])) + 1.0,
            width - 8.0,
            ICON,
        )
    }

    pub fn wheel(&mut self, notches: i32, size: (f32, f32)) {
        if self.confirm.is_none()
            && let Some(column) = self.column_at(size)
        {
            let list = self.list(size, column);
            self.scroll[column] = list.wheel(self.scroll[column], notches);
        }
    }

    fn add(&mut self, row: usize) {
        let pack = self.columns[0].remove(row);
        self.columns[1].insert(0, pack);
        self.error = None;
    }

    pub fn press(&mut self, size: (f32, f32)) -> PackAction {
        if let Some(row) = self.confirm {
            if let Some(accepted) = answer(size, self.cursor) {
                self.confirm = None;
                if accepted {
                    self.add(row);
                    self.clamp_scroll(size);
                }
                return PackAction::Click;
            }
            return PackAction::None;
        }
        if Self::download_button(size).contains(self.cursor) {
            return PackAction::Download;
        }
        let [folder, done] = Self::buttons(size);
        if folder.contains(self.cursor) {
            return PackAction::OpenFolder;
        }
        if done.contains(self.cursor) {
            return PackAction::Done;
        }
        let Some(column) = self.column_at(size) else {
            return PackAction::None;
        };
        let list = self.list(size, column);
        if self.cursor.0 >= list.bar_x
            && list.holds(self.cursor.1)
            && list.scrollbar_thumb().is_some()
        {
            self.drag = Some((column, self.cursor.1, list.clamp(self.scroll[column])));
            return PackAction::Click;
        }
        if !list.holds(self.cursor.1) {
            return PackAction::None;
        }
        let Some(row) = self.visible(size, column).find(|&row| {
            let rect = self.row_rect(size, column, row);
            Rect::new(rect.x, rect.y, ICON, ICON).contains(self.cursor)
        }) else {
            return PackAction::None;
        };
        let Some(&entry) = self.columns[column].get(row) else {
            return PackAction::None;
        };
        let rect = self.row_rect(size, column, row);
        if column == 0 {
            if self.entries[entry].format == 1 {
                self.add(row);
            } else {
                self.confirm = Some(row);
            }
        } else if self.cursor.0 < rect.x + ICON / 2.0 {
            let pack = self.columns[1].remove(row);
            self.columns[0].push(pack);
            self.error = None;
        } else {
            let up = self.cursor.1 < rect.y + ICON / 2.0;
            let Some(other) = (if up {
                row.checked_sub(1)
            } else {
                Some(row + 1)
            })
            .filter(|&i| i < self.columns[1].len()) else {
                return PackAction::None;
            };
            self.columns[1].swap(row, other);
            self.error = None;
        }
        self.clamp_scroll(size);
        PackAction::Click
    }

    fn clamp_scroll(&mut self, size: (f32, f32)) {
        for column in 0..2 {
            self.scroll[column] = self.list(size, column).clamp(self.scroll[column]);
        }
    }

    fn icons(&self, size: (f32, f32)) -> (u32, impl Iterator<Item = (usize, usize)> + use<>) {
        let [left, right] = [self.visible(size, 0), self.visible(size, 1)];
        let count = (left.len() + right.len()).saturating_sub(SLOT_ICONS);
        let cell = [32, 16, 8, 4, 2, 1]
            .into_iter()
            .find(|&cell| count <= (PACK_ICON_WIDTH / cell * (ICON_ROWS_HEIGHT / cell)) as usize)
            .unwrap_or(1);
        (
            cell,
            left.map(|row| (0, row)).chain(right.map(|row| (1, row))),
        )
    }

    fn icon(&self, column: usize, row: usize) -> Option<&Image> {
        match self.columns[column].get(row) {
            Some(&i) => self.entries[i]
                .icon
                .as_deref()
                .or(self.default_icon.as_ref())
                .or(self.fallback_icon.as_ref()),
            None => self.default_icon.as_ref().or(self.fallback_icon.as_ref()),
        }
    }

    /// The pictures of the first visible entries, one texture each at their own size (up to 128x128), like the real
    /// client draws a pack's `pack.png`; the rest share the small sheet from `icon_sheet`.
    pub fn icon_slots(&self, size: (f32, f32)) -> Vec<(u16, Image)> {
        let (_, rows) = self.icons(size);
        rows.take(SLOT_ICONS)
            .enumerate()
            .filter_map(|(i, (column, row))| {
                let image = self.icon(column, row)?;
                let side = if image.width >= 128 && image.height >= 128 {
                    128
                } else {
                    64
                };
                Some((
                    PACK_ICON_BASE + i as u16,
                    Image {
                        width: side,
                        height: side,
                        rgba: scaled(image, side),
                    },
                ))
            })
            .collect()
    }

    pub fn icon_sheet(&self, size: (f32, f32)) -> Image {
        let (cell, rows) = self.icons(size);
        let mut rgba = vec![0; (PACK_ICON_WIDTH * PACK_ICON_HEIGHT * 4) as usize];
        for (i, (column, row)) in rows.skip(SLOT_ICONS).enumerate() {
            let Some(image) = self.icon(column, row) else {
                continue;
            };
            let [tx, ty] = icon_offset(i, cell);
            if ty + cell > ICON_ROWS_HEIGHT {
                break;
            }
            for y in 0..cell {
                for x in 0..cell {
                    let sx = x * image.width / cell;
                    let sy = y * image.height / cell;
                    let from = ((sy * image.width + sx) * 4) as usize;
                    let to = (((ty + y) * PACK_ICON_WIDTH + tx + x) * 4) as usize;
                    if let Some(pixel) = image.rgba.get(from..from + 4) {
                        rgba[to..to + 4].copy_from_slice(pixel);
                    }
                }
            }
        }
        if let Some(art) = &self.controls {
            let scale = art.width / 256;
            for y in 0..CONTROLS_HEIGHT {
                for x in 0..PACK_ICON_WIDTH {
                    let from = (((y * scale) * art.width + x * scale) * 4) as usize;
                    let to = (((ICON_ROWS_HEIGHT + y) * PACK_ICON_WIDTH + x) * 4) as usize;
                    rgba[to..to + 4].copy_from_slice(&art.rgba[from..from + 4]);
                }
            }
        }
        Image {
            width: PACK_ICON_WIDTH,
            height: PACK_ICON_HEIGHT,
            rgba,
        }
    }

    fn arrow(&self, ui: &mut Ui, rect: Rect, arrow: Arrow, hot: bool) {
        if self.controls.is_some() {
            let u = PACK_ICON_X as f32 + arrow as u8 as f32 * ICON;
            let v = (PACK_ICON_Y + ICON_ROWS_HEIGHT) as f32 + if hot { ICON } else { 0.0 };
            ui.sprite(rect.x, rect.y, ICON, ICON, [u, v, ICON, ICON], rgb(WHITE));
        } else {
            let (x, y) = (rect.x, rect.y);
            match arrow {
                Arrow::Add => draw_arrow(ui, x + 10.0, y + 5.0, 12, 22, (false, false), hot),
                Arrow::Remove => draw_arrow(ui, x + 2.0, y + 5.0, 12, 22, (false, true), hot),
                Arrow::Up => draw_arrow(ui, x + 17.0, y + 5.0, 13, 7, (true, true), hot),
                Arrow::Down => draw_arrow(ui, x + 17.0, y + 19.0, 13, 7, (true, false), hot),
            }
        }
    }

    fn draw_entry(
        &self,
        ui: &mut Ui,
        font: &BitmapFont,
        lang: &Translations,
        (column, row): (usize, usize),
        tex: Tex,
    ) {
        let size = ui.size();
        let rect = self.row_rect(size, column, row);
        let entry = self.columns[column].get(row).map(|&i| &self.entries[i]);
        let incompatible = entry.is_some_and(|e| e.format != 1);
        let hover = self.confirm.is_none()
            && self.list(size, column).holds(self.cursor.1)
            && rect.contains(self.cursor);
        let icon_rect = Rect::new(rect.x, rect.y, ICON, ICON);
        if incompatible {
            ui.rect(
                rect.x - 1.0,
                rect.y - 1.0,
                rect.w,
                ICON + 2.0,
                rgb(0x770000),
                0.0,
            );
        }
        match tex {
            Tex::Slot(slot) if self.icon(column, row).is_some() => {
                ui.icon(rect.x, rect.y, ICON, ICON, slot, rgb(WHITE));
            }
            Tex::Sheet(src) if self.icon(column, row).is_some() => {
                ui.sprite(rect.x, rect.y, ICON, ICON, src, rgb(WHITE));
            }
            _ => ui.sprite(
                rect.x,
                rect.y,
                ICON,
                ICON,
                [
                    GUI_BACKGROUND.x as f32,
                    GUI_BACKGROUND.y as f32,
                    GUI_BACKGROUND.size as f32,
                    GUI_BACKGROUND.size as f32,
                ],
                rgb(WHITE),
            ),
        }
        if entry.is_some() && hover {
            ui.rect(
                rect.x,
                rect.y,
                ICON,
                ICON,
                rgba(0x909090, 160.0 / 255.0),
                0.0,
            );
            let hit = icon_rect.contains(self.cursor);
            if column == 0 {
                self.arrow(ui, rect, Arrow::Add, hit);
            } else {
                let left = self.cursor.0 < rect.x + ICON / 2.0;
                let top = self.cursor.1 < rect.y + ICON / 2.0;
                self.arrow(ui, rect, Arrow::Remove, hit && left);
                if row > 0 {
                    self.arrow(ui, rect, Arrow::Up, hit && !left && top);
                }
                if row + 1 < self.columns[1].len() {
                    self.arrow(ui, rect, Arrow::Down, hit && !left && !top);
                }
            }
        }
        let (name, description) = if incompatible && hover {
            let pack = entry.map_or(1, |e| e.format);
            (
                translated(lang, "resourcePack.incompatible", "Incompatible"),
                Some(incompatible_text(lang, pack, false)),
            )
        } else {
            (
                entry.map_or(
                    translated(lang, "resourcePack.default.name", "Default"),
                    |e| &e.name,
                ),
                entry.is_none().then(|| {
                    translated(
                        lang,
                        "resourcePack.default.description",
                        "The default look of Minecraft",
                    )
                }),
            )
        };
        let x = rect.x + ICON + 2.0;
        let max = (rect.w - ICON - 2.0).max(1.0);
        let name = chat::legacy(name, rgb(WHITE));
        if let Some(line) = wrap_spans(font, &name, max).first() {
            draw_spans(font, ui, (x, rect.y + 1.0), line, 1.0, true);
        }
        let fallback;
        let description = if let Some(description) = description {
            fallback = chat::legacy(limit_text(description), rgb(GRAY));
            &fallback
        } else {
            &self.descriptions[self.columns[column][row]]
        };
        for (i, line) in wrap_spans(font, description, max)
            .iter()
            .take(2)
            .enumerate()
        {
            draw_spans(
                font,
                ui,
                (x, rect.y + 12.0 + i as f32 * LINE),
                line,
                1.0,
                true,
            );
        }
    }

    pub fn draw(&self, ui: &mut Ui, font: &BitmapFont, lang: &Translations) {
        if let Some(row) = self.confirm {
            widgets::background(ui);
            draw_question(
                ui,
                font,
                lang,
                translated(
                    lang,
                    "resourcePack.incompatible.confirm.title",
                    "Are you sure you want to load this resource pack?",
                ),
                incompatible_text(lang, self.entries[self.columns[0][row]].format, true),
                self.cursor,
            );
            return;
        }
        let size = ui.size();
        let (width, xs) = Self::columns(size);
        let cx = (size.0 / 2.0).floor();
        let bottom = self.list(size, 0).bottom;
        widgets::background(ui);
        for x in xs {
            ui.rect(
                x,
                LIST_TOP,
                width,
                bottom - LIST_TOP,
                rgba(0x000000, 0.5),
                0.0,
            );
        }
        let (cell, rows) = self.icons(size);
        for (i, (column, row)) in rows.enumerate() {
            if i < SLOT_ICONS {
                self.draw_entry(
                    ui,
                    font,
                    lang,
                    (column, row),
                    Tex::Slot(PACK_ICON_BASE + i as u16),
                );
                continue;
            }
            let [x, y] = icon_offset(i - SLOT_ICONS, cell);
            if y + cell > ICON_ROWS_HEIGHT {
                break;
            }
            self.draw_entry(
                ui,
                font,
                lang,
                (column, row),
                Tex::Sheet([
                    (PACK_ICON_X + x) as f32,
                    (PACK_ICON_Y + y) as f32,
                    cell as f32,
                    cell as f32,
                ]),
            );
        }
        widgets::background_band(ui, 0.0, ENTRY_TOP);
        widgets::background_band(ui, bottom, size.1);
        for (column, key, label) in [
            (
                0,
                "resourcePack.available.title",
                "Available Resource Packs",
            ),
            (1, "resourcePack.selected.title", "Selected Resource Packs"),
        ] {
            let x = xs[column];
            ui.rect(x, LIST_TOP, width, ENTRY_TOP - LIST_TOP, rgba(0, 0.5), 0.0);
            let title = fitted(font, translated(lang, key, label), width);
            let center = x + width / 2.0;
            // bold and underlined like the real list headers
            let bold = Format {
                bold: true,
                underline: true,
                ..Format::default()
            };
            let title_width = font.width_styled(title, true);
            font.draw_styled(
                ui,
                ((center - title_width / 2.0).round() + 2.0, 35.0),
                title,
                rgb(WHITE),
                1.0,
                false,
                bold,
            );
            let list = self.list(size, column);
            ui.rect(x, bottom - 2.0, width, 2.0, rgba(0, 0.65), 0.0);
            list.draw_scrollbar(ui, list.clamp(self.scroll[column]));
        }
        font.draw_centered(
            ui,
            cx,
            16.0,
            fitted(
                font,
                translated(lang, "resourcePack.title", "Select Resource Packs"),
                (size.0 - 2.0 * (DOWNLOAD_W + 8.0)).clamp(60.0, size.0 - 8.0),
            ),
            rgb(WHITE),
        );
        let download = Self::download_button(size);
        widgets::button(
            ui,
            font,
            download,
            fitted(font, "Download packs", download.w - 4.0),
            true,
            self.cursor,
        );
        let [folder, done] = Self::buttons(size);
        widgets::button(
            ui,
            font,
            folder,
            fitted(
                font,
                translated(lang, "resourcePack.openFolder", "Open resource pack folder"),
                folder.w - 4.0,
            ),
            true,
            self.cursor,
        );
        widgets::button(
            ui,
            font,
            done,
            fitted(font, translated(lang, "gui.done", "Done"), done.w - 4.0),
            true,
            self.cursor,
        );
        font.draw_centered(
            ui,
            cx - 77.0,
            folder.y + BUTTON_H + 2.0,
            fitted(
                font,
                translated(
                    lang,
                    "resourcePack.folderInfo",
                    "(Place resource pack files here)",
                ),
                folder.w + 20.0,
            ),
            rgb(GRAY),
        );
        if let Some(error) = &self.error {
            let spans = [Span {
                text: error.clone(),
                color: rgb(0xff5555),
                format: Format::default(),
            }];
            for (i, line) in wrap_spans(font, &spans, (size.0 - 12.0).max(1.0))
                .iter()
                .take(2)
                .enumerate()
            {
                let x = (cx - spans_width(font, line) / 2.0).round();
                draw_spans(
                    font,
                    ui,
                    (x, size.1 - 18.0 + i as f32 * LINE),
                    line,
                    1.0,
                    true,
                );
            }
        }
    }

    #[cfg(feature = "dev")]
    pub fn demo() -> Self {
        let make_icon = |colors: [[u8; 4]; 3]| {
            let mut rgba = Vec::new();
            for y in 0..16 {
                for x in 0..16 {
                    let color = match (x, y) {
                        (2..=13, 7..=8) | (7..=8, 2..=13) => colors[2],
                        _ => colors[(x / 4 + y / 4) % 2],
                    };
                    rgba.extend(color);
                }
            }
            Some(Arc::new(Image {
                width: 16,
                height: 16,
                rgba,
            }))
        };
        let entries = [
            (
                "Slate.zip",
                "Cool stone and darker ores",
                [[42, 73, 95, 255], [53, 94, 125, 255], [149, 207, 233, 255]],
            ),
            (
                "Paper Menus",
                "A quieter look for menus",
                [[110, 65, 45, 255], [146, 86, 59, 255], [241, 189, 130, 255]],
            ),
            (
                "Spruce Palette",
                "§aForest colors for the Overworld",
                [[37, 67, 48, 255], [45, 86, 58, 255], [167, 199, 125, 255]],
            ),
        ]
        .into_iter()
        .map(|(name, description, colors)| PackEntry {
            name: name.into(),
            description: description.into(),
            format: 1,
            icon: make_icon(colors),
        })
        .collect();
        Self::new(entries, &["Spruce Palette".into()])
    }
}

/// `image` at `side` x `side`, nearest pixel. A picture that already has that size is only copied.
fn scaled(image: &Image, side: u32) -> Vec<u8> {
    let bytes = (side * side * 4) as usize;
    if image.width == side && image.height == side && image.rgba.len() == bytes {
        return image.rgba.clone();
    }
    let mut rgba = Vec::with_capacity(bytes);
    for y in 0..side {
        let row = (y * image.height / side) * image.width;
        for x in 0..side {
            let from = ((row + x * image.width / side) * 4) as usize;
            rgba.extend_from_slice(image.rgba.get(from..from + 4).unwrap_or(&[0; 4]));
        }
    }
    rgba
}

fn icon_offset(i: usize, cell: u32) -> [u32; 2] {
    let across = PACK_ICON_WIDTH / cell;
    [(i as u32 % across) * cell, (i as u32 / across) * cell]
}

#[derive(Clone, Copy)]
enum Tex {
    Slot(u16),
    Sheet([f32; 4]),
}

#[derive(Clone, Copy)]
enum Arrow {
    Add,
    Remove,
    Down,
    Up,
}

fn draw_arrow(
    ui: &mut Ui,
    x: f32,
    y: f32,
    width: i32,
    height: i32,
    (vertical, reverse): (bool, bool),
    hot: bool,
) {
    let (length, base) = if vertical {
        (height, width)
    } else {
        (width, height)
    };
    for i in 0..length {
        let at = if reverse { length - 1 - i } else { i };
        let inset = i * base / (2 * (length - 1));
        let span = (base - 2 * inset).max(1) as f32;
        let (a, b) = (at as f32, inset as f32);
        let rect = if vertical {
            (x + b, y + a, span, 1.0)
        } else {
            (x + a, y + b, 1.0, span)
        };
        let (x, y, w, h) = rect;
        ui.rect(x, y, w, h, rgb(if hot { WHITE } else { 0xb0b0b0 }), 0.0);
    }
}

pub(crate) fn fitted<'a>(font: &BitmapFont, text: &'a str, max: f32) -> &'a str {
    let mut width = 0.0;
    let end = text.char_indices().find_map(|(i, c)| {
        width += font.char_advance(c);
        (width > max || c == '\n' || c == '\r').then_some(i)
    });
    &text[..end.unwrap_or(text.len())]
}

fn limit_text(text: &str) -> &str {
    let end = text.char_indices().nth(512).map_or(text.len(), |(i, _)| i);
    &text[..end]
}

fn translated<'a>(lang: &'a Translations, key: &str, fallback: &'a str) -> &'a str {
    lang.get(key).unwrap_or(fallback)
}

fn incompatible_text(lang: &Translations, format: u32, confirm: bool) -> &str {
    match (format == 0, confirm) {
        (true, false) => translated(
            lang,
            "resourcePack.incompatible.old",
            "(Made for an older version of Minecraft)",
        ),
        (false, false) => translated(
            lang,
            "resourcePack.incompatible.new",
            "(Made for a newer version of Minecraft)",
        ),
        (true, true) => translated(
            lang,
            "resourcePack.incompatible.confirm.old",
            "This resource pack was made for an older version of Minecraft and may no longer work correctly.",
        ),
        (false, true) => translated(
            lang,
            "resourcePack.incompatible.confirm.new",
            "This resource pack was made for a newer version of Minecraft and may no longer work correctly.",
        ),
    }
}

fn buttons(w: f32, y: f32) -> [Rect; 2] {
    buttons_gap(w, y, 5.0)
}

/// Two buttons side by side with `gap` pixels from the centre line (5 on the question screen,
/// 4 on the pack lists, measured against the real client).
fn buttons_gap(w: f32, y: f32, gap: f32) -> [Rect; 2] {
    let cx = (w / 2.0).floor();
    let width = (cx - gap).clamp(0.0, 150.0);
    [
        Rect::new(cx - width - gap, y, width, BUTTON_H),
        Rect::new(cx + gap, y, width, BUTTON_H),
    ]
}

fn question_buttons((w, h): (f32, f32)) -> [Rect; 2] {
    buttons(w, (h / 6.0).floor() + 96.0)
}

fn answer(size: (f32, f32), cursor: (f32, f32)) -> Option<bool> {
    let [yes, no] = question_buttons(size);
    if yes.contains(cursor) {
        Some(true)
    } else if no.contains(cursor) {
        Some(false)
    } else {
        None
    }
}

fn draw_question(
    ui: &mut Ui,
    font: &BitmapFont,
    lang: &Translations,
    title: &str,
    body: &str,
    cursor: (f32, f32),
) {
    let size = ui.size();
    let cx = (size.0 / 2.0).floor();
    let max = (size.0 - 26.0).max(1.0);
    let [yes, no] = question_buttons(size);
    let title = wrap_spans(font, &chat::legacy(limit_text(title), rgb(WHITE)), max);
    let mut y = 70.0_f32.min(yes.y - 40.0);
    for line in title.iter().take(3) {
        let x = (cx - spans_width(font, line) / 2.0).round();
        draw_spans(font, ui, (x, y), line, 1.0, true);
        y += LINE;
    }
    y += 20.0 - LINE;
    let body = wrap_spans(font, &chat::legacy(limit_text(body), rgb(WHITE)), max);
    for line in &body {
        if y >= yes.y - LINE {
            break;
        }
        let x = (cx - spans_width(font, line) / 2.0).round();
        draw_spans(font, ui, (x, y), line, 1.0, true);
        y += LINE;
    }
    widgets::button(
        ui,
        font,
        yes,
        fitted(font, translated(lang, "gui.yes", "Yes"), yes.w - 4.0),
        true,
        cursor,
    );
    widgets::button(
        ui,
        font,
        no,
        fitted(font, translated(lang, "gui.no", "No"), no.w - 4.0),
        true,
        cursor,
    );
}

pub struct PackPrompt {
    cursor: (f32, f32),
}

impl PackPrompt {
    pub fn new() -> Self {
        Self {
            cursor: (-1.0, -1.0),
        }
    }

    pub fn set_cursor(&mut self, cursor: (f32, f32)) {
        self.cursor = cursor;
    }

    pub fn press(&self, size: (f32, f32)) -> Option<bool> {
        answer(size, self.cursor)
    }

    pub fn draw(&self, ui: &mut Ui, font: &BitmapFont, lang: &Translations) {
        widgets::dim(ui);
        draw_question(
            ui,
            font,
            lang,
            translated(
                lang,
                "multiplayer.texturePrompt.line1",
                "This server recommends the use of a custom resource pack.",
            ),
            translated(
                lang,
                "multiplayer.texturePrompt.line2",
                "Would you like to download and install it automagically?",
            ),
            self.cursor,
        );
    }

    pub fn draw_downloading(ui: &mut Ui, font: &BitmapFont, lang: &Translations) {
        widgets::dim(ui);
        let (w, h) = ui.size();
        font.draw_centered(
            ui,
            (w / 2.0).floor(),
            (h / 2.0).floor() - 8.0,
            fitted(
                font,
                translated(
                    lang,
                    "resourcePack.downloading",
                    "Downloading resource pack",
                ),
                w - 8.0,
            ),
            rgb(WHITE),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: (f32, f32) = (426.0, 240.0);

    fn entry(name: &str, color: [u8; 4]) -> PackEntry {
        PackEntry {
            name: name.into(),
            description: "Fixture".into(),
            format: 1,
            icon: Some(Arc::new(Image {
                width: 1,
                height: 1,
                rgba: color.to_vec(),
            })),
        }
    }

    fn click(menu: &mut PackMenu, x: f32, y: f32) -> PackAction {
        menu.set_cursor((x, y), SIZE);
        let action = menu.press(SIZE);
        menu.release();
        action
    }

    #[test]
    fn add_reorder_and_remove_while_default_stays_pinned() {
        let entries = vec![entry("A", [255; 4]), entry("B", [255; 4])];
        let mut menu = PackMenu::new(entries, &["B".into()]);
        assert_eq!(click(&mut menu, 22.0, 52.0), PackAction::Click);
        assert_eq!(menu.selected(), ["A", "B"]);
        assert_eq!(click(&mut menu, 241.0, 70.0), PackAction::Click);
        assert_eq!(menu.selected(), ["B", "A"]);
        assert_eq!(click(&mut menu, 225.0, 52.0), PackAction::Click);
        assert_eq!(menu.selected(), ["A"]);
        assert_eq!(click(&mut menu, 225.0, 88.0), PackAction::None);
        assert_eq!(click(&mut menu, 270.0, 202.0), PackAction::Done);
        assert_eq!(click(&mut menu, 100.0, 202.0), PackAction::OpenFolder);
    }

    #[test]
    fn download_button_opens_the_browser_and_refresh_enables_the_new_pack() {
        let mut menu = PackMenu::new(vec![entry("A", [255; 4])], &["A".into()]);
        assert_eq!(click(&mut menu, 330.0, 14.0), PackAction::Download);
        let mut old = entry("Old", [255; 4]);
        old.format = 2;
        menu.refresh(
            vec![entry("A", [255; 4]), entry("New.zip", [255; 4]), old],
            "New.zip",
        );
        assert_eq!(menu.selected(), ["New.zip", "A"]);
        menu.refresh(
            vec![entry("A", [255; 4]), entry("New.zip", [255; 4])],
            "Missing.zip",
        );
        assert_eq!(menu.selected(), ["New.zip", "A"]);
    }

    #[test]
    fn incompatible_pack_is_selected_only_after_confirmation() {
        let mut pack = entry("A", [255; 4]);
        pack.format = 2;
        let mut menu = PackMenu::new(vec![pack], &[]);
        assert_eq!(click(&mut menu, 22.0, 52.0), PackAction::Click);
        assert!(menu.selected().is_empty());
        assert_eq!(click(&mut menu, 270.0, 144.0), PackAction::Click);
        assert!(menu.selected().is_empty());
        assert_eq!(click(&mut menu, 22.0, 52.0), PackAction::Click);
        assert_eq!(click(&mut menu, 100.0, 144.0), PackAction::Click);
        assert_eq!(menu.selected(), ["A"]);
    }

    #[test]
    fn wheel_scrolls_only_the_column_under_the_pointer() {
        let entries = (0..20)
            .map(|n| entry(&n.to_string(), [n, 0, 0, 255]))
            .collect();
        let selected: Vec<_> = (10..20).map(|n| n.to_string()).collect();
        let mut menu = PackMenu::new(entries, &selected);
        menu.set_cursor((50.0, 90.0), SIZE);
        menu.wheel(-4, SIZE);
        assert_eq!(menu.scroll, [72.0, 0.0]);
        let slots = menu.icon_slots(SIZE);
        assert_eq!(&slots[0].1.rgba[..4], &[2, 0, 0, 255]);
        menu.set_cursor((250.0, 90.0), SIZE);
        menu.wheel(-1, SIZE);
        assert_eq!(menu.scroll, [72.0, 18.0]);
        assert_eq!(menu.selected(), selected);
    }

    #[test]
    fn server_prompt_buttons_return_the_explicit_choice() {
        let mut prompt = PackPrompt::new();
        prompt.set_cursor((100.0, 68.0));
        assert_eq!(prompt.press(SIZE), None);
        prompt.set_cursor((100.0, 144.0));
        assert_eq!(prompt.press(SIZE), Some(true));
        prompt.set_cursor((270.0, 144.0));
        assert_eq!(prompt.press(SIZE), Some(false));
    }
}
