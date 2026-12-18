//! The book screens: reading a written book (Open Book) and writing in a book
//! and quill (Edit Book).
//!
//! The page text origin (36, 30), the page counter at the right (44 from the
//! right edge, y 16), the page buttons (43 and 116, y 157) and the Done button
//! (200 wide at y 196) are the numbers the lectern screen already uses, which
//! were compared with the real client. The page itself is drawn flat until the
//! book sheet is shared with this screen. Editing only appends: there is no
//! cursor movement inside a page yet.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::screens::MAX_BOOK_PAGES;
use mako_protocol::v774::screens::serverbound::EditBook;
use mako_render::{Ui, Weight, rgb, rgba};
use winit::keyboard::KeyCode;

use crate::text_field::blink;
use crate::v774_chat::{FlatSpan, flatten_in, wrap_spans};
use crate::v774_chat_events::{ClickEvent, SpanEvents};
use crate::v774_options::draw_button;
use crate::v774_server_hud::draw_spans;
use crate::widgets::Rect;

type Lang = HashMap<String, String>;

pub const PAGE_CHARS: usize = 1024;
pub const TITLE_CHARS: usize = 15;
const SHEET_W: f32 = 192.0;
const TOP: f32 = 2.0;
const TEXT_X: f32 = 36.0;
const TEXT_Y: f32 = 30.0;
const WRAP: f32 = 114.0;
const MAX_LINES: usize = 14;
const LINE: f32 = 9.0;
const TEXT_SIZE: f32 = 8.0;
const BLACK: u32 = 0x000000;
const PAGE_ARROW_W: f32 = 23.0;
const PAGE_ARROW_H: f32 = 13.0;
const BUTTON_H: f32 = 20.0;
/// Pages a written book can show; more is a lie from the server.
const MAX_SHOWN_PAGES: usize = 200;

/// What a click or key on the book asks the game to do.
#[derive(Debug, PartialEq)]
pub enum BookAction {
    None,
    Close,
    /// Close and send this.
    Edit(EditBook),
    Click(ClickEvent),
}

pub struct BookScreen {
    written: Vec<Vec<FlatSpan>>,
    pages: Vec<String>,
    editing: bool,
    dirty: bool,
    slot: i32,
    titling: bool,
    title: String,
    page: usize,
    wrapped: Vec<Vec<FlatSpan>>,
    wrapped_for: Option<(usize, usize)>,
    hits: Vec<(Rect, Arc<SpanEvents>)>,
    opened: Instant,
}

impl BookScreen {
    pub fn written(pages: &[Nbt], lang: &Lang, now: Instant) -> Self {
        Self {
            written: pages
                .iter()
                .take(MAX_SHOWN_PAGES)
                .map(|p| flatten_in(p, lang, BLACK))
                .collect(),
            ..Self::blank(false, 0, Vec::new(), now)
        }
    }

    pub fn editable(pages: Vec<String>, slot: i32, now: Instant) -> Self {
        Self::blank(true, slot, pages, now)
    }

    fn blank(editing: bool, slot: i32, mut pages: Vec<String>, now: Instant) -> Self {
        pages.truncate(MAX_BOOK_PAGES);
        if editing && pages.is_empty() {
            pages.push(String::new());
        }
        Self {
            written: Vec::new(),
            pages,
            editing,
            dirty: false,
            slot,
            titling: false,
            title: String::new(),
            page: 0,
            wrapped: Vec::new(),
            wrapped_for: None,
            hits: Vec::new(),
            opened: now,
        }
    }

    pub fn is_editing(&self) -> bool {
        self.editing
    }

    fn count(&self) -> usize {
        if self.editing {
            self.pages.len()
        } else {
            self.written.len()
        }
    }

    fn left(size: (f32, f32)) -> f32 {
        ((size.0 - SHEET_W) / 2.0).floor()
    }

    fn arrow(size: (f32, f32), forward: bool) -> Rect {
        Rect::new(
            Self::left(size) + if forward { 116.0 } else { 43.0 },
            TOP + 157.0,
            PAGE_ARROW_W,
            PAGE_ARROW_H,
        )
    }

    fn buttons(&self, size: (f32, f32)) -> [Rect; 2] {
        let cx = (size.0 / 2.0).floor();
        if self.editing {
            [
                Rect::new(cx - 100.0, 196.0, 98.0, BUTTON_H),
                Rect::new(cx + 2.0, 196.0, 98.0, BUTTON_H),
            ]
        } else {
            [
                Rect::new(cx - 100.0, 196.0, 200.0, BUTTON_H),
                Rect::new(0.0, 0.0, 0.0, 0.0),
            ]
        }
    }

    fn go(&mut self, page: usize) {
        self.page = page.min(self.count().saturating_sub(1));
        self.wrapped_for = None;
    }

    /// The edit pages as the packet carries them.
    fn edit_packet(&self, title: Option<String>) -> EditBook {
        EditBook {
            slot: self.slot,
            pages: self.pages.clone(),
            title,
        }
    }

    fn finish(&self) -> BookAction {
        if self.editing && self.dirty {
            BookAction::Edit(self.edit_packet(None))
        } else {
            BookAction::Close
        }
    }

    pub fn key(&mut self, code: KeyCode, text: Option<&str>, ctrl: bool) -> BookAction {
        if self.titling {
            match code {
                KeyCode::Escape => self.titling = false,
                KeyCode::Enter | KeyCode::NumpadEnter if !self.title.is_empty() => {
                    return BookAction::Edit(self.edit_packet(Some(self.title.clone())));
                }
                KeyCode::Backspace => {
                    self.title.pop();
                }
                _ if !ctrl => {
                    for c in text.unwrap_or("").chars().filter(|c| !c.is_control()) {
                        if self.title.chars().count() < TITLE_CHARS {
                            self.title.push(c);
                        }
                    }
                }
                _ => {}
            }
            return BookAction::None;
        }
        match code {
            KeyCode::Escape => return self.finish(),
            KeyCode::PageUp => self.go(self.page.saturating_sub(1)),
            KeyCode::PageDown => self.next_page(),
            KeyCode::ArrowLeft if !self.editing => self.go(self.page.saturating_sub(1)),
            KeyCode::ArrowRight if !self.editing => self.next_page(),
            _ if self.editing => {
                let page = &mut self.pages[self.page];
                match code {
                    KeyCode::Backspace => {
                        self.dirty |= page.pop().is_some();
                    }
                    KeyCode::Enter | KeyCode::NumpadEnter => {
                        if page.chars().count() < PAGE_CHARS {
                            page.push('\n');
                            self.dirty = true;
                        }
                    }
                    _ if !ctrl => {
                        for c in text.unwrap_or("").chars().filter(|c| !c.is_control()) {
                            if page.chars().count() < PAGE_CHARS && c != '\u{a7}' {
                                page.push(c);
                                self.dirty = true;
                            }
                        }
                    }
                    _ => {}
                }
                self.wrapped_for = None;
            }
            _ => {}
        }
        BookAction::None
    }

    fn next_page(&mut self) {
        if self.editing && self.page + 1 == self.pages.len() && self.pages.len() < MAX_BOOK_PAGES {
            // Going forward from the last page opens a new one.
            self.pages.push(String::new());
            self.dirty = true;
        }
        self.go(self.page + 1);
    }

    pub fn paste(&mut self, text: &str) {
        if self.titling {
            for c in text.chars().filter(|c| !c.is_control()) {
                if self.title.chars().count() < TITLE_CHARS {
                    self.title.push(c);
                }
            }
        } else if self.editing {
            let page = &mut self.pages[self.page];
            for c in text.chars().filter(|c| !c.is_control() || *c == '\n') {
                if page.chars().count() < PAGE_CHARS {
                    page.push(c);
                    self.dirty = true;
                }
            }
            self.wrapped_for = None;
        }
    }

    pub fn press(&mut self, cursor: (f32, f32), size: (f32, f32)) -> BookAction {
        let [first, second] = self.buttons(size);
        if self.titling {
            if first.contains(cursor) && !self.title.is_empty() {
                return BookAction::Edit(self.edit_packet(Some(self.title.clone())));
            }
            if second.contains(cursor) {
                self.titling = false;
            }
            return BookAction::None;
        }
        if first.contains(cursor) {
            return self.finish();
        }
        if self.editing && second.contains(cursor) {
            self.titling = true;
            return BookAction::None;
        }
        if self.page > 0 && Self::arrow(size, false).contains(cursor) {
            self.go(self.page - 1);
        } else if (self.page + 1 < self.count() || self.editing)
            && Self::arrow(size, true).contains(cursor)
        {
            self.next_page();
        } else if let Some((_, events)) = self.hits.iter().find(|(r, _)| r.contains(cursor))
            && let Some(click) = &events.click
        {
            if let ClickEvent::ChangePage(p) = click {
                let target = usize::try_from(p.saturating_sub(1)).unwrap_or(0);
                self.go(target);
                return BookAction::None;
            }
            return BookAction::Click(click.clone());
        }
        BookAction::None
    }

    fn wrap_current(&mut self, ui: &mut Ui) {
        let key = (self.page, self.pages.get(self.page).map_or(0, String::len));
        if self.wrapped_for == Some(key) {
            return;
        }
        let spans = if self.editing {
            vec![FlatSpan {
                text: self.pages[self.page].clone(),
                color: BLACK,
                bold: false,
                marks: 0,
                events: None,
            }]
        } else {
            self.written.get(self.page).cloned().unwrap_or_default()
        };
        self.wrapped = wrap_spans(ui, &spans, WRAP);
        self.wrapped.truncate(MAX_LINES);
        self.wrapped_for = Some(key);
    }

    pub fn draw(&mut self, ui: &mut Ui, cursor: (f32, f32), lang: &Lang, now: Instant) {
        let size = ui.size();
        let (w, h) = size;
        ui.rect(0.0, 0.0, w, h, rgba(0x101010, 0.75), 0.0);
        let left = Self::left(size);
        ui.rect(left + 20.0, TOP, 146.0, 180.0, rgb(0xe8d8b0), 0.0);
        let tr = |key: &str, fallback: &'static str| -> String {
            lang.get(key)
                .cloned()
                .unwrap_or_else(|| fallback.to_owned())
        };
        let [first, second] = self.buttons(size);
        if self.titling {
            let heading = tr("book.editTitle", "Enter Book Title:");
            ui.text(
                left + TEXT_X,
                TOP + TEXT_Y,
                &heading,
                TEXT_SIZE,
                Weight::Regular,
                rgb(BLACK),
            );
            let caret = if blink(now.saturating_duration_since(self.opened).as_millis()) {
                "_"
            } else {
                ""
            };
            let shown = format!("{}{caret}", self.title);
            ui.text(
                left + TEXT_X,
                TOP + TEXT_Y + 2.0 * LINE,
                &shown,
                TEXT_SIZE,
                Weight::Regular,
                rgb(BLACK),
            );
            let note = tr("book.byPlayer", "by Player");
            ui.text(
                left + TEXT_X,
                TOP + TEXT_Y + 4.0 * LINE,
                &note,
                TEXT_SIZE,
                Weight::Regular,
                rgb(0x404040),
            );
            draw_button(
                ui,
                first,
                &tr("book.finalizeButton", "Sign"),
                !self.title.is_empty(),
                first.contains(cursor),
                0xffffff,
            );
            draw_button(
                ui,
                second,
                &tr("gui.cancel", "Cancel"),
                true,
                second.contains(cursor),
                0xffffff,
            );
            return;
        }
        let count = self.count();
        if count > 0 {
            self.wrap_current(ui);
        }
        self.hits.clear();
        for (row, line) in self.wrapped.iter().enumerate() {
            let x = left + TEXT_X;
            let y = TOP + TEXT_Y + row as f32 * LINE;
            draw_spans(ui, (x, y), line, 1.0, false);
            let mut pen = x;
            for span in line {
                let width = ui.text_width(&span.text, TEXT_SIZE, Weight::Regular);
                if let Some(events) = &span.events
                    && events.click.is_some()
                {
                    self.hits
                        .push((Rect::new(pen, y, width, LINE), events.clone()));
                }
                pen += width;
            }
        }
        if self.editing && blink(now.saturating_duration_since(self.opened).as_millis()) {
            let row = self.wrapped.len().saturating_sub(1);
            let last = self.wrapped.get(row);
            let width: f32 = last
                .map(|l| {
                    l.iter()
                        .map(|s| ui.text_width(&s.text, TEXT_SIZE, Weight::Regular))
                        .sum()
                })
                .unwrap_or(0.0);
            let on_new_line = self.pages[self.page].ends_with('\n');
            let (cx, cy) = if on_new_line {
                (0.0, (row + 1) as f32)
            } else {
                (width, row as f32)
            };
            ui.text(
                left + TEXT_X + cx,
                TOP + TEXT_Y + cy * LINE,
                "_",
                TEXT_SIZE,
                Weight::Regular,
                rgb(BLACK),
            );
        }
        if count > 0 {
            let template = tr("book.pageIndicator", "Page %1$s of %2$s");
            let label = template
                .replacen("%1$s", &(self.page + 1).to_string(), 1)
                .replacen("%2$s", &count.to_string(), 1);
            let width = ui.text_width(&label, TEXT_SIZE, Weight::Regular);
            ui.text(
                left + SHEET_W - 44.0 - width,
                TOP + 16.0,
                &label,
                TEXT_SIZE,
                Weight::Regular,
                rgb(BLACK),
            );
        }
        for (forward, show) in [
            (false, self.page > 0),
            (true, self.page + 1 < count || self.editing),
        ] {
            if show {
                let rect = Self::arrow(size, forward);
                let lit = rect.contains(cursor);
                let glyph = if forward { ">" } else { "<" };
                ui.rect(
                    rect.x,
                    rect.y,
                    rect.w,
                    rect.h,
                    rgb(if lit { 0x806040 } else { 0x604020 }),
                    0.0,
                );
                let gw = ui.text_width(glyph, TEXT_SIZE, Weight::Regular);
                ui.text(
                    rect.x + (rect.w - gw) / 2.0,
                    rect.y + 2.0,
                    glyph,
                    TEXT_SIZE,
                    Weight::Regular,
                    rgb(0xffffff),
                );
            }
        }
        draw_button(
            ui,
            first,
            &tr("gui.done", "Done"),
            true,
            first.contains(cursor),
            0xffffff,
        );
        if self.editing {
            draw_button(
                ui,
                second,
                &tr("book.signButton", "Sign"),
                true,
                second.contains(cursor),
                0xffffff,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: (f32, f32) = (427.0, 240.0);

    fn now() -> Instant {
        Instant::now()
    }

    fn written(pages: &[&str]) -> BookScreen {
        let tags: Vec<Nbt> = pages.iter().map(|p| Nbt::String((*p).into())).collect();
        BookScreen::written(&tags, &Lang::new(), now())
    }

    fn draw(book: &mut BookScreen) {
        let mut ui = Ui::new();
        ui.begin(854, 480, 2.0);
        book.draw(&mut ui, (0.0, 0.0), &Lang::new(), now());
    }

    #[test]
    fn page_buttons_turn_pages_within_the_book() {
        let mut book = written(&["a", "b", "c"]);
        draw(&mut book);
        let forward = BookScreen::arrow(SIZE, true);
        let at = (forward.x + 1.0, forward.y + 1.0);
        book.press(at, SIZE);
        book.press(at, SIZE);
        assert_eq!(book.page, 2);
        book.press(at, SIZE);
        assert_eq!(book.page, 2, "no page past the last in a written book");
        let back = BookScreen::arrow(SIZE, false);
        book.press((back.x + 1.0, back.y + 1.0), SIZE);
        assert_eq!(book.page, 1);
    }

    #[test]
    fn done_closes_without_sending_anything_for_a_written_book() {
        let mut book = written(&["a"]);
        let [done, _] = book.buttons(SIZE);
        assert_eq!(
            book.press((done.x + 1.0, done.y + 1.0), SIZE),
            BookAction::Close
        );
        assert_eq!(book.key(KeyCode::Escape, None, false), BookAction::Close);
    }

    #[test]
    fn a_change_page_click_jumps_and_other_clicks_are_handed_up() {
        let event = |click: ClickEvent| {
            Nbt::Compound(vec![
                ("text".into(), Nbt::String("go".into())),
                (
                    "click_event".into(),
                    Nbt::Compound(match click {
                        ClickEvent::ChangePage(p) => vec![
                            ("action".into(), Nbt::String("change_page".into())),
                            ("page".into(), Nbt::Int(p)),
                        ],
                        ClickEvent::RunCommand(c) => vec![
                            ("action".into(), Nbt::String("run_command".into())),
                            ("command".into(), Nbt::String(c)),
                        ],
                        _ => unreachable!(),
                    }),
                ),
            ])
        };
        let pages = [
            event(ClickEvent::ChangePage(3)),
            Nbt::String("two".into()),
            Nbt::String("three".into()),
        ];
        let mut book = BookScreen::written(&pages, &Lang::new(), now());
        draw(&mut book);
        let (rect, _) = book.hits[0].clone();
        book.press((rect.x + 1.0, rect.y + 1.0), SIZE);
        assert_eq!(book.page, 2);

        let pages = [event(ClickEvent::RunCommand("home".into()))];
        let mut book = BookScreen::written(&pages, &Lang::new(), now());
        draw(&mut book);
        let (rect, _) = book.hits[0].clone();
        assert_eq!(
            book.press((rect.x + 1.0, rect.y + 1.0), SIZE),
            BookAction::Click(ClickEvent::RunCommand("home".into()))
        );
    }

    #[test]
    fn writing_then_done_sends_the_pages_once_changed() {
        let mut book = BookScreen::editable(vec![], 3, now());
        assert_eq!(book.key(KeyCode::Escape, None, false), BookAction::Close);
        book.key(KeyCode::KeyA, Some("hi"), false);
        book.key(KeyCode::Enter, None, false);
        book.key(KeyCode::KeyA, Some("yo"), false);
        draw(&mut book);
        let action = book.key(KeyCode::Escape, None, false);
        assert_eq!(
            action,
            BookAction::Edit(EditBook {
                slot: 3,
                pages: vec!["hi\nyo".into()],
                title: None
            })
        );
    }

    #[test]
    fn forward_on_the_last_page_adds_one_up_to_the_limit() {
        let mut book = BookScreen::editable(vec![String::new()], 0, now());
        for _ in 0..200 {
            book.key(KeyCode::PageDown, None, false);
        }
        assert_eq!(book.pages.len(), MAX_BOOK_PAGES);
    }

    #[test]
    fn signing_sends_the_title() {
        let mut book = BookScreen::editable(vec!["x".into()], 40, now());
        draw(&mut book);
        let [_, sign] = book.buttons(SIZE);
        book.press((sign.x + 1.0, sign.y + 1.0), SIZE);
        assert!(book.titling);
        book.key(KeyCode::KeyA, Some(&"t".repeat(40)), false);
        assert_eq!(book.title.chars().count(), TITLE_CHARS);
        draw(&mut book);
        let action = book.key(KeyCode::Enter, None, false);
        let BookAction::Edit(p) = action else {
            panic!("{action:?}")
        };
        assert_eq!(p.slot, 40);
        assert_eq!(p.title.as_deref().map(str::len), Some(TITLE_CHARS));
    }

    #[test]
    fn a_page_stops_at_the_vanilla_length() {
        let mut book = BookScreen::editable(vec![], 0, now());
        book.paste(&"x".repeat(5000));
        assert_eq!(book.pages[0].chars().count(), PAGE_CHARS);
    }
}
