use std::time::Instant;

use mako_assets::GUI_BOOK;
use mako_protocol::nbt::{Nbt, read_root, write_root};
use mako_protocol::play::ClientPacket;
use mako_protocol::play::serverbound::PluginMessage;
use mako_protocol::slot::write_slot;
use mako_render::{Ui, rgb};
use mako_world::ItemStack;

use crate::chat::{self, Translations};
use crate::font::BitmapFont;
use crate::sign_editor::json_line;
use crate::statistics::sheet_uv;
use crate::widgets::{self, BUTTON_H, Rect};

pub const WRITABLE_BOOK: u16 = 386;
pub const WRITTEN_BOOK: u16 = 387;
const BOOK_SIZE: f32 = 192.0;
const BOOK_TOP: f32 = 2.0;
const TEXT_WIDTH: f32 = 116.0;
const LINE_HEIGHT: f32 = 9.0;
const MAX_EDIT_HEIGHT: f32 = 128.0;
const MAX_PAGE_CHARS: usize = 256;
const MAX_PAGES: usize = 50;
const MAX_READ_PAGES: usize = 1024;
const MAX_READ_PAGE_CHARS: usize = 32767;
const MAX_TITLE_CHARS: usize = 16;
const BLINK_MILLIS: u128 = 300;
const CHANNEL_EDIT: &str = "MC|BEdit";
const CHANNEL_SIGN: &str = "MC|BSign";
const BLACK: u32 = 0;
const SECTION_SIGN: char = '\u{a7}';

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BookAction {
    Done,
    Sign,
    Finalize,
    Cancel,
    Next,
    Previous,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Book {
    unsigned: bool,
    pages: Vec<String>,
    current: usize,
    signing: bool,
    title: String,
    modified: bool,
    author: String,
    stack: ItemStack,
    opened: Instant,
}

impl Book {
    pub fn open(stack: ItemStack, author: &str, unsigned: bool, now: Instant) -> Self {
        // The server replaces the whole book with what the client sends. A book whose pages cannot
        // be read here opens to read only, so that nothing is overwritten.
        let unsigned = unsigned && !unreadable(&stack);
        let mut pages = pages_of(&stack, unsigned);
        if pages.is_empty() && unsigned {
            pages.push(String::new());
        }
        Self {
            unsigned,
            pages,
            current: 0,
            signing: false,
            title: String::new(),
            modified: false,
            author: author.to_string(),
            stack,
            opened: now,
        }
    }

    pub fn total_pages(&self) -> usize {
        self.pages.len().max(1)
    }

    pub fn page(&self) -> usize {
        self.current
    }

    pub fn is_signing(&self) -> bool {
        self.signing
    }

    pub fn modified(&self) -> bool {
        self.modified
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn next_visible(&self) -> bool {
        !self.signing && (self.current + 1 < self.total_pages() || self.unsigned)
    }

    pub fn previous_visible(&self) -> bool {
        !self.signing && self.current > 0
    }

    pub fn act(&mut self, action: BookAction) -> Option<Option<ClientPacket>> {
        match action {
            BookAction::Done => Some(self.packet(false)),
            BookAction::Sign => {
                if self.unsigned {
                    self.signing = true;
                }
                None
            }
            BookAction::Finalize => self.unsigned.then(|| self.packet(true)),
            BookAction::Cancel => {
                self.signing = false;
                None
            }
            BookAction::Next => {
                if self.current + 1 < self.total_pages() {
                    self.current += 1;
                } else if self.unsigned {
                    self.add_page();
                    if self.current + 1 < self.total_pages() {
                        self.current += 1;
                    }
                }
                None
            }
            BookAction::Previous => {
                self.current = self.current.saturating_sub(1);
                None
            }
        }
    }

    fn add_page(&mut self) {
        if self.pages.len() < MAX_PAGES {
            self.pages.push(String::new());
            self.modified = true;
        }
    }

    pub fn type_text(&mut self, font: &BitmapFont, text: &str) {
        if !self.unsigned {
            return;
        }
        for c in text.chars().filter(|&c| allowed(c)) {
            self.insert(font, c);
        }
    }

    fn insert(&mut self, font: &BitmapFont, c: char) {
        if self.signing {
            if self.title.chars().count() < MAX_TITLE_CHARS {
                self.title.push(c);
                self.modified = true;
            }
            return;
        }
        let Some(page) = self.pages.get(self.current) else {
            return;
        };
        let mut candidate = page.clone();
        candidate.push(c);
        let cursor = format!("{candidate}_");
        let height = wrap(font, &cursor, TEXT_WIDTH).len() as f32 * LINE_HEIGHT;
        if height <= MAX_EDIT_HEIGHT && candidate.chars().count() < MAX_PAGE_CHARS {
            self.pages[self.current] = candidate;
            self.modified = true;
        }
    }

    pub fn backspace(&mut self) {
        if !self.unsigned {
            return;
        }
        if self.signing {
            if self.title.pop().is_some() {
                self.modified = true;
            }
        } else if let Some(page) = self.pages.get_mut(self.current)
            && page.pop().is_some()
        {
            self.modified = true;
        }
    }

    pub fn enter(&mut self, font: &BitmapFont) -> Option<Option<ClientPacket>> {
        if !self.unsigned {
            return None;
        }
        if self.signing {
            return (!self.title.trim().is_empty()).then(|| self.packet(true));
        }
        self.insert(font, '\n');
        None
    }

    pub fn packet(&self, publish: bool) -> Option<ClientPacket> {
        if !self.unsigned || !self.modified {
            return None;
        }
        let mut pages = self.pages.clone();
        while pages.len() > 1 && pages.last().is_some_and(String::is_empty) {
            pages.pop();
        }
        let mut entries = match tag_of(&self.stack) {
            Some(Nbt::Compound(entries)) => entries,
            _ => Vec::new(),
        };
        let mut set = |key: &str, value: Nbt| {
            match entries.iter_mut().find(|(name, _)| name == key) {
                Some(entry) => entry.1 = value,
                None => entries.push((key.to_string(), value)),
            };
        };
        let mut item = WRITABLE_BOOK;
        let channel = if publish {
            set("author", Nbt::String(self.author.clone()));
            set("title", Nbt::String(self.title.trim().to_string()));
            set(
                "pages",
                Nbt::List(
                    pages
                        .iter()
                        .map(|page| Nbt::String(json_line(page)))
                        .collect(),
                ),
            );
            item = WRITTEN_BOOK;
            CHANNEL_SIGN
        } else {
            set(
                "pages",
                Nbt::List(pages.iter().cloned().map(Nbt::String).collect()),
            );
            CHANNEL_EDIT
        };
        let mut raw = Vec::new();
        write_root(&mut raw, Some(&Nbt::Compound(entries)));
        let mut stack = self.stack.clone();
        stack.item = item;
        stack.raw_tag = Some(raw.into_boxed_slice());
        let mut data = Vec::new();
        write_slot(&mut data, Some(&stack));
        Some(ClientPacket::PluginMessage(PluginMessage {
            channel: channel.to_string(),
            data,
        }))
    }

    fn left((w, _): (f32, f32)) -> f32 {
        ((w - BOOK_SIZE) / 2.0).floor()
    }

    pub fn button_rect(&self, size: (f32, f32), action: BookAction) -> Rect {
        let cx = (size.0 / 2.0).floor();
        let y = 4.0 + BOOK_SIZE;
        let left = Self::left(size);
        match action {
            BookAction::Next => Rect::new(left + 120.0, 156.0, 23.0, 13.0),
            BookAction::Previous => Rect::new(left + 38.0, 156.0, 23.0, 13.0),
            BookAction::Done if self.unsigned => Rect::new(cx + 2.0, y, 98.0, BUTTON_H),
            BookAction::Done => Rect::new(cx - 100.0, y, 200.0, BUTTON_H),
            BookAction::Sign | BookAction::Finalize => Rect::new(cx - 100.0, y, 98.0, BUTTON_H),
            BookAction::Cancel => Rect::new(cx + 2.0, y, 98.0, BUTTON_H),
        }
    }

    pub fn visible(&self, action: BookAction) -> bool {
        match action {
            BookAction::Next => self.next_visible(),
            BookAction::Previous => self.previous_visible(),
            BookAction::Done => !self.unsigned || !self.signing,
            BookAction::Sign => self.unsigned && !self.signing,
            BookAction::Cancel | BookAction::Finalize => self.unsigned && self.signing,
        }
    }

    fn enabled(&self, action: BookAction) -> bool {
        action != BookAction::Finalize || !self.title.trim().is_empty()
    }

    pub fn click(&self, size: (f32, f32), cursor: (f32, f32)) -> Option<BookAction> {
        const ALL: [BookAction; 6] = [
            BookAction::Done,
            BookAction::Sign,
            BookAction::Finalize,
            BookAction::Cancel,
            BookAction::Next,
            BookAction::Previous,
        ];
        ALL.into_iter().find(|&action| {
            self.visible(action)
                && self.enabled(action)
                && self.button_rect(size, action).contains(cursor)
        })
    }

    fn cursor_on(&self, now: Instant) -> bool {
        (now.saturating_duration_since(self.opened).as_millis() / BLINK_MILLIS).is_multiple_of(2)
    }

    pub fn draw(
        &self,
        ui: &mut Ui,
        font: &BitmapFont,
        lang: &Translations,
        size: (f32, f32),
        cursor: (f32, f32),
        now: Instant,
    ) {
        let left = Self::left(size);
        ui.sprite(
            left,
            BOOK_TOP,
            BOOK_SIZE,
            BOOK_SIZE,
            sheet_uv(GUI_BOOK, 0.0, 0.0, BOOK_SIZE, BOOK_SIZE),
            rgb(0xffffff),
        );
        if self.signing {
            self.draw_signing(ui, font, lang, left, now);
        } else {
            self.draw_page(ui, font, lang, left, now);
        }
        for action in [BookAction::Next, BookAction::Previous] {
            if !self.visible(action) {
                continue;
            }
            let rect = self.button_rect(size, action);
            let hover = rect.contains(cursor);
            let u = if hover { 23.0 } else { 0.0 };
            let v = if action == BookAction::Next {
                192.0
            } else {
                205.0
            };
            ui.sprite(
                rect.x,
                rect.y,
                23.0,
                13.0,
                sheet_uv(GUI_BOOK, u, v, 23.0, 13.0),
                rgb(0xffffff),
            );
        }
        for (action, key, fallback) in [
            (BookAction::Done, "gui.done", "Done"),
            (BookAction::Sign, "book.signButton", "Sign"),
            (
                BookAction::Finalize,
                "book.finalizeButton",
                "Sign and Close",
            ),
            (BookAction::Cancel, "gui.cancel", "Cancel"),
        ] {
            if self.visible(action) {
                let label = lang.get(key).unwrap_or(fallback);
                widgets::button(
                    ui,
                    font,
                    self.button_rect(size, action),
                    label,
                    self.enabled(action),
                    cursor,
                );
            }
        }
    }

    fn draw_signing(
        &self,
        ui: &mut Ui,
        font: &BitmapFont,
        lang: &Translations,
        left: f32,
        now: Instant,
    ) {
        let top = BOOK_TOP;
        let mut title = self.title.clone();
        if self.unsigned {
            ui.typing_at(left + 36.0, top + 48.0, TEXT_WIDTH, LINE_HEIGHT);
            title.push('_');
            if !self.cursor_on(now) {
                title.pop();
                title.push(' ');
            }
        }
        let prompt = lang.get("book.editTitle").unwrap_or("Enter Book Title:");
        let centered = |text: &str| left + 36.0 + ((116.0 - font.width(text)) / 2.0).floor();
        font.draw_flat(ui, centered(prompt), top + 32.0, prompt, rgb(BLACK));
        font.draw_flat(ui, centered(&title), top + 48.0, &title, rgb(BLACK));
        let by = format(lang, "book.byAuthor", "by %1$s", &[&self.author]);
        font.draw_flat(ui, centered(&by), top + 58.0, &by, rgb(0x555555));
        let warning = lang
            .get("book.finalizeWarning")
            .unwrap_or("Note! When you sign the book, it will no longer be editable.");
        for (index, line) in wrap(font, warning, TEXT_WIDTH).iter().enumerate() {
            font.draw_flat(
                ui,
                left + 36.0,
                top + 80.0 + index as f32 * LINE_HEIGHT,
                line,
                rgb(BLACK),
            );
        }
    }

    fn draw_page(
        &self,
        ui: &mut Ui,
        font: &BitmapFont,
        lang: &Translations,
        left: f32,
        now: Instant,
    ) {
        let top = BOOK_TOP;
        let indicator = format(
            lang,
            "book.pageIndicator",
            "Page %1$d of %2$d",
            &[
                &(self.current + 1).to_string(),
                &self.total_pages().to_string(),
            ],
        );
        let x = left - font.width(&indicator) + BOOK_SIZE - 44.0;
        font.draw_flat(ui, x, top + 16.0, &indicator, rgb(BLACK));
        let page = self.pages.get(self.current).map_or("", String::as_str);
        let text = if self.unsigned {
            let mut text = page.to_string();
            text.push(if self.cursor_on(now) { '_' } else { ' ' });
            text
        } else {
            read_text(page)
        };
        let lines = wrap(font, &text, TEXT_WIDTH);
        let visible = (MAX_EDIT_HEIGHT / LINE_HEIGHT) as usize;
        if self.unsigned {
            let row = lines.len().clamp(1, visible) - 1;
            let y = top + 32.0 + row as f32 * LINE_HEIGHT;
            ui.typing_at(left + 36.0, y, TEXT_WIDTH, LINE_HEIGHT);
        }
        for (index, line) in lines.iter().take(visible).enumerate() {
            font.draw_flat(
                ui,
                left + 36.0,
                top + 32.0 + index as f32 * LINE_HEIGHT,
                line,
                rgb(BLACK),
            );
        }
    }
}

fn allowed(c: char) -> bool {
    c >= ' ' && c != '\u{7f}' && c != SECTION_SIGN
}

fn tag_of(stack: &ItemStack) -> Option<Nbt> {
    let mut raw = stack.raw_tag.as_deref()?;
    read_root(&mut raw).ok().flatten()
}

fn unreadable(stack: &ItemStack) -> bool {
    stack.tag_hash != 0 && tag_of(stack).is_none()
}

fn pages_of(stack: &ItemStack, unsigned: bool) -> Vec<String> {
    let Some(Nbt::Compound(entries)) = tag_of(stack) else {
        return Vec::new();
    };
    let Some((_, Nbt::List(pages))) = entries.into_iter().find(|(name, _)| name == "pages") else {
        return Vec::new();
    };
    let (max_pages, max_chars) = if unsigned {
        (MAX_PAGES, MAX_PAGE_CHARS)
    } else {
        (MAX_READ_PAGES, MAX_READ_PAGE_CHARS)
    };
    pages
        .into_iter()
        .filter_map(|page| match page {
            Nbt::String(text) => Some(text.chars().take(max_chars).collect()),
            _ => None,
        })
        .take(max_pages)
        .collect()
}

fn read_text(page: &str) -> String {
    chat::plain(&chat::parse(page, &Translations::default()))
}

fn format(lang: &Translations, key: &str, fallback: &str, args: &[&str]) -> String {
    let mut text = lang.get(key).unwrap_or(fallback).to_string();
    for (index, arg) in args.iter().enumerate() {
        for marker in ["s", "d"] {
            text = text.replace(&format!("%{}${marker}", index + 1), arg);
        }
    }
    text
}

pub fn wrap(font: &BitmapFont, text: &str, width: f32) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        let mut line = String::new();
        for word in paragraph.split(' ') {
            let candidate = if line.is_empty() {
                word.to_string()
            } else {
                format!("{line} {word}")
            };
            if font.width(&candidate) <= width {
                line = candidate;
                continue;
            }
            if !line.is_empty() {
                lines.push(std::mem::take(&mut line));
            }
            let mut rest = word.to_string();
            while font.width(&rest) > width {
                let mut cut = String::new();
                for c in rest.chars() {
                    cut.push(c);
                    if font.width(&cut) > width {
                        cut.pop();
                        break;
                    }
                }
                if cut.is_empty() {
                    break;
                }
                rest = rest[cut.len()..].to_string();
                lines.push(cut);
            }
            line = rest;
        }
        lines.push(line);
    }
    lines
}

#[cfg(test)]
mod tests {
    use mako_protocol::packet::Packet;
    use mako_protocol::play::clientbound::SetSlot;

    use super::*;

    fn font() -> BitmapFont {
        BitmapFont::from_atlas(&[])
    }

    fn stack_with(pages: &[&str], extra: Vec<(String, Nbt)>) -> ItemStack {
        let mut entries = extra;
        entries.push((
            "pages".into(),
            Nbt::List(pages.iter().map(|p| Nbt::String((*p).into())).collect()),
        ));
        let mut raw = Vec::new();
        write_root(&mut raw, Some(&Nbt::Compound(entries)));
        let mut stack = ItemStack::new(WRITABLE_BOOK, 1, 0);
        stack.raw_tag = Some(raw.into_boxed_slice());
        stack
    }

    fn editing(pages: &[&str]) -> Book {
        Book::open(stack_with(pages, Vec::new()), "Steve", true, Instant::now())
    }

    fn decoded(packet: ClientPacket) -> (String, ItemStack) {
        let ClientPacket::PluginMessage(message) = packet else {
            panic!("expected a plugin message");
        };
        let stack = mako_protocol::slot::read_window_slot(&mut message.data.as_slice())
            .expect("slot")
            .expect("stack");
        (message.channel, stack)
    }

    fn tag(stack: &ItemStack) -> Nbt {
        read_root(&mut stack.raw_tag.as_deref().expect("tag"))
            .expect("nbt")
            .expect("root")
    }

    #[test]
    fn pages_load_from_the_item_tag() {
        let book = editing(&["one", "two"]);
        assert_eq!(book.total_pages(), 2);
        let empty = Book::open(
            ItemStack::new(WRITABLE_BOOK, 1, 0),
            "Steve",
            true,
            Instant::now(),
        );
        assert_eq!(empty.total_pages(), 1);
        let written = Book::open(
            ItemStack::new(WRITTEN_BOOK, 1, 0),
            "Steve",
            false,
            Instant::now(),
        );
        assert_eq!(written.total_pages(), 1);
    }

    #[test]
    fn page_turn_buttons_follow_the_vanilla_rules() {
        let mut book = editing(&["one"]);
        assert!(book.next_visible());
        assert!(!book.previous_visible());
        book.act(BookAction::Next);
        assert_eq!((book.page(), book.total_pages()), (1, 2));
        assert!(book.modified());
        assert!(book.previous_visible());
        book.act(BookAction::Previous);
        assert_eq!(book.page(), 0);
        let mut read = Book::open(
            stack_with(&["a", "b"], Vec::new()),
            "Steve",
            false,
            Instant::now(),
        );
        assert!(read.next_visible());
        read.act(BookAction::Next);
        assert!(!read.next_visible());
        assert!(!read.modified());
    }

    #[test]
    fn typing_stops_at_the_page_limits() {
        let mut book = editing(&[""]);
        book.type_text(&font(), &"a".repeat(400));
        assert!(book.pages[0].chars().count() < MAX_PAGE_CHARS);
        let mut tall = editing(&[""]);
        for _ in 0..40 {
            tall.type_text(&font(), "x\n");
            tall.enter(&font());
        }
        let lines = wrap(&font(), &format!("{}_", tall.pages[0]), TEXT_WIDTH).len();
        assert!(lines as f32 * LINE_HEIGHT <= MAX_EDIT_HEIGHT);
        let mut dropped = editing(&[""]);
        dropped.type_text(&font(), "a\u{a7}b\u{7f}c");
        assert_eq!(dropped.pages[0], "abc");
    }

    #[test]
    fn done_sends_the_edit_with_trailing_empty_pages_trimmed() {
        let mut book = editing(&["Hello"]);
        assert!(matches!(book.act(BookAction::Done), Some(None)));
        book.type_text(&font(), "!");
        book.act(BookAction::Next);
        book.act(BookAction::Next);
        let Some(Some(packet)) = book.act(BookAction::Done) else {
            panic!("expected a packet");
        };
        let (channel, stack) = decoded(packet);
        assert_eq!(channel, "MC|BEdit");
        assert_eq!(stack.item, WRITABLE_BOOK);
        let tag = tag(&stack);
        let pages = tag.get("pages").and_then(Nbt::as_list).expect("pages");
        assert_eq!(pages, [Nbt::String("Hello!".into())]);
    }

    #[test]
    fn signing_sends_title_author_and_json_pages() {
        let extra = vec![("keep".to_string(), Nbt::Int(7))];
        let mut book = Book::open(
            stack_with(&["Say \"hi\""], extra),
            "Steve",
            true,
            Instant::now(),
        );
        book.type_text(&font(), "x");
        book.act(BookAction::Sign);
        assert!(book.is_signing());
        assert!(book.click((427.0, 240.0), (0.0, 0.0)).is_none());
        assert!(book.enter(&font()).is_none());
        book.type_text(&font(), &"T".repeat(30));
        assert_eq!(book.title().chars().count(), MAX_TITLE_CHARS);
        let Some(Some(packet)) = book.enter(&font()) else {
            panic!("expected a packet");
        };
        let (channel, stack) = decoded(packet);
        assert_eq!(channel, "MC|BSign");
        assert_eq!(stack.item, WRITTEN_BOOK);
        let tag = tag(&stack);
        assert_eq!(tag.str("author"), Some("Steve"));
        assert_eq!(tag.str("title"), Some("T".repeat(16).as_str()));
        assert_eq!(tag.int("keep"), Some(7));
        let pages = tag.get("pages").and_then(Nbt::as_list).expect("pages");
        assert_eq!(pages, [Nbt::String("\"Say \\\"hi\\\"x\"".into())]);
    }

    fn from_server(stack: &ItemStack) -> ItemStack {
        let packet = SetSlot {
            window_id: 0,
            slot: 36,
            item: Some(stack.clone()),
        };
        let bytes = packet.encode().expect("encode");
        let item = SetSlot::decode(&bytes).expect("decode").item;
        item.expect("stack")
    }

    #[test]
    fn a_long_book_keeps_its_other_pages_after_an_edit() {
        let page = "\u{44f}".repeat(240);
        let held = from_server(&stack_with(&[page.as_str(); 40], Vec::new()));
        let mut book = Book::open(held, "Steve", true, Instant::now());
        assert_eq!(book.total_pages(), 40);
        book.type_text(&font(), "x");
        let Some(Some(packet)) = book.act(BookAction::Done) else {
            panic!("expected a packet");
        };
        let tag = tag(&decoded(packet).1);
        let pages = tag.get("pages").and_then(Nbt::as_list).expect("pages");
        assert_eq!(pages[0], Nbt::String(format!("{page}x")));
        assert_eq!(pages[1..], vec![Nbt::String(page); 39]);

        let text = format!("\"{}\"", "\u{44f}".repeat(700));
        let mut written = stack_with(&[text.as_str(); 20], Vec::new());
        written.item = WRITTEN_BOOK;
        let read = Book::open(from_server(&written), "Steve", false, Instant::now());
        assert_eq!(read.total_pages(), 20);
    }

    #[test]
    fn a_book_that_cannot_be_read_is_never_sent() {
        let mut held = stack_with(&["one", "two"], Vec::new());
        held.tag_hash = 1;
        held.raw_tag = None;
        let mut book = Book::open(held, "Steve", true, Instant::now());
        book.type_text(&font(), "x");
        book.act(BookAction::Next);
        assert!(!book.visible(BookAction::Sign));
        assert!(matches!(book.act(BookAction::Done), Some(None)));
    }

    #[test]
    fn cancel_goes_back_and_finalize_needs_a_title() {
        let mut book = editing(&["a"]);
        book.type_text(&font(), "b");
        book.act(BookAction::Sign);
        assert!(book.visible(BookAction::Finalize));
        assert!(!book.enabled(BookAction::Finalize));
        assert!(!book.visible(BookAction::Done));
        book.act(BookAction::Cancel);
        assert!(!book.is_signing());
        assert!(book.visible(BookAction::Done));
    }

    #[test]
    fn reading_ignores_edits_and_unmodified_books_send_nothing() {
        let mut read = Book::open(
            stack_with(&["{\"text\":\"hi\"}"], Vec::new()),
            "Steve",
            false,
            Instant::now(),
        );
        read.type_text(&font(), "x");
        read.backspace();
        assert!(read.act(BookAction::Finalize).is_none());
        assert!(matches!(read.act(BookAction::Done), Some(None)));
        assert_eq!(read_text("{\"text\":\"hi\"}"), "hi");
        assert_eq!(read_text("plain"), "plain");
    }

    #[test]
    fn wrapping_breaks_words_and_keeps_newlines() {
        let f = font();
        let lines = wrap(&f, "aa bb\ncc", f.width("aa bb"));
        assert_eq!(lines, ["aa bb", "cc"]);
        let narrow = wrap(&f, "aaaa bbbb", f.width("aaaa"));
        assert_eq!(narrow, ["aaaa", "bbbb"]);
        let split = wrap(&f, "abcdefgh", f.width("abc"));
        assert_eq!(split.concat(), "abcdefgh");
        assert!(split.iter().all(|l| f.width(l) <= f.width("abc")));
    }

    #[test]
    fn both_modes_draw() {
        let mut ui = Ui::new();
        let lang = Translations::default();
        for book in [editing(&["text"]), {
            let mut b = editing(&["text"]);
            b.act(BookAction::Sign);
            b
        }] {
            ui.begin(854, 480, 2.0);
            book.draw(
                &mut ui,
                &font(),
                &lang,
                (427.0, 240.0),
                (1.0, 1.0),
                Instant::now(),
            );
        }
    }
}
