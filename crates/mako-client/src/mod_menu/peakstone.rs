use std::collections::HashSet;

use mako_peakstone::mods::{ModView, Reach};
use mako_render::{Ui, Weight, rgb};
use peakstone_host::Button;

use super::{
    CARD_RADIUS, DANGER, GAP, Hit, ModMenu, Outcome, PRESS_A_KEY, Page, SEARCH_H, TEXT,
    centered_text, fit, search,
};
use crate::catalog_icons::CatalogIcons;
use crate::peakstone_mods::{GAME_VERSION, Status, button_label};
use crate::widgets::Rect;

const ROW_H: f32 = 30.0;
const CATALOG_ROW_H: f32 = 42.0;
const TILE: f32 = 32.0;
const TAG_H: f32 = 9.0;
const TAG_SIZE: f32 = 4.6;
const MAX_TAGS: usize = 3;
const ROW_GAP: f32 = 5.0;
const HEAD_H: f32 = 16.0;
const BUTTON_W: f32 = 46.0;
const BUTTON_H: f32 = 16.0;
const TOP_BUTTON_W: f32 = 50.0;
const BIND_H: f32 = 18.0;
const BIND_INDENT: f32 = 12.0;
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
    Note(String),
}

impl Row {
    fn target(&self) -> Option<search::Target> {
        match *self {
            Self::Installed(i) => Some(search::Target::Installed(i)),
            Self::Catalog(i) => Some(search::Target::Catalog(i)),
            Self::Head(..) | Self::Bind(..) | Self::Note(_) => None,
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
            rows.push(Row::Note(
                "No Peakstone mods yet. Install one below, or put a .mpk file in the folder and press Reload."
                    .to_owned(),
            ));
        }
        for (i, status) in view.installed.iter().enumerate() {
            rows.push(Row::Installed(i));
            rows.extend((0..status.binds.len()).map(|b| Row::Bind(i, b)));
        }
        rows.push(Row::Head("Peakstone catalog", view.catalog.len()));
        let note = match view.reach {
            None => Some("Loading the catalog...".to_owned()),
            Some(Reach::Unavailable) => Some("The Peakstone catalog opens soon.".to_owned()),
            Some(_) if view.catalog.is_empty() => Some("No mods in the catalog yet.".to_owned()),
            Some(_) => None,
        };
        rows.extend(note.map(Row::Note));
        rows.extend((0..view.catalog.len()).map(Row::Catalog));
        rows
    }

    pub(super) fn draw_peakstone(&mut self, ui: &mut Ui, body: Rect) {
        let search_w = body.w - 2.0 * (TOP_BUTTON_W + GAP);
        let search = Rect::new(body.x, body.y, search_w, SEARCH_H);
        self.set_clip(ui, Some(search));
        self.draw_search(ui, search);
        self.set_clip(ui, None);
        let reload = Rect::new(search.x + search_w + GAP, body.y, TOP_BUTTON_W, SEARCH_H);
        self.button(ui, reload, Hit::PeakstoneReload, "Reload", false);
        let folder = Rect::new(
            reload.x + TOP_BUTTON_W + GAP,
            body.y,
            TOP_BUTTON_W,
            SEARCH_H,
        );
        self.button(ui, folder, Hit::PeakstoneFolder, "Folder", false);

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
            self.draw_results(ui, Rect::new(body.x, top, body.w, body.y + body.h - top));
            return;
        }
        let list = Rect::new(body.x, top, body.w - 8.0, body.y + body.h - top);
        let rows = self.peakstone_rows();
        let height = |row: &Row| match row {
            Row::Head(..) => HEAD_H,
            Row::Bind(..) => BIND_H,
            Row::Note(_) => ROW_H * 0.8,
            Row::Catalog(_) => CATALOG_ROW_H,
            _ => ROW_H,
        };
        let content: f32 = rows.iter().map(|r| height(r) + ROW_GAP).sum::<f32>() - ROW_GAP;
        self.list_scroll.set_max(content - list.h);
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
        let mut y = list.y - self.list_scroll.offset();
        self.set_clip(ui, Some(list));
        for row in &rows {
            let h = height(row);
            if y + h >= list.y && y <= list.y + list.h {
                let rect = Rect::new(list.x, y, list.w, h);
                match row {
                    Row::Head(title, count) => {
                        self.section(
                            ui,
                            (rect.x, rect.y + 2.0),
                            rect.w,
                            &format!("{title} ({count})"),
                        );
                    }
                    Row::Note(text) => {
                        ui.rect(
                            rect.x,
                            rect.y,
                            rect.w,
                            rect.h,
                            self.palette.card,
                            CARD_RADIUS,
                        );
                        let text = fit(ui, text, 5.4, Weight::Regular, rect.w - 16.0);
                        centered_text(ui, rect, &text, 5.4, Weight::Regular, self.palette.muted);
                    }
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
            self.list_scroll,
            content,
        );
    }

    fn two_lines(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        title: &str,
        line: &str,
        line_color: [f32; 4],
        room: f32,
    ) {
        ui.rect(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            self.palette.card,
            CARD_RADIUS,
        );
        let title = fit(ui, title, 6.0, Weight::SemiBold, room);
        let line = fit(ui, line, 5.0, Weight::Regular, room);
        let top = rect.y + (rect.h - ui.line_height(6.0) - ui.line_height(5.0)) / 2.0;
        ui.text(rect.x + 10.0, top, &title, 6.0, Weight::SemiBold, rgb(TEXT));
        ui.text(
            rect.x + 10.0,
            top + ui.line_height(6.0),
            &line,
            5.0,
            Weight::Regular,
            line_color,
        );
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
        let controls = super::SWITCH_W + BUTTON_W + 3.0 * GAP;
        self.two_lines(
            ui,
            rect,
            &status.name,
            &line,
            color,
            rect.w - controls - 10.0,
        );
        let remove = Rect::new(
            rect.x + rect.w - GAP - BUTTON_W,
            rect.y + (rect.h - BUTTON_H) / 2.0,
            BUTTON_W,
            BUTTON_H,
        );
        self.button(ui, remove, Hit::PeakstoneRemove(i), "Remove", false);
        let switch = Rect::new(
            remove.x - GAP - super::SWITCH_W,
            rect.y + (rect.h - super::SWITCH_H) / 2.0,
            super::SWITCH_W,
            super::SWITCH_H,
        );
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
        let row = Rect::new(rect.x + BIND_INDENT, rect.y, rect.w - BIND_INDENT, rect.h);
        ui.rect(row.x, row.y, row.w, row.h, self.palette.card, CARD_RADIUS);
        let chip = Rect::new(
            row.x + row.w - GAP - CHIP_W,
            row.y + (row.h - CHIP_H) / 2.0,
            CHIP_W,
            CHIP_H,
        );
        let label = fit(
            ui,
            &bind.label,
            5.4,
            Weight::Regular,
            chip.x - row.x - 10.0 - GAP,
        );
        let top = row.y + (row.h - ui.line_height(5.4)) / 2.0;
        ui.text(row.x + 10.0, top, &label, 5.4, Weight::Regular, rgb(TEXT));
        let capturing = self.peakstone.capture == Some((i, b));
        let key = if capturing {
            PRESS_A_KEY.to_owned()
        } else {
            button_label(bind.button)
        };
        self.chip_face(ui, chip, Hit::PeakstoneBind(i, b), &key, capturing);
    }

    fn mod_tile(&self, ui: &mut Ui, tile: Rect, name: &str, slot: Option<u16>) {
        ui.rect(tile.x, tile.y, tile.w, tile.h, self.palette.well, 5.0);
        match slot {
            Some(slot) => ui.icon(
                tile.x + 2.0,
                tile.y + 2.0,
                tile.w - 4.0,
                tile.h - 4.0,
                slot,
                rgb(0xffffff),
            ),
            None => {
                let letter = name
                    .chars()
                    .next()
                    .map_or_else(|| "?".to_owned(), |c| c.to_uppercase().collect());
                centered_text(
                    ui,
                    tile,
                    &letter,
                    11.0,
                    Weight::SemiBold,
                    self.palette.accent_text,
                );
            }
        }
        ui.stroke(
            tile.x,
            tile.y,
            tile.w,
            tile.h,
            self.palette.divider,
            5.0,
            0.7,
        );
    }

    fn catalog_row(&mut self, ui: &mut Ui, rect: Rect, i: usize) {
        let Some(view) = self.peakstone.catalog.get(i).cloned() else {
            return;
        };
        ui.rect(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            self.palette.card,
            CARD_RADIUS,
        );
        let tile = Rect::new(rect.x + 8.0, rect.y + (rect.h - TILE) / 2.0, TILE, TILE);
        let slot = self.peakstone.icons.slot(&view.id);
        self.mod_tile(ui, tile, &view.name, slot);
        let button = Rect::new(
            rect.x + rect.w - GAP - BUTTON_W,
            rect.y + (rect.h - BUTTON_H) / 2.0,
            BUTTON_W,
            BUTTON_H,
        );
        let text_x = tile.x + TILE + 8.0;
        let room = button.x - GAP - text_x;
        let tags = catalog_tags(&view.categories);
        let (name_h, line_h) = (ui.line_height(6.0), ui.line_height(5.0));
        let mut height = name_h;
        if !view.summary.is_empty() {
            height += line_h;
        }
        if !tags.is_empty() {
            height += TAG_H + 2.0;
        }
        let mut y = rect.y + (rect.h - height) / 2.0;
        let name = fit(ui, &view.name, 6.0, Weight::SemiBold, room);
        ui.text(text_x, y, &name, 6.0, Weight::SemiBold, rgb(TEXT));
        let used = ui.text_width(&name, 6.0, Weight::SemiBold) + 4.0;
        if !view.author.is_empty() && room - used > 12.0 {
            let by = fit(
                ui,
                &format!("by {}", view.author),
                5.0,
                Weight::Regular,
                room - used,
            );
            let by_y = y + (name_h - line_h) / 2.0 + 0.5;
            ui.text(
                text_x + used,
                by_y,
                &by,
                5.0,
                Weight::Regular,
                self.palette.muted,
            );
        }
        y += name_h;
        if !view.summary.is_empty() {
            let summary = fit(ui, &view.summary, 5.0, Weight::Regular, room);
            ui.text(
                text_x,
                y,
                &summary,
                5.0,
                Weight::Regular,
                self.palette.muted,
            );
            y += line_h;
        }
        y += 2.0;
        let mut x = text_x;
        for tag in tags {
            let label = fit(ui, tag, TAG_SIZE, Weight::Regular, room - 8.0);
            let w = ui.text_width(&label, TAG_SIZE, Weight::Regular) + 8.0;
            if x + w > text_x + room {
                break;
            }
            let pill = Rect::new(x, y, w, TAG_H);
            ui.rect(pill.x, pill.y, w, TAG_H, self.palette.control, TAG_H / 2.0);
            ui.stroke(
                pill.x,
                pill.y,
                w,
                TAG_H,
                self.palette.divider,
                TAG_H / 2.0,
                0.7,
            );
            centered_text(
                ui,
                pill,
                &label,
                TAG_SIZE,
                Weight::Regular,
                self.palette.muted,
            );
            x += w + 4.0;
        }
        match catalog_button(&view) {
            Some((label, true)) => self.button(ui, button, Hit::PeakstoneInstall(i), label, true),
            Some((_, false)) => {
                let label = format!("Not for {GAME_VERSION}");
                let label = fit(ui, &label, 5.0, Weight::Regular, BUTTON_W + 10.0);
                centered_text(ui, button, &label, 5.0, Weight::Regular, self.palette.muted);
            }
            None => centered_text(
                ui,
                button,
                "Installed",
                5.0,
                Weight::Regular,
                self.palette.accent_text,
            ),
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
