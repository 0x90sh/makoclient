//! The text box of several lines a dialog can ask for, measured on the real client
//! (`1.21.11-screens-dialogs/31_multiline`, `-dialogs3/50_multiline`): words wrap, a line too many
//! is refused, up and down keep the place across, Home and End stay in the shown line.

use std::collections::HashMap;

use mako_inventory::text_edit::{Clipboard, allowed_char};
use mako_render::{Ui, Weight, rgb};
use winit::keyboard::KeyCode;

use crate::v774_dialog::Multiline;
use crate::v774_options::shadowed;
use crate::v774_server_screens::approx_char_width;
use crate::widgets::Rect;

const LINE: f32 = 9.0;
const PAD: f32 = 4.0;
const SIZE: f32 = 8.0;
const DEFAULT_LINES: usize = 4;
const MAX_HEIGHT: f32 = 512.0;
const TEXT: u32 = 0xdddddd;
const COUNTER: u32 = 0x9e9e9e;
const BAR_W: f32 = 6.0;
const MIN_THUMB: f32 = 32.0;

#[derive(Debug)]
pub struct TextArea {
    text: Vec<char>,
    cursor: usize,
    anchor: usize,
    max_units: usize,
    max_lines: Option<usize>,
    pub width: f32,
    pub height: f32,
    scroll: f32,
    /// Advances of the font for every character it was asked about.
    widths: HashMap<char, f32>,
}

impl TextArea {
    pub fn new(initial: &str, max_units: usize, width: f32, shape: Multiline) -> Self {
        let lines = shape.max_lines.unwrap_or(DEFAULT_LINES) as f32;
        let height = shape
            .height
            .map_or((lines * LINE + 2.0 * PAD).min(MAX_HEIGHT), |h| h as f32);
        let mut area = Self {
            text: Vec::new(),
            cursor: 0,
            anchor: 0,
            max_units,
            max_lines: shape.max_lines,
            width,
            height,
            scroll: 0.0,
            widths: HashMap::new(),
        };
        area.insert(initial);
        area
    }

    pub fn text(&self) -> String {
        self.text.iter().collect()
    }

    fn units(text: &[char]) -> usize {
        text.iter().map(|c| c.len_utf16()).sum()
    }

    fn advance(&self, c: char) -> f32 {
        let known = self.widths.get(&c).copied();
        known.unwrap_or_else(|| approx_char_width(c))
    }

    fn width_of(&self, from: usize, to: usize) -> f32 {
        self.text[from..to].iter().map(|&c| self.advance(c)).sum()
    }

    /// Where each shown line begins and ends; the space or line break it ends at is in neither.
    fn rows(&self) -> Vec<(usize, usize)> {
        #[cfg(test)]
        tests::WRAPS.set(tests::WRAPS.get() + 1);
        let room = self.width - 2.0 * PAD;
        let mut rows = Vec::new();
        let (mut start, mut used, mut space) = (0, 0.0, None);
        let mut at = 0;
        while at < self.text.len() {
            let c = self.text[at];
            if c == '\n' {
                rows.push((start, at));
                (start, used, space) = (at + 1, 0.0, None);
                at += 1;
                continue;
            }
            if c == ' ' {
                space = Some(at);
            }
            used += self.advance(c);
            if used > room && at > start {
                let (end, next) = match space {
                    Some(space) if space > start => (space, space + 1),
                    _ => (at, at),
                };
                rows.push((start, end));
                (start, used, space) = (next, 0.0, None);
                at = next;
                continue;
            }
            at += 1;
        }
        rows.push((start, self.text.len()));
        rows
    }

    fn row_of(rows: &[(usize, usize)], cursor: usize) -> usize {
        rows.iter()
            .rposition(|(start, _)| *start <= cursor)
            .unwrap_or(0)
    }

    fn selection(&self) -> Option<(usize, usize)> {
        (self.cursor != self.anchor)
            .then(|| (self.cursor.min(self.anchor), self.cursor.max(self.anchor)))
    }

    fn remove(&mut self, from: usize, to: usize) {
        self.text.drain(from..to);
        self.cursor = from;
        self.anchor = from;
    }

    pub fn insert(&mut self, text: &str) {
        if let Some((from, to)) = self.selection() {
            self.remove(from, to);
        }
        let mut room = self.max_units.saturating_sub(Self::units(&self.text));
        let fits = |c: &char| {
            let left = room.checked_sub(c.len_utf16());
            room = left.unwrap_or(0);
            left.is_some()
        };
        let new: Vec<char> = text
            .chars()
            .filter(|c| *c == '\n' || allowed_char(*c))
            .take_while(fits)
            .collect();
        let at = self.cursor;
        self.text.splice(at..at, new.iter().copied());
        self.cursor = at + new.len();
        if let Some(max) = self.max_lines
            && self.rows().len() > max
        {
            // As much of it as leaves no line too many, found by halves: a server can send long
            // texts.
            let (mut good, mut bad) = (0, new.len());
            while good + 1 < bad {
                let half = good.midpoint(bad);
                self.text.drain(at..self.cursor);
                self.text.splice(at..at, new[..half].iter().copied());
                self.cursor = at + half;
                if self.rows().len() > max {
                    bad = half;
                } else {
                    good = half;
                }
            }
            self.text.drain(at..self.cursor);
            self.text.splice(at..at, new[..good].iter().copied());
            self.cursor = at + good;
        }
        self.anchor = self.cursor;
        self.follow();
    }

    fn go(&mut self, to: usize, select: bool) {
        self.cursor = to.min(self.text.len());
        if !select {
            self.anchor = self.cursor;
        }
        self.follow();
    }

    /// The character of row `row` nearest under `x`, counted from the row's left end.
    fn at_x(&self, (start, end): (usize, usize), x: f32) -> usize {
        let mut used = 0.0;
        for at in start..end {
            used += self.advance(self.text[at]);
            if used > x {
                return at;
            }
        }
        end
    }

    fn move_rows(&mut self, by: isize, select: bool) {
        let rows = self.rows();
        let row = Self::row_of(&rows, self.cursor);
        let x = self.width_of(rows[row].0, self.cursor);
        let target = row.saturating_add_signed(by).min(rows.len() - 1);
        self.go(self.at_x(rows[target], x), select);
    }

    fn word(&self, forward: bool) -> usize {
        let mut at = self.cursor;
        if forward {
            while at < self.text.len() && !self.text[at].is_whitespace() {
                at += 1;
            }
            while at < self.text.len() && self.text[at].is_whitespace() {
                at += 1;
            }
        } else {
            while at > 0 && self.text[at - 1].is_whitespace() {
                at -= 1;
            }
            while at > 0 && !self.text[at - 1].is_whitespace() {
                at -= 1;
            }
        }
        at
    }

    pub fn key(
        &mut self,
        code: KeyCode,
        text: Option<&str>,
        ctrl: bool,
        shift: bool,
        clipboard: &mut dyn Clipboard,
    ) {
        let next = |step: usize, back: bool| {
            if back {
                self.cursor.saturating_sub(step)
            } else {
                self.cursor + step
            }
        };
        match code {
            KeyCode::ArrowLeft if ctrl => self.go(self.word(false), shift),
            KeyCode::ArrowRight if ctrl => self.go(self.word(true), shift),
            KeyCode::ArrowLeft => self.go(next(1, true), shift),
            KeyCode::ArrowRight => self.go(next(1, false), shift),
            KeyCode::ArrowUp if !ctrl => self.move_rows(-1, shift),
            KeyCode::ArrowDown if !ctrl => self.move_rows(1, shift),
            // From the ninth of nine lines to the first and back (`50_multiline`).
            KeyCode::PageUp => self.go(0, shift),
            KeyCode::PageDown => self.go(self.text.len(), shift),
            KeyCode::Home if ctrl => self.go(0, shift),
            KeyCode::End if ctrl => self.go(self.text.len(), shift),
            KeyCode::Home | KeyCode::End => {
                let rows = self.rows();
                let (start, end) = rows[Self::row_of(&rows, self.cursor)];
                self.go(if code == KeyCode::Home { start } else { end }, shift);
            }
            KeyCode::Enter | KeyCode::NumpadEnter => self.insert("\n"),
            KeyCode::Backspace | KeyCode::Delete => {
                let forward = code == KeyCode::Delete;
                let to = match (ctrl, forward) {
                    (true, _) => self.word(forward),
                    (false, true) => (self.cursor + 1).min(self.text.len()),
                    (false, false) => self.cursor.saturating_sub(1),
                };
                let (from, to) = self
                    .selection()
                    .unwrap_or((self.cursor.min(to), self.cursor.max(to)));
                self.remove(from, to);
                self.follow();
            }
            KeyCode::KeyA if ctrl => {
                self.anchor = 0;
                self.cursor = self.text.len();
            }
            KeyCode::KeyC | KeyCode::KeyX if ctrl => {
                if let Some((from, to)) = self.selection() {
                    clipboard.set(&self.text[from..to].iter().collect::<String>());
                    if code == KeyCode::KeyX {
                        self.remove(from, to);
                        self.follow();
                    }
                }
            }
            KeyCode::KeyV if ctrl => {
                if let Some(text) = clipboard.get() {
                    self.insert(&text.replace("\r\n", "\n"));
                }
            }
            _ if !ctrl => {
                if let Some(text) = text {
                    self.insert(text);
                }
            }
            _ => {}
        }
    }

    fn scroll_room(&self, rows: usize) -> f32 {
        (rows as f32 * LINE + 2.0 * PAD - self.height).max(0.0)
    }

    /// Scrolls so that the caret's line is inside the box.
    fn follow(&mut self) {
        let rows = self.rows();
        let top = Self::row_of(&rows, self.cursor) as f32 * LINE;
        // A caret still inside the box moves nothing, even in the margin at the bottom
        // (`50_multiline`, frames 3 and 5).
        if top + LINE > self.scroll + self.height {
            self.scroll = top + LINE + 2.0 * PAD - self.height;
        }
        let scroll = self.scroll.min(top);
        self.scroll = scroll.clamp(0.0, self.scroll_room(rows.len()));
    }

    /// Puts the caret where the box, which has its corner at `origin`, was pressed.
    pub fn press(&mut self, origin: (f32, f32), cursor: (f32, f32), select: bool) {
        let rows = self.rows();
        let row = ((cursor.1 - origin.1 - PAD + self.scroll) / LINE).max(0.0) as usize;
        let row = rows[row.min(rows.len() - 1)];
        self.go(self.at_x(row, cursor.0 - origin.0 - PAD), select);
    }

    /// Draws the box with its corner at `(x, y)`, clipped to `clip` like the list it is in.
    pub fn draw(
        &mut self,
        ui: &mut Ui,
        (x, y): (f32, f32),
        focused: bool,
        caret: bool,
        clip: Option<Rect>,
    ) {
        for c in &self.text {
            if *c != '\n' && !self.widths.contains_key(c) {
                let width = ui.text_width(c.encode_utf8(&mut [0; 4]), SIZE, Weight::Regular);
                self.widths.insert(*c, width);
            }
        }
        let frame = if focused { 0xffffff } else { 0xa0a0a0 };
        ui.rect(x, y, self.width, self.height, rgb(frame), 0.0);
        let inside = Rect::new(x + 1.0, y + 1.0, self.width - 2.0, self.height - 2.0);
        ui.rect(inside.x, inside.y, inside.w, inside.h, rgb(0), 0.0);
        let shown = clip.map_or(inside, |clip| {
            let top = inside.y.max(clip.y);
            let bottom = (inside.y + inside.h).min(clip.y + clip.h);
            Rect::new(inside.x, top, inside.w, (bottom - top).max(0.0))
        });
        let rows = self.rows();
        let selection = self.selection();
        let caret_row = Self::row_of(&rows, self.cursor);
        ui.set_clip(Some((shown.x, shown.y, shown.w, shown.h)));
        for (index, &(start, end)) in rows.iter().enumerate() {
            let at = y + PAD + index as f32 * LINE - self.scroll;
            if at + LINE < shown.y || at > shown.y + shown.h {
                continue;
            }
            let line: String = self.text[start..end].iter().collect();
            shadowed(ui, x + PAD, at, &line, TEXT);
            if let Some((from, to)) = selection
                && from < end.max(start + 1)
                && to > start
            {
                let left = self.width_of(start, from.clamp(start, end));
                let right = self.width_of(start, to.clamp(start, end));
                let color = mako_render::rgba(0x0000ff, 0.5);
                ui.rect(x + PAD + left, at, right - left, LINE, color, 0.0);
            }
            if focused && caret && index == caret_row {
                let pen = x + PAD + self.width_of(start, self.cursor.min(end));
                if self.cursor >= self.text.len() {
                    shadowed(ui, pen, at, "_", TEXT);
                } else {
                    ui.rect(pen, at - 1.0, 1.0, LINE + 1.0, rgb(TEXT), 0.0);
                }
            }
        }
        ui.set_clip(clip.map(|c| (c.x, c.y, c.w, c.h)));
        let room = self.scroll_room(rows.len());
        if room > 0.0 {
            let content = self.height + room;
            let thumb = (self.height * self.height / content)
                .floor()
                .clamp(MIN_THUMB, self.height.max(MIN_THUMB));
            let top = y + ((self.height - thumb) * self.scroll / room).floor();
            let left = x + self.width;
            ui.rect(left, y, BAR_W, self.height, rgb(0), 0.0);
            ui.rect(left, top, BAR_W, thumb, rgb(0x808080), 0.0);
            ui.rect(left, top, BAR_W - 1.0, thumb - 1.0, rgb(0xc0c0c0), 0.0);
        }
        let count = format!("{}/{}", Self::units(&self.text), self.max_units);
        let width = ui.text_width(&count, SIZE, Weight::Regular);
        let (left, top) = (x + self.width - width, y + self.height + PAD);
        shadowed(ui, left, top, &count, COUNTER);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    thread_local! {
        pub(super) static WRAPS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }

    struct NoClipboard;

    impl Clipboard for NoClipboard {
        fn get(&mut self) -> Option<String> {
            None
        }

        fn set(&mut self, _text: &str) {}
    }

    fn area(initial: &str, max_lines: Option<usize>) -> TextArea {
        let shape = Multiline {
            max_lines,
            height: None,
        };
        TextArea::new(initial, 200, 200.0, shape)
    }

    fn press(area: &mut TextArea, code: KeyCode) {
        area.key(code, None, false, false, &mut NoClipboard);
    }

    /// The keys and texts of the recorded scene `31_multiline` and what the server got.
    #[test]
    fn typing_moving_and_the_line_limit_are_the_real_ones() {
        let mut area = area("First", Some(5));
        area.insert(" line");
        press(&mut area, KeyCode::Enter);
        area.insert("Second line that is long enough to wrap inside of the box");
        press(&mut area, KeyCode::ArrowUp);
        area.insert("X");
        press(&mut area, KeyCode::ArrowDown);
        area.insert("Y");
        press(&mut area, KeyCode::Home);
        area.insert("H");
        press(&mut area, KeyCode::End);
        area.insert("E");
        for i in 0..4 {
            press(&mut area, KeyCode::Enter);
            area.insert(&format!("L{i}"));
        }
        assert_eq!(
            area.text(),
            "First line\nSecond line that is lonXg enough to Hwrap inside of the boxYE\nL0\nL1L2L3"
        );
    }

    #[test]
    fn heights_follow_the_lines_unless_the_server_gives_one() {
        assert_eq!(area("", None).height, 44.0);
        assert_eq!(area("", Some(2)).height, 26.0);
        assert_eq!(area("", Some(500)).height, 512.0);
        let shape = Multiline {
            max_lines: Some(2),
            height: Some(60),
        };
        assert_eq!(TextArea::new("", 9, 200.0, shape).height, 60.0);
    }

    #[test]
    fn a_long_text_scrolls_with_the_caret() {
        let mut area = area("", None);
        for _ in 0..9 {
            press(&mut area, KeyCode::Enter);
        }
        assert_eq!(area.scroll, 54.0);
        area.key(KeyCode::Home, None, true, false, &mut NoClipboard);
        assert_eq!(area.scroll, 0.0);
        press(&mut area, KeyCode::PageDown);
        assert_eq!(area.scroll, 54.0);
        press(&mut area, KeyCode::PageUp);
        assert_eq!(area.scroll, 0.0);
    }

    /// A server may send 32 boxes with 4096 characters each in one packet.
    #[test]
    fn a_long_text_goes_in_without_wrapping_it_for_every_character() {
        let long = "word ".repeat(819);
        for max_lines in [None, Some(5), Some(4096)] {
            let shape = Multiline {
                max_lines,
                height: None,
            };
            WRAPS.set(0);
            let area = TextArea::new(&long, 4096, 200.0, shape);
            assert!(WRAPS.get() <= 32, "{max_lines:?}: {}", WRAPS.get());
            let lines = area.rows().len();
            assert!(lines <= max_lines.unwrap_or(usize::MAX));
            assert!(max_lines != Some(5) || lines == 5, "as much as fits");
        }
        // One more character is one line more.
        let mut full = area("", Some(2));
        full.insert(&"wwwwwwwwww ".repeat(20));
        let text = full.text();
        full.insert("w w w w w w w w w w");
        assert_eq!(full.rows().len(), 2);
        assert!(full.text().starts_with(&text));
    }

    #[test]
    fn odd_text_never_panics() {
        let mut area = area(&"\u{1f600} \n".repeat(50), Some(3));
        for code in [
            KeyCode::PageUp,
            KeyCode::PageDown,
            KeyCode::Backspace,
            KeyCode::Delete,
            KeyCode::ArrowLeft,
            KeyCode::End,
        ] {
            for ctrl in [false, true] {
                area.key(code, None, ctrl, true, &mut NoClipboard);
            }
        }
        let shape = Multiline {
            max_lines: None,
            height: Some(1),
        };
        let mut narrow = TextArea::new("wide words", 50, 1.0, shape);
        narrow.press((0.0, 0.0), (50.0, 50.0), false);
        press(&mut narrow, KeyCode::PageDown);
    }
}
