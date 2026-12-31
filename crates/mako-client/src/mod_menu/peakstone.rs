use std::collections::HashSet;
use std::time::Instant;

use mako_peakstone::mods::{ModView, Reach};
use mako_render::{Ui, Weight, rgb};
use peakstone_host::Button;

use super::{
    DANGER, GAP, Glyph, Hit, LABEL, ModMenu, Outcome, PRESS_A_KEY, Page, SEARCH_H, TEXT,
    centered_text, fit, glyph_icon, outline, search,
};
use crate::catalog_icons::CatalogIcons;
use crate::mods::Mods;
use crate::peakstone_mods::{GAME_VERSION, Status, button_label};
use crate::widgets::Rect;

const ROW_H: f32 = 46.0;
const CATALOG_ROW_H: f32 = 54.0;
const TILE: f32 = 36.0;
const LETTER_TILES: [u32; 6] = [0x2f5d8a, 0x3f6f4f, 0x6d4a82, 0x8a5a2f, 0x8a3f4a, 0x2f7276];
const MAX_TAGS: usize = 3;
const ROW_GAP: f32 = 2.0;
const HEAD_H: f32 = 24.0;
const STATE_H: f32 = 64.0;
const ROW_RADIUS: f32 = 5.0;
const BUTTON_W: f32 = 54.0;
const BUTTON_H: f32 = 18.0;
const TOP_BUTTON_W: f32 = 46.0;
const TOP_SEARCH_W: f32 = 170.0;
const BIND_H: f32 = 20.0;
const CHIP_W: f32 = 56.0;
const CHIP_H: f32 = 12.0;
const ESCAPE: Button = Button::Key(41);
const BACKSPACE: Button = Button::Key(42);
const DELETE: Button = Button::Key(76);
/// Right Shift opens and closes the menu, so a mod cannot take it.
const MENU_KEY: Button = Button::Key(229);

/// What the player asked for on the Peakstone page. The game does it and refreshes the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PeakstoneAction {
    Refresh,
    Reload,
    OpenFolder,
    Toggle(String, bool),
    Remove(String, bool),
    Install(String),
    /// Mod id, bind name and the new button (`None` clears it).
    Bind(String, String, Option<Button>),
}

/// The Peakstone page's data: what runs in the game and the catalog, filled by the game.
#[derive(Debug, Default)]
pub struct PeakstoneView {
    pub installed: Vec<Status>,
    pub catalog: Vec<ModView>,
    pub reach: Option<Reach>,
    pub busy: Option<String>,
    pub icons: CatalogIcons,
    action: Option<PeakstoneAction>,
    /// The installed mod and bind waiting for a key.
    capture: Option<(usize, usize)>,
    /// The part of the page a sidebar entry asked for: `true` for the catalog.
    jump: Option<bool>,
    /// The catalog is the part being looked at.
    pub(super) at_catalog: bool,
    opened: Option<Instant>,
}

impl PeakstoneView {
    pub(super) fn cancel_capture(&mut self) {
        self.capture = None;
    }
}

enum Row {
    Head(&'static str, usize),
    Installed(usize),
    Bind(usize, usize),
    Catalog(usize),
    /// An empty or waiting part of the page.
    State {
        title: &'static str,
        detail: &'static str,
        waiting: bool,
    },
}

impl Row {
    fn target(&self) -> Option<search::Target> {
        match *self {
            Self::Installed(i) => Some(search::Target::Installed(i)),
            Self::Catalog(i) => Some(search::Target::Catalog(i)),
            Self::Head(..) | Self::Bind(..) | Self::State { .. } => None,
        }
    }
}

fn catalog_button(view: &ModView) -> Option<(&'static str, bool)> {
    match (&view.installed, &view.version) {
        (None, Some(_)) => Some(("Install", true)),
        (Some(have), Some(newest)) if have != newest => Some(("Update", true)),
        (Some(_), _) => None,
        (None, None) => Some(("No 1.8.9", false)),
    }
}

fn catalog_tags(categories: &[String]) -> Vec<&str> {
    let mut seen = HashSet::new();
    categories
        .iter()
        .map(|c| c.trim())
        .filter(|c| !c.is_empty() && seen.insert(c.to_lowercase()))
        .take(MAX_TAGS)
        .collect()
}

impl ModMenu {
    pub fn peakstone_visible(&self) -> bool {
        self.open && self.page == Page::Peakstone
    }

    pub fn peakstone_view(&mut self) -> &mut PeakstoneView {
        &mut self.peakstone
    }

    pub fn take_peakstone_action(&mut self) -> Option<PeakstoneAction> {
        self.peakstone.action.take()
    }

    pub fn peakstone_capturing(&self) -> bool {
        self.open && self.peakstone.capture.is_some()
    }

    /// A key or mouse button while a Peakstone bind waits for one: the first press sets it, Esc cancels and
    /// Backspace or Delete clears it.
    pub fn peakstone_capture(&mut self, button: Button, pressed: bool) -> Outcome {
        if !pressed || button == MENU_KEY {
            return Outcome::default();
        }
        let Some((i, b)) = self.peakstone.capture.take() else {
            return Outcome::default();
        };
        let chosen = match button {
            ESCAPE => return Outcome::default(),
            BACKSPACE | DELETE => None,
            other => Some(other),
        };
        let Some(status) = self.peakstone.installed.get_mut(i) else {
            return Outcome::default();
        };
        let Some(bind) = status.binds.get_mut(b) else {
            return Outcome::default();
        };
        bind.button = chosen;
        self.peakstone.action = Some(PeakstoneAction::Bind(
            status.id.clone(),
            bind.name.clone(),
            chosen,
        ));
        Outcome {
            click: true,
            ..Outcome::default()
        }
    }

    pub(super) fn open_peakstone(&mut self) {
        self.peakstone.action = Some(PeakstoneAction::Refresh);
        self.peakstone.opened = Some(Instant::now());
    }

    pub(super) fn jump_peakstone(&mut self, catalog: bool) {
        self.peakstone.jump = Some(catalog);
    }

    pub(super) fn peakstone_hit(&mut self, hit: Hit) {
        let view = &self.peakstone;
        let action = match hit {
            Hit::PeakstoneReload => Some(PeakstoneAction::Reload),
            Hit::PeakstoneFolder => Some(PeakstoneAction::OpenFolder),
            Hit::PeakstoneToggle(i) => view
                .installed
                .get(i)
                .map(|s| PeakstoneAction::Toggle(s.id.clone(), !s.enabled)),
            Hit::PeakstoneRemove(i) => view
                .installed
                .get(i)
                .map(|s| PeakstoneAction::Remove(s.id.clone(), s.local)),
            Hit::PeakstoneInstall(i) => view
                .catalog
                .get(i)
                .filter(|m| catalog_button(m).is_some_and(|(_, active)| active))
                .map(|m| PeakstoneAction::Install(m.id.clone())),
            Hit::PeakstoneBind(i, b) => {
                let exists = view.installed.get(i).is_some_and(|s| b < s.binds.len());
                self.peakstone.capture = exists.then_some((i, b));
                return;
            }
            _ => None,
        };
        if self.peakstone.busy.is_none() || matches!(action, Some(PeakstoneAction::Toggle(..))) {
            self.peakstone.action = action;
        }
    }

    fn peakstone_rows(&self) -> Vec<Row> {
        let view = &self.peakstone;
        let installed = view.installed.len();
        let mut rows = vec![Row::Head("Installed", installed)];
        if installed == 0 {
            rows.push(Row::State {
                title: "No Peakstone mods yet",
                detail: "Install one below, or put a .mpk file in the folder and press Reload.",
                waiting: false,
            });
        }
        for (i, status) in view.installed.iter().enumerate() {
            rows.push(Row::Installed(i));
            rows.extend((0..status.binds.len()).map(|b| Row::Bind(i, b)));
        }
        rows.push(Row::Head("Peakstone catalog", view.catalog.len()));
        let state = match view.reach {
            None => Some((
                "Loading the catalog",
                "Asking Peakstone what is there.",
                true,
            )),
            Some(Reach::Unavailable) => Some((
                "The Peakstone catalog opens soon",
                "You can already add your own .mpk files with the Folder button.",
                false,
            )),
            Some(_) if view.catalog.is_empty() => Some((
                "No mods in the catalog yet",
                "Press Reload to look again.",
                false,
            )),
            Some(_) => None,
        };
        rows.extend(state.map(|(title, detail, waiting)| Row::State {
            title,
            detail,
            waiting,
        }));
        rows.extend((0..view.catalog.len()).map(Row::Catalog));
        rows
    }

    pub(super) fn draw_peakstone(&mut self, ui: &mut Ui, body: Rect, mods: &Mods) {
        ui.text(
            body.x + 8.0,
            body.y - 2.0,
            "Peakstone",
            11.5,
            Weight::SemiBold,
            rgb(TEXT),
        );
        ui.text(
            body.x + 8.0,
            body.y - 2.0 + ui.line_height(11.5),
            "Add-on mods for Mako",
            6.2,
            Weight::Regular,
            self.palette.muted,
        );
        let search = Rect::new(
            body.x + body.w - TOP_SEARCH_W,
            body.y,
            TOP_SEARCH_W,
            SEARCH_H,
        );
        self.set_clip(ui, Some(search));
        self.draw_search(ui, search);
        self.set_clip(ui, None);
        let folder = Rect::new(
            search.x - GAP - TOP_BUTTON_W,
            body.y,
            TOP_BUTTON_W,
            SEARCH_H,
        );
        self.quiet_button(ui, folder, Hit::PeakstoneFolder, "Folder");
        let reload = Rect::new(folder.x - TOP_BUTTON_W, body.y, TOP_BUTTON_W, SEARCH_H);
        self.quiet_button(ui, reload, Hit::PeakstoneReload, "Reload");

        let mut top = body.y + SEARCH_H + GAP;
        if let Some(busy) = self.peakstone.busy.clone() {
            ui.text(
                body.x + 2.0,
                top,
                &busy,
                5.2,
                Weight::Regular,
                self.palette.accent_text,
            );
            top += ui.line_height(5.2) + 3.0;
        }
        if self.searching() {
            self.draw_results(
                ui,
                Rect::new(body.x, top, body.w, body.y + body.h - top),
                mods,
            );
            return;
        }
        let list = Rect::new(body.x, top, body.w - 8.0, body.y + body.h - top);
        let rows = self.peakstone_rows();
        let height = |row: &Row| match row {
            Row::Head(..) => HEAD_H,
            Row::Bind(..) => BIND_H,
            Row::State { .. } => STATE_H,
            Row::Catalog(_) => CATALOG_ROW_H,
            _ => ROW_H,
        };
        let content: f32 = rows.iter().map(|r| height(r) + ROW_GAP).sum::<f32>() - ROW_GAP;
        self.list_scroll.set_max(content - list.h);
        let catalog_top: f32 = rows
            .iter()
            .take_while(|row| !matches!(row, Row::Head("Peakstone catalog", _)))
            .map(|row| height(row) + ROW_GAP)
            .sum();
        if let Some(catalog) = self.peakstone.jump.take() {
            self.list_scroll.reset();
            if catalog {
                self.list_scroll.by(catalog_top);
            }
            self.list_scroll.finish();
        }
        let wanted = self.search_target.take();
        if let Some(found) = wanted {
            let above: f32 = rows
                .iter()
                .take_while(|row| row.target() != Some(found))
                .map(|row| height(row) + ROW_GAP)
                .sum();
            self.list_scroll.by(above);
            self.list_scroll.finish();
        }
        let offset = self.list_scroll.offset();
        self.peakstone.at_catalog =
            offset > 0.0 && offset + 1.0 >= catalog_top.min(self.list_scroll.max());
        let point = (self.cursor.0 / ui.scale(), self.cursor.1 / ui.scale());
        let pointed = list.contains(point) && !self.drawer_hover;
        let mut y = list.y - offset;
        self.set_clip(ui, Some(list));
        for row in &rows {
            let h = height(row);
            if y + h >= list.y && y <= list.y + list.h {
                let rect = Rect::new(list.x, y, list.w, h);
                if matches!(row, Row::Installed(_) | Row::Catalog(_) | Row::Bind(..)) {
                    if pointed && rect.contains(point) {
                        ui.rect(
                            rect.x,
                            rect.y,
                            rect.w,
                            rect.h,
                            self.palette.card_hover,
                            ROW_RADIUS,
                        );
                        ui.rect(
                            rect.x,
                            rect.y + 6.0,
                            1.6,
                            h - 12.0,
                            self.palette.accent,
                            0.8,
                        );
                    }
                    ui.rect(
                        rect.x + 8.0,
                        rect.y + h + ROW_GAP / 2.0 - 0.25,
                        rect.w - 16.0,
                        0.5,
                        self.palette.divider,
                        0.0,
                    );
                }
                match row {
                    Row::Head(title, count) => self.peakstone_head(ui, rect, title, *count),
                    Row::State {
                        title,
                        detail,
                        waiting,
                    } => self.peakstone_state(ui, rect, title, detail, *waiting),
                    Row::Installed(i) => self.installed_row(ui, rect, *i),
                    Row::Bind(i, b) => self.bind_row(ui, rect, *i, *b),
                    Row::Catalog(i) => self.catalog_row(ui, rect, *i),
                }
                if let Some(target) = row.target() {
                    self.draw_spot(ui, rect, target);
                }
            }
            y += h + ROW_GAP;
        }
        self.set_clip(ui, None);
        self.scrollbar(
            ui,
            Rect::new(body.x + body.w - 2.5, list.y, 2.5, list.h),
            super::scrollbar::Scroller::List,
            content,
        );
    }

    fn quiet_button(&mut self, ui: &mut Ui, rect: Rect, hit: Hit, label: &str) {
        let hovered = self.is_hovered(hit);
        if self.is_focused(hit) {
            outline(ui, rect, self.palette.accent, 4.0);
        }
        let color = if hovered {
            ui.rect(rect.x, rect.y, rect.w, rect.h, self.palette.control, 4.0);
            rgb(TEXT)
        } else {
            self.palette.muted
        };
        LABEL.centered(ui, rect, label, color);
        self.push(rect, hit);
    }

    fn peakstone_head(&mut self, ui: &mut Ui, rect: Rect, title: &str, count: usize) {
        let y = rect.y + (rect.h - ui.line_height(8.8)) / 2.0 + 1.0;
        let width = ui.text(rect.x + 8.0, y, title, 8.8, Weight::SemiBold, rgb(TEXT));
        let mut digits = [0u8; 4];
        ui.text(
            rect.x + width + 13.0,
            y + (ui.line_height(8.8) - ui.line_height(6.6)) / 2.0,
            super::count_text(count, &mut digits),
            6.6,
            Weight::Regular,
            self.palette.muted,
        );
    }

    fn peakstone_state(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        title: &str,
        detail: &str,
        waiting: bool,
    ) {
        let cx = rect.x + rect.w / 2.0;
        if waiting {
            let since = self
                .peakstone
                .opened
                .map_or(0.0, |at| at.elapsed().as_secs_f32());
            for (i, x) in [-9.0, 0.0, 9.0].into_iter().enumerate() {
                let phase = (since * 1.4 - i as f32 * 0.18).rem_euclid(1.0);
                let lit = 1.0 - (phase * 2.0 - 1.0).abs();
                let color = super::alpha(self.palette.accent, 0.3 + 0.7 * lit);
                ui.rect(cx + x - 2.0, rect.y + 11.0, 4.4, 4.4, color, 2.2);
            }
        } else {
            glyph_icon(
                ui,
                Glyph::Peak,
                (cx, rect.y + 13.0),
                8.0,
                self.palette.muted,
            );
        }
        let line = Rect::new(rect.x, rect.y + 28.0, rect.w, ui.line_height(8.0));
        centered_text(ui, line, title, 8.0, Weight::SemiBold, rgb(TEXT));
        let below = Rect::new(rect.x, line.y + line.h, rect.w, ui.line_height(6.4));
        let detail = fit(ui, detail, 6.4, Weight::Regular, rect.w - 16.0);
        centered_text(ui, below, &detail, 6.4, Weight::Regular, self.palette.muted);
    }

    fn installed_row(&mut self, ui: &mut Ui, rect: Rect, i: usize) {
        let Some(status) = self.peakstone.installed.get(i).cloned() else {
            return;
        };
        let (line, color) = match &status.problem {
            Some(problem) => (problem.clone(), rgb(DANGER)),
            None if status.local => (
                format!("Your mod, version {}", status.version),
                self.palette.muted,
            ),
            None => (format!("Version {}", status.version), self.palette.muted),
        };
        let tile = Rect::new(rect.x + 8.0, rect.y + (rect.h - TILE) / 2.0, TILE, TILE);
        let id = status.id.rsplit(':').next().unwrap_or_default();
        let slot = self.peakstone.icons.slot(id);
        self.mod_tile(ui, tile, &status.name, slot);
        let remove = Rect::new(
            rect.x + rect.w - GAP - BUTTON_W,
            rect.y + (rect.h - BUTTON_H) / 2.0,
            BUTTON_W,
            BUTTON_H,
        );
        let switch = Rect::new(
            remove.x - GAP - super::SWITCH_W,
            rect.y + (rect.h - super::SWITCH_H) / 2.0,
            super::SWITCH_W,
            super::SWITCH_H,
        );
        let text_x = rect.x + 18.0 + TILE;
        let room = switch.x - GAP - text_x;
        let name = fit(ui, &status.name, 8.0, Weight::SemiBold, room);
        let line = fit(ui, &line, 6.2, Weight::Regular, room);
        let top = rect.y + (rect.h - ui.line_height(8.0) - ui.line_height(6.2)) / 2.0;
        let name_color = if status.enabled {
            rgb(TEXT)
        } else {
            self.palette.muted
        };
        ui.text(text_x, top, &name, 8.0, Weight::SemiBold, name_color);
        ui.text(
            text_x,
            top + ui.line_height(8.0),
            &line,
            6.2,
            Weight::Regular,
            color,
        );
        self.button(ui, remove, Hit::PeakstoneRemove(i), "Remove", false);
        self.toggle(ui, switch, Hit::PeakstoneToggle(i), status.enabled);
    }

    fn bind_row(&mut self, ui: &mut Ui, rect: Rect, i: usize, b: usize) {
        let Some(bind) = self
            .peakstone
            .installed
            .get(i)
            .and_then(|s| s.binds.get(b))
            .cloned()
        else {
            return;
        };
        let text_x = rect.x + 18.0 + TILE;
        let chip = Rect::new(
            rect.x + rect.w - GAP - CHIP_W,
            rect.y + (rect.h - CHIP_H) / 2.0,
            CHIP_W,
            CHIP_H,
        );
        let label = fit(ui, &bind.label, 6.2, Weight::Regular, chip.x - text_x - GAP);
        let top = rect.y + (rect.h - ui.line_height(6.2)) / 2.0;
        ui.text(
            text_x,
            top,
            &label,
            6.2,
            Weight::Regular,
            self.palette.muted,
        );
        let capturing = self.peakstone.capture == Some((i, b));
        let key = if capturing {
            PRESS_A_KEY.to_owned()
        } else {
            button_label(bind.button)
        };
        self.chip_face(ui, chip, Hit::PeakstoneBind(i, b), &key, capturing);
    }

    fn mod_tile(&self, ui: &mut Ui, tile: Rect, name: &str, slot: Option<u16>) {
        match slot {
            Some(slot) => {
                ui.rect(tile.x, tile.y, tile.w, tile.h, self.palette.well, 7.0);
                ui.icon(
                    tile.x + 2.0,
                    tile.y + 2.0,
                    tile.w - 4.0,
                    tile.h - 4.0,
                    slot,
                    rgb(0xffffff),
                );
            }
            None => {
                let pick = name
                    .bytes()
                    .fold(0usize, |sum, byte| sum + usize::from(byte));
                let fill = rgb(LETTER_TILES[pick % LETTER_TILES.len()]);
                ui.rect(tile.x, tile.y, tile.w, tile.h, fill, 7.0);
                let letter = name
                    .chars()
                    .next()
                    .map_or_else(|| "?".to_owned(), |c| c.to_uppercase().collect());
                centered_text(ui, tile, &letter, 15.0, Weight::SemiBold, rgb(TEXT));
            }
        }
        ui.stroke(
            tile.x,
            tile.y,
            tile.w,
            tile.h,
            self.palette.divider,
            7.0,
            0.7,
        );
    }

    fn catalog_row(&mut self, ui: &mut Ui, rect: Rect, i: usize) {
        let Some(view) = self.peakstone.catalog.get(i).cloned() else {
            return;
        };
        let tile = Rect::new(rect.x + 8.0, rect.y + (rect.h - TILE) / 2.0, TILE, TILE);
        let slot = self.peakstone.icons.slot(&view.id);
        self.mod_tile(ui, tile, &view.name, slot);
        let button = Rect::new(
            rect.x + rect.w - GAP - BUTTON_W,
            rect.y + (rect.h - BUTTON_H) / 2.0,
            BUTTON_W,
            BUTTON_H,
        );
        let text_x = tile.x + TILE + 10.0;
        let room = button.x - GAP - text_x;
        let tags = catalog_tags(&view.categories).join(", ");
        let (name_h, line_h) = (ui.line_height(8.0), ui.line_height(6.2));
        let lines = [!view.summary.is_empty(), !tags.is_empty()];
        let height = name_h + line_h * lines.iter().filter(|&&shown| shown).count() as f32;
        let mut y = rect.y + (rect.h - height) / 2.0;
        let name = fit(ui, &view.name, 8.0, Weight::SemiBold, room);
        let used = ui.text(text_x, y, &name, 8.0, Weight::SemiBold, rgb(TEXT)) + 5.0;
        if !view.author.is_empty() && room - used > 12.0 {
            let by = fit(
                ui,
                &format!("by {}", view.author),
                6.2,
                Weight::Regular,
                room - used,
            );
            let by_y = y + (name_h - line_h) / 2.0 + 0.5;
            ui.text(
                text_x + used,
                by_y,
                &by,
                6.2,
                Weight::Regular,
                self.palette.muted,
            );
        }
        y += name_h;
        if !view.summary.is_empty() {
            let summary = fit(ui, &view.summary, 6.2, Weight::Regular, room);
            let color = super::alpha(rgb(TEXT), 0.75);
            ui.text(text_x, y, &summary, 6.2, Weight::Regular, color);
            y += line_h;
        }
        if !tags.is_empty() {
            let tags = fit(ui, &tags, 5.8, Weight::Regular, room);
            ui.text(text_x, y, &tags, 5.8, Weight::Regular, self.palette.muted);
        }
        match catalog_button(&view) {
            Some((label, true)) => self.button(ui, button, Hit::PeakstoneInstall(i), label, true),
            Some((_, false)) => {
                let label = format!("Not for {GAME_VERSION}");
                let label = fit(ui, &label, 6.0, Weight::Regular, BUTTON_W + 10.0);
                centered_text(ui, button, &label, 6.0, Weight::Regular, self.palette.muted);
            }
            None => {
                let color = self.palette.accent_text;
                let width = ui.text_width("Installed", 6.2, Weight::SemiBold);
                let x = button.x + (button.w - width - 9.0) / 2.0;
                glyph_icon(
                    ui,
                    Glyph::Check,
                    (x + 2.5, button.y + button.h / 2.0),
                    3.0,
                    color,
                );
                let y = button.y + (button.h - ui.line_height(6.2)) / 2.0;
                ui.text(x + 9.0, y, "Installed", 6.2, Weight::SemiBold, color);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(installed: Option<&str>, version: Option<&str>) -> ModView {
        ModView {
            id: "x".to_owned(),
            name: "X".to_owned(),
            summary: String::new(),
            author: String::new(),
            categories: Vec::new(),
            permissions: Vec::new(),
            version: version.map(str::to_owned),
            installed: installed.map(str::to_owned),
            local: false,
            has_icon: false,
        }
    }

    #[test]
    fn tags_show_once_ignoring_case_and_stop_at_three() {
        let categories: Vec<String> = ["HUD", " hud ", "", "Utility", "utility", "PvP", "Fun"]
            .map(str::to_owned)
            .to_vec();
        assert_eq!(catalog_tags(&categories), ["HUD", "Utility", "PvP"]);
    }

    #[test]
    fn the_catalog_button_follows_what_is_installed() {
        assert_eq!(
            catalog_button(&view(None, Some("1.0"))),
            Some(("Install", true))
        );
        assert_eq!(
            catalog_button(&view(Some("1.0"), Some("1.1"))),
            Some(("Update", true))
        );
        assert_eq!(catalog_button(&view(Some("1.1"), Some("1.1"))), None);
        assert_eq!(
            catalog_button(&view(None, None)).map(|(_, a)| a),
            Some(false)
        );
    }
}
