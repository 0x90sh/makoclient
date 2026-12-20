//! The two resource pack screens of the 1.21.11 client: the consent question for a pack a
//! server pushes, and the list where the player picks which packs from the `resourcepacks`
//! folder are on, and in which order.

use mako_assets::{MinecraftDir, ResourcePack};
use mako_client_base::server_packs::Offer;
use mako_render::{Ui, Weight, rgb, rgba};

use crate::v774_options::draw_button;
use crate::v774_packs;
use crate::widgets::Rect;
use mako_client_base::game_options::GameOptions;

const SIZE: f32 = 8.0;
const BUTTON_W: f32 = 150.0;
const BUTTON_H: f32 = 20.0;
const WHITE: u32 = 0xffffff;
const GRAY: u32 = 0xa0a0a0;
const TEXT: u32 = 0xe0e0e0;
const HOVER: u32 = 0xffffa0;

fn dim(ui: &mut Ui) {
    let (w, h) = ui.size();
    ui.rect(0.0, 0.0, w, h, rgba(0x000000, 0.7), 0.0);
}

fn centered(ui: &mut Ui, y: f32, text: &str, color: u32) {
    centered_weight(ui, y, text, color, Weight::Regular);
}

fn centered_weight(ui: &mut Ui, y: f32, text: &str, color: u32, weight: Weight) {
    let (w, _) = ui.size();
    let width = ui.text_width(text, SIZE, weight);
    ui.text(
        (w / 2.0 - width / 2.0).floor(),
        y,
        text,
        SIZE,
        weight,
        rgb(color),
    );
}

/// The text that fits in `width`, with `...` when it was cut.
fn fitted(ui: &mut Ui, text: &str, width: f32) -> String {
    if ui.text_width(text, SIZE, Weight::Regular) <= width {
        return text.to_string();
    }
    let mut cut: String = text.chars().collect();
    while !cut.is_empty() && ui.text_width(&format!("{cut}..."), SIZE, Weight::Regular) > width {
        cut.pop();
    }
    format!("{cut}...")
}

/// Lines of the message, each paragraph (split at `\n`) wrapped at `width` on word breaks.
fn wrap(ui: &mut Ui, text: &str, width: f32, bold_first: bool) -> Vec<String> {
    let mut lines = Vec::new();
    for (index, paragraph) in text.split('\n').enumerate() {
        let weight = if bold_first && index == 0 {
            Weight::SemiBold
        } else {
            Weight::Regular
        };
        let mut line = String::new();
        for word in paragraph.split(' ') {
            let joined = if line.is_empty() {
                word.to_string()
            } else {
                format!("{line} {word}")
            };
            if !line.is_empty() && ui.text_width(&joined, SIZE, weight) > width {
                lines.push(std::mem::take(&mut line));
                line = word.to_string();
            } else {
                line = joined;
            }
        }
        lines.push(line);
    }
    lines
}

/// "Do you want this server's pack?" Yes / No, or Proceed / Disconnect for a required pack.
///
/// Texts and layout are from the real 1.21.11 screen (oracle pack server mode, scenarios
/// `play_accept`, `play_decline`, `play_forced_accept`, `play_forced_decline`): the title, the
/// wrapped message and the buttons form one column, centred as a whole (9 + 8 + 9 per message
/// line + 24 + 20 GUI units); the server's prompt follows "Message from server:".
pub struct Consent {
    offer: Offer,
    /// Message lines of the last draw, for the button row (one line until drawn).
    lines: std::cell::Cell<usize>,
}

const LINE_H: f32 = 9.0;
const TITLE_GAP: f32 = 8.0;
const BUTTON_GAP: f32 = 24.0;
const BUTTON_SPACING: f32 = 4.0;

impl Consent {
    pub fn new(offer: Offer) -> Self {
        Self {
            offer,
            lines: std::cell::Cell::new(1),
        }
    }

    pub fn offer(&self) -> &Offer {
        &self.offer
    }

    fn texts(&self) -> (&'static str, String) {
        let (title, message) = if self.offer.forced {
            (
                "This server requires the use of a custom resource pack.",
                "Rejecting this custom resource pack will disconnect you from this server.",
            )
        } else {
            (
                "This server recommends the use of a custom resource pack.",
                "Would you like to download and install it automagically?",
            )
        };
        let message = match &self.offer.prompt {
            Some(prompt) => format!("{message}\n\nMessage from server:\n{prompt}"),
            None => message.to_string(),
        };
        (title, message)
    }

    /// The column's top: title, message and buttons are centred as one block.
    fn top(size: (f32, f32), lines: usize) -> f32 {
        let total = LINE_H + TITLE_GAP + LINE_H * lines as f32 + BUTTON_GAP + BUTTON_H;
        ((size.1 - total) / 2.0).floor()
    }

    fn buttons(&self, size: (f32, f32)) -> [Rect; 2] {
        let y = Self::top(size, self.lines.get())
            + LINE_H
            + TITLE_GAP
            + LINE_H * self.lines.get() as f32
            + BUTTON_GAP;
        let left = ((size.0 - 2.0 * BUTTON_W - BUTTON_SPACING) / 2.0).floor();
        [
            Rect::new(left, y, BUTTON_W, BUTTON_H),
            Rect::new(left + BUTTON_W + BUTTON_SPACING, y, BUTTON_W, BUTTON_H),
        ]
    }

    /// `Some(true)` for the first button, `Some(false)` for the second.
    pub fn press(&self, cursor: (f32, f32), size: (f32, f32)) -> Option<bool> {
        let [yes, no] = self.buttons(size);
        if yes.contains(cursor) {
            Some(true)
        } else if no.contains(cursor) {
            Some(false)
        } else {
            None
        }
    }

    pub fn draw(&self, ui: &mut Ui, cursor: (f32, f32)) {
        dim(ui);
        let (w, h) = ui.size();
        let (title, message) = self.texts();
        let forced = self.offer.forced;
        let lines = wrap(ui, &message, (w - 50.0).max(100.0), forced);
        // Required packs: the warning paragraph is bold yellow (frame `pack_consent_forced`).
        let warning = if forced {
            message
                .split('\n')
                .next()
                .map_or(0, |p| wrap(ui, p, (w - 50.0).max(100.0), true).len())
        } else {
            0
        };
        self.lines.set(lines.len());
        let top = Self::top((w, h), lines.len());
        centered(ui, top, title, WHITE);
        for (i, line) in lines.iter().enumerate() {
            let y = top + LINE_H + TITLE_GAP + LINE_H * i as f32;
            if i < warning {
                centered_weight(ui, y, line, 0xffff55, Weight::SemiBold);
            } else {
                centered(ui, y, line, WHITE);
            }
        }
        let labels = if self.offer.forced {
            ["Proceed", "Disconnect"]
        } else {
            ["Yes", "No"]
        };
        for (rect, label) in self.buttons((w, h)).into_iter().zip(labels) {
            draw_button(ui, rect, label, true, rect.contains(cursor), TEXT);
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Entry {
    name: String,
    description: String,
}

impl From<&ResourcePack> for Entry {
    fn from(pack: &ResourcePack) -> Self {
        Self {
            name: pack.name.clone(),
            description: pack.description.clone(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackAction {
    None,
    /// The screen closed; the caller saves the selection with [`PackScreen::entries`].
    Done,
    OpenFolder,
}

/// Available packs on the left, enabled packs on the right (the last one wins).
pub struct PackScreen {
    available: Vec<Entry>,
    selected: Vec<Entry>,
    scroll: [usize; 2],
    started_with: Vec<String>,
}

/// Entry height, list top and panel width, measured on the real frame (oracle run 50579217365,
/// `packs_screen`, GUI scale 2): entries 36 apart from y 65, icon 32 square at 2 px, text at 35,
/// panels 198 wide at x 0 and 229 (the middle stays open), headers at y 52, search box 200 x 15
/// at y 30, list bottom at y 208.
const ROW: f32 = 36.0;
const COLUMN_W: f32 = 198.0;
const LIST_TOP: f32 = 65.0;
const LIST_BOTTOM: f32 = 208.0;
const TEXT_X: f32 = 35.0;
const DESC_GREY: u32 = 0x808080;

/// The packs the game jar carries: shown like the real list, not switchable yet (the client cannot
/// load them), icons as flat colours (the jar's `pack.png` mean colours).
struct Builtin {
    name: &'static str,
    description: &'static str,
    icon: u32,
}

const DEFAULT_PACK: Builtin = Builtin {
    name: "Default",
    description: "The default look and feel of Minecraft (built-in)",
    icon: 0x5d672e,
};
const AVAILABLE_BUILTIN: [Builtin; 2] = [
    Builtin {
        name: "High Contrast",
        description: "Enhances the UI contrast of Minecraft (built-in)",
        icon: 0x3f8686,
    },
    Builtin {
        name: "Programmer Art",
        description: "The classic look of Minecraft (built-in)",
        icon: 0x75563c,
    },
];
const USER_ICON: u32 = 0x808080;

/// One row of a list as drawn: a built-in pack or a folder pack.
struct Shown<'a> {
    name: &'a str,
    description: &'a str,
    icon: u32,
    /// Index into `available` or `selected`; `None` for a built-in pack.
    index: Option<usize>,
}

impl<'a> Shown<'a> {
    fn builtin(pack: &'a Builtin) -> Self {
        Self {
            name: pack.name,
            description: pack.description,
            icon: pack.icon,
            index: None,
        }
    }

    fn folder(entry: &'a Entry, index: usize) -> Self {
        Self {
            name: &entry.name,
            description: &entry.description,
            icon: USER_ICON,
            index: Some(index),
        }
    }
}

/// `text` cut at the last space that fits `width`, and the rest (cut with `...` when it does not
/// fit a second line).
fn two_lines<'a>(ui: &mut Ui, text: &'a str, width: f32) -> (&'a str, &'a str) {
    if ui.text_width(text, SIZE, Weight::Regular) <= width {
        return (text, "");
    }
    let mut cut = 0;
    for (at, _) in text.match_indices(' ') {
        if ui.text_width(&text[..at], SIZE, Weight::Regular) > width {
            break;
        }
        cut = at;
    }
    if cut == 0 {
        return (text, "");
    }
    (&text[..cut], text[cut..].trim_start())
}

impl PackScreen {
    pub fn open(dir: &MinecraftDir, options: &GameOptions) -> Self {
        let mut available: Vec<Entry> = dir
            .resource_packs()
            .map(|packs| packs.iter().map(Entry::from).collect())
            .unwrap_or_default();
        let mut selected = Vec::new();
        for entry in &options.resource_packs {
            if let Some(name) = v774_packs::entry_name(entry)
                && let Some(i) = available.iter().position(|pack| pack.name == name)
            {
                selected.push(available.remove(i));
            }
        }
        let started_with = selected.iter().map(|entry| entry.name.clone()).collect();
        Self {
            available,
            selected,
            scroll: [0, 0],
            started_with,
        }
    }

    /// The `resourcePacks` value for options.txt.
    pub fn entries(&self) -> Vec<String> {
        self.selected
            .iter()
            .map(|entry| v774_packs::option_entry(&entry.name))
            .collect()
    }

    /// True when the enabled packs differ from when the screen opened.
    pub fn changed(&self) -> bool {
        self.selected
            .iter()
            .map(|entry| entry.name.as_str())
            .ne(self.started_with.iter().map(String::as_str))
    }

    fn column_x(size: (f32, f32), column: usize) -> f32 {
        if column == 0 { 0.0 } else { size.0 - COLUMN_W }
    }

    /// Whole entries that fit between the list's top and bottom.
    fn visible(_size: (f32, f32)) -> usize {
        ((LIST_BOTTOM - LIST_TOP) / ROW).floor() as usize
    }

    fn row_rect(size: (f32, f32), column: usize, row: usize) -> Rect {
        Rect::new(
            Self::column_x(size, column),
            LIST_TOP + row as f32 * ROW,
            COLUMN_W,
            ROW,
        )
    }

    fn arrow_rects(rect: Rect) -> [Rect; 2] {
        [
            Rect::new(rect.x + rect.w - 24.0, rect.y + 2.0, 10.0, 10.0),
            Rect::new(rect.x + rect.w - 12.0, rect.y + 2.0, 10.0, 10.0),
        ]
    }

    fn footer(size: (f32, f32)) -> [Rect; 2] {
        let y = size.1 - 26.0;
        let left = (size.0 / 2.0).floor() - 154.0;
        [
            Rect::new(left, y, BUTTON_W, BUTTON_H),
            Rect::new(
                left + BUTTON_W + BUTTON_SPACING + 154.0 - 150.0,
                y,
                BUTTON_W,
                BUTTON_H,
            ),
        ]
    }

    /// Rows of a list as drawn: Available holds the jar's optional packs first, Selected ends
    /// with the Default pack.
    fn display_len(&self, column: usize) -> usize {
        if column == 0 {
            AVAILABLE_BUILTIN.len() + self.available.len()
        } else {
            self.selected.len() + 1
        }
    }

    fn shown(&self, column: usize, row: usize) -> Shown<'_> {
        if column == 0 {
            match AVAILABLE_BUILTIN.get(row) {
                Some(pack) => Shown::builtin(pack),
                None => {
                    let index = row - AVAILABLE_BUILTIN.len();
                    Shown::folder(&self.available[index], index)
                }
            }
        } else {
            match self.selected.get(row) {
                Some(entry) => Shown::folder(entry, row),
                None => Shown::builtin(&DEFAULT_PACK),
            }
        }
    }

    pub fn scroll(&mut self, cursor: (f32, f32), size: (f32, f32), notches: i32) {
        let column = usize::from(cursor.0 >= (size.0 / 2.0).floor());
        let most = self.display_len(column).saturating_sub(Self::visible(size));
        let now = self.scroll[column] as i32 - notches;
        self.scroll[column] = now.clamp(0, most as i32) as usize;
    }

    pub fn press(&mut self, cursor: (f32, f32), size: (f32, f32)) -> PackAction {
        let [folder, done] = Self::footer(size);
        if done.contains(cursor) {
            return PackAction::Done;
        }
        if folder.contains(cursor) {
            return PackAction::OpenFolder;
        }
        let visible = Self::visible(size);
        for column in 0..2 {
            let len = self.display_len(column);
            for row in 0..visible.min(len.saturating_sub(self.scroll[column])) {
                let rect = Self::row_rect(size, column, row);
                if !rect.contains(cursor) {
                    continue;
                }
                let Some(index) = self.shown(column, self.scroll[column] + row).index else {
                    return PackAction::None;
                };
                if column == 0 {
                    let entry = self.available.remove(index);
                    self.selected.push(entry);
                } else {
                    let [up, down] = Self::arrow_rects(rect);
                    if up.contains(cursor) {
                        self.move_selected(index, -1);
                    } else if down.contains(cursor) {
                        self.move_selected(index, 1);
                    } else {
                        let entry = self.selected.remove(index);
                        self.available.push(entry);
                    }
                }
                for column in 0..2 {
                    let most = self.display_len(column).saturating_sub(visible);
                    self.scroll[column] = self.scroll[column].min(most);
                }
                return PackAction::None;
            }
        }
        PackAction::None
    }

    fn move_selected(&mut self, index: usize, by: i32) {
        let target = index as i32 + by;
        if target >= 0 && (target as usize) < self.selected.len() {
            self.selected.swap(index, target as usize);
        }
    }

    /// The pack list as the real client draws it (oracle run 50579217365, frame `packs_screen`):
    /// title, grey hint, a 200 wide search box (drawn only: typing does not filter yet), two
    /// half-dark panels with underlined headers, 36 high entries (32 px icon, name, two lines of
    /// grey description) and the footer buttons.
    pub fn draw(&self, ui: &mut Ui, cursor: (f32, f32)) {
        let (w, h) = ui.size();
        let size = (w, h);
        crate::v774_options::draw_text_at(ui, 3.0, "Select Resource Packs", WHITE);
        crate::v774_options::draw_text_at(
            ui,
            17.0,
            "Drag and drop files into this window to add packs",
            0xa0a0a0,
        );
        let box_x = (w / 2.0 - 100.0).floor();
        ui.rect(box_x, 30.0, 200.0, 15.0, rgba(0xffffff, 1.0), 0.0);
        ui.rect(box_x + 1.0, 31.0, 198.0, 13.0, rgba(0x000000, 1.0), 0.0);
        ui.text(box_x + 4.0, 34.0, "_", SIZE, Weight::Regular, rgb(0xe0e0e0));
        let visible = Self::visible(size);
        for (column, title) in ["Available", "Selected"].into_iter().enumerate() {
            let x = Self::column_x(size, column);
            ui.rect(
                x,
                48.0,
                COLUMN_W,
                LIST_BOTTOM - 48.0,
                rgba(0x000000, 0.5),
                0.0,
            );
            ui.rect(x, 47.0, COLUMN_W, 1.0, rgba(0x000000, 0.75), 0.0);
            ui.rect(x, LIST_BOTTOM, COLUMN_W, 1.0, rgba(0x000000, 0.75), 0.0);
            let width = ui.text_width(title, SIZE, Weight::SemiBold);
            let at = (x + COLUMN_W / 2.0 - width / 2.0).floor();
            ui.text(at, 52.0, title, SIZE, Weight::SemiBold, rgb(WHITE));
            ui.rect(at, 61.0, width, 1.0, rgba(0xffffff, 1.0), 0.0);
            ui.set_clip(Some((x, 49.0, COLUMN_W, LIST_BOTTOM - 49.0)));
            let len = self.display_len(column);
            for row in 0..(visible + 1).min(len.saturating_sub(self.scroll[column])) {
                let item = self.shown(column, self.scroll[column] + row);
                let rect = Self::row_rect(size, column, row);
                let hover = item.index.is_some() && rect.contains(cursor);
                if hover {
                    ui.rect(
                        rect.x,
                        rect.y - 1.0,
                        rect.w,
                        rect.h,
                        rgba(0xffffff, 0.25),
                        0.0,
                    );
                }
                ui.rect(
                    rect.x + 2.0,
                    rect.y + 1.0,
                    32.0,
                    32.0,
                    rgba(item.icon, 1.0),
                    0.0,
                );
                let name = fitted(ui, item.name, COLUMN_W - TEXT_X - 6.0);
                ui.text(
                    rect.x + TEXT_X,
                    rect.y + 1.0,
                    &name,
                    SIZE,
                    Weight::Regular,
                    rgb(WHITE),
                );
                let (first, rest) = two_lines(ui, item.description, COLUMN_W - TEXT_X - 6.0);
                ui.text(
                    rect.x + TEXT_X,
                    rect.y + 12.0,
                    first,
                    SIZE,
                    Weight::Regular,
                    rgb(DESC_GREY),
                );
                if !rest.is_empty() {
                    let rest = fitted(ui, rest, COLUMN_W - TEXT_X - 6.0);
                    ui.text(
                        rect.x + TEXT_X,
                        rect.y + 21.0,
                        &rest,
                        SIZE,
                        Weight::Regular,
                        rgb(DESC_GREY),
                    );
                }
                if column == 1 && hover {
                    for (arrow, label) in Self::arrow_rects(rect).into_iter().zip(["^", "v"]) {
                        let over = arrow.contains(cursor);
                        ui.text(
                            arrow.x + 2.0,
                            arrow.y + 1.0,
                            label,
                            SIZE,
                            Weight::Regular,
                            rgb(if over { HOVER } else { TEXT }),
                        );
                    }
                }
            }
            ui.set_clip(None);
        }
        for (rect, label) in Self::footer(size)
            .into_iter()
            .zip(["Open Pack Folder", "Done"])
        {
            draw_button(ui, rect, label, true, rect.contains(cursor), TEXT);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(available: &[&str], selected: &[&str]) -> PackScreen {
        let entry = |name: &&str| Entry {
            name: (*name).into(),
            description: String::new(),
        };
        PackScreen {
            available: available.iter().map(entry).collect(),
            selected: selected.iter().map(entry).collect(),
            scroll: [0, 0],
            started_with: selected.iter().map(|name| (*name).to_string()).collect(),
        }
    }

    const SIZE: (f32, f32) = (427.0, 240.0);

    #[test]
    fn clicking_moves_a_pack_between_the_columns_and_orders_them() {
        let mut screen = screen(&["a.zip", "b"], &[]);
        assert!(!screen.changed());
        let left = PackScreen::row_rect(SIZE, 0, 2);
        screen.press((left.x + 5.0, left.y + 5.0), SIZE);
        assert_eq!(screen.entries(), ["a.zip"]);
        let left = PackScreen::row_rect(SIZE, 0, 2);
        screen.press((left.x + 5.0, left.y + 5.0), SIZE);
        assert_eq!(screen.entries(), ["a.zip", "b"]);
        assert!(screen.changed());
        // The arrow of the first selected row moves it down.
        let row = PackScreen::row_rect(SIZE, 1, 0);
        let [_, down] = PackScreen::arrow_rects(row);
        screen.press((down.x + 1.0, down.y + 1.0), SIZE);
        assert_eq!(screen.entries(), ["b", "a.zip"]);
        // Clicking the row itself takes the pack out again.
        let row = PackScreen::row_rect(SIZE, 1, 0);
        screen.press((row.x + 5.0, row.y + 20.0), SIZE);
        assert_eq!(screen.entries(), ["a.zip"]);
    }

    #[test]
    fn built_in_packs_are_listed_but_cannot_be_moved() {
        let mut screen = screen(&["a.zip"], &[]);
        assert_eq!(
            screen.display_len(0),
            3,
            "High Contrast, Programmer Art, a.zip"
        );
        assert_eq!(screen.display_len(1), 1, "the Default pack");
        assert_eq!(screen.shown(0, 0).name, "High Contrast");
        assert_eq!(screen.shown(1, 0).name, "Default");
        let row = PackScreen::row_rect(SIZE, 0, 0);
        screen.press((row.x + 5.0, row.y + 5.0), SIZE);
        let row = PackScreen::row_rect(SIZE, 1, 0);
        screen.press((row.x + 5.0, row.y + 5.0), SIZE);
        assert!(screen.entries().is_empty());
        assert_eq!(screen.available.len(), 1);
    }

    #[test]
    fn footer_buttons_close_and_open_the_folder() {
        let mut screen = screen(&[], &[]);
        let [folder, done] = PackScreen::footer(SIZE);
        assert_eq!(
            screen.press((done.x + 2.0, done.y + 2.0), SIZE),
            PackAction::Done
        );
        assert_eq!(
            screen.press((folder.x + 2.0, folder.y + 2.0), SIZE),
            PackAction::OpenFolder
        );
    }

    #[test]
    fn consent_buttons_answer_first_or_second() {
        let consent = Consent::new(Offer {
            uuid: 1,
            url: String::new(),
            hash: String::new(),
            forced: false,
            prompt: None,
        });
        let [yes, no] = consent.buttons(SIZE);
        assert_eq!(consent.press((yes.x + 1.0, yes.y + 1.0), SIZE), Some(true));
        assert_eq!(consent.press((no.x + 1.0, no.y + 1.0), SIZE), Some(false));
        assert_eq!(consent.press((0.0, 0.0), SIZE), None);
    }

    #[test]
    fn consent_layout_is_the_real_screens() {
        // Real 1.21.11 frame, 427 x 240 GUI: Yes at (61, 135) and No at (215, 135), 150 x 20,
        // with a one line message; four message lines move the row to y 148.
        let consent = Consent::new(Offer {
            uuid: 1,
            url: String::new(),
            hash: String::new(),
            forced: false,
            prompt: None,
        });
        let [yes, no] = consent.buttons((427.0, 240.0));
        assert_eq!((yes.x, yes.y, yes.w), (61.0, 135.0, 150.0));
        assert_eq!((no.x, no.y), (215.0, 135.0));
        consent.lines.set(4);
        assert_eq!(consent.buttons((427.0, 240.0))[0].y, 148.0);
        consent.lines.set(5);
        assert_eq!(consent.buttons((427.0, 240.0))[0].y, 153.0);
    }

    #[test]
    fn consent_texts_are_the_real_ones() {
        let mut offer = Offer {
            uuid: 1,
            url: String::new(),
            hash: String::new(),
            forced: true,
            prompt: Some("Required".into()),
        };
        let (title, message) = Consent::new(offer.clone()).texts();
        assert_eq!(
            title,
            "This server requires the use of a custom resource pack."
        );
        assert_eq!(
            message,
            "Rejecting this custom resource pack will disconnect you from this server.\n\nMessage from server:\nRequired"
        );
        offer.forced = false;
        offer.prompt = None;
        let (title, message) = Consent::new(offer).texts();
        assert_eq!(
            title,
            "This server recommends the use of a custom resource pack."
        );
        assert_eq!(
            message,
            "Would you like to download and install it automagically?"
        );
    }
}
