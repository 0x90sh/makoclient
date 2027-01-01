//! The one-line text box of the menus (the creative and recipe book searches,
//! the anvil name), measured from frames of the real 1.21.11 client.

use std::cell::{Cell, RefCell};
use std::time::Instant;

use mako_inventory::text_edit::{Clipboard, EditKey, TextEdit, allowed_char};
use mako_render::{Ui, rgb};
use winit::keyboard::KeyCode;

#[cfg(not(test))]
use crate::clipboard::SystemClipboard;
use crate::text_field::{blink, edit_key};
use crate::v774_containers::{TEXT_SIZE, label};

/// The modifiers held with a key.
#[derive(Debug, Clone, Copy, Default)]
pub struct Mods {
    pub ctrl: bool,
    pub shift: bool,
}

/// The tests leave the clipboard of the computer alone.
#[cfg(test)]
type SystemClipboard = Board;

/// Puts `text` on the clipboard, as another program would.
#[cfg(any(test, feature = "dev"))]
pub(crate) fn set_clipboard(text: &str) {
    CLIPBOARD.with_borrow_mut(|board| board.get_or_insert_with(SystemClipboard::new).set(text));
}

/// What the tests find on the clipboard.
#[cfg(test)]
pub(crate) fn clipboard() -> String {
    CLIPBOARD.with_borrow_mut(|board| board.get_or_insert_with(Board::new).0.clone())
}

thread_local! {
    /// Opened at the first cut, copy or paste and kept, so what was copied stays.
    static CLIPBOARD: RefCell<Option<SystemClipboard>> = const { RefCell::new(None) };
}

#[derive(Debug, Clone)]
pub struct Field {
    edit: TextEdit,
    text: String,
    max: usize,
    /// The first character shown, moved only when the followed end leaves the box.
    scroll: Cell<usize>,
    opened: Instant,
    /// How far behind the last letter the cursor stands.
    gap: f32,
    inverts: bool,
    /// Where the text began in the last frame, and where each shown letter ended.
    left: Cell<f32>,
    ends: RefCell<Vec<f32>>,
}

/// The same text with the same cursor and selection.
impl PartialEq for Field {
    fn eq(&self, other: &Self) -> bool {
        self.edit == other.edit
    }
}

impl Field {
    pub fn new(max: usize) -> Self {
        Self {
            edit: TextEdit::new(max),
            text: String::new(),
            max,
            scroll: Cell::new(0),
            opened: Instant::now(),
            gap: 0.0,
            inverts: false,
            left: Cell::new(0.0),
            ends: RefCell::default(),
        }
    }

    pub fn with_gap(self, gap: f32) -> Self {
        Self { gap, ..self }
    }

    /// A selection shows the box and the text inverted, with all of the blue: (34, 34, 255) on white
    /// for the letters that are (221, 221, 221) on black (`1.21.11-worlds-keys`, `a1_name-02`).
    pub fn with_inverted_selection(self) -> Self {
        Self {
            inverts: true,
            ..self
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn set(&mut self, text: &str) {
        self.edit.set(text);
        self.text = self.edit.text();
        self.scroll.set(0);
    }

    pub fn clear(&mut self) {
        self.set("");
    }

    pub fn select_all(&mut self) {
        self.edit.select_all();
    }

    #[cfg(test)]
    pub fn cursor(&self) -> usize {
        self.edit.cursor()
    }

    /// Puts the cursor before the letter at `x`, where the last frame drew it; `select` keeps the
    /// other end of the selection.
    pub fn point_at(&mut self, x: f32, select: bool) {
        let ends = self.ends.get_mut();
        let passed = ends.partition_point(|end| self.left.get() + end <= x);
        self.edit.place_cursor(self.scroll.get() + passed, select);
    }

    /// One key press with the box focused. True when the text changed.
    pub fn key(&mut self, code: KeyCode, typed: Option<&str>, mods: Mods) -> bool {
        if matches!(
            edit_key(code, mods.ctrl),
            Some(EditKey::Copy | EditKey::Cut | EditKey::Paste)
        ) {
            CLIPBOARD.with_borrow_mut(|clipboard| {
                let clipboard = clipboard.get_or_insert_with(SystemClipboard::new);
                self.key_with(code, typed, mods, clipboard)
            })
        } else {
            self.key_with(code, typed, mods, &mut Board::default())
        }
    }

    fn key_with(
        &mut self,
        code: KeyCode,
        typed: Option<&str>,
        Mods { ctrl, shift }: Mods,
        clipboard: &mut dyn Clipboard,
    ) -> bool {
        let command = match code {
            KeyCode::Backspace => Some(EditKey::Backspace),
            _ => edit_key(code, ctrl),
        };
        match command {
            Some(command) => {
                // Left and Right go on from the cursor, not from an end of the selection
                // (`1.21.11-worlds-keys`, `a1_name-19` and `-35`).
                if !shift && matches!(command, EditKey::Left | EditKey::Right) {
                    self.edit.place_cursor(self.edit.cursor(), false);
                }
                self.edit.apply(command, ctrl, shift, clipboard);
            }
            // A key that types nothing, such as Ctrl, leaves the selection alone.
            None => {
                if let Some(typed) = typed.filter(|typed| typed.chars().any(allowed_char)) {
                    self.edit.insert(typed);
                }
            }
        }
        let text = self.edit.text();
        let changed = text != self.text;
        self.text = text;
        changed
    }

    fn part(&self, from: usize, to: usize) -> &str {
        let byte = |at| {
            self.text
                .char_indices()
                .nth(at)
                .map_or(self.text.len(), |(byte, _)| byte)
        };
        &self.text[byte(from)..byte(to.max(from))]
    }

    /// Draws the text with its glyph tops at `y`; `ground` is the colour of
    /// the box behind it, which the selection turns blue. `rows` is how far the
    /// cursor and selection reach, from the row above the glyphs.
    pub fn draw(
        &self,
        ui: &mut Ui,
        (x, y, width, rows): (f32, f32, f32, f32),
        color: u32,
        ground: u32,
        focused: bool,
    ) {
        if focused {
            ui.typing_at(x, y, width, rows);
        }
        let count = self.edit.len();
        let cursor = self.edit.cursor().min(count);
        let anchor = self.edit.selection().map_or(
            cursor,
            |(from, to)| {
                if from == cursor { to } else { from }
            },
        );
        let measure = |ui: &mut Ui, from, to| {
            ui.text_width(self.part(from, to), TEXT_SIZE, mako_render::Weight::Regular)
        };
        // Like the real box, the view follows the fixed end of a selection.
        let mut start = self.scroll.get().min(anchor);
        while start < anchor && measure(ui, start, anchor) > width {
            start += 1;
        }
        self.scroll.set(start);
        let mut end = start;
        while end < count && measure(ui, start, end + 1) <= width {
            end += 1;
        }
        self.left.set(x);
        let mut ends = self.ends.borrow_mut();
        ends.clear();
        let mut reached = 0.0;
        for letter in self.part(start, end).chars() {
            let mut bytes = [0; 4];
            let letter = letter.encode_utf8(&mut bytes);
            reached += ui.text_width(letter, TEXT_SIZE, mako_render::Weight::Regular);
            ends.push(reached);
        }
        label(ui, x, y, self.part(start, end), color, true);
        let place = |ui: &mut Ui, at: usize| {
            if at < start {
                x
            } else if at > end {
                x + width
            } else {
                x + measure(ui, start, at)
            }
        };
        let open_end = cursor >= count && count < self.max;
        let gap = if open_end && count > 0 { self.gap } else { 0.0 };
        if anchor != cursor {
            let (a, b) = (place(ui, cursor) + gap, place(ui, anchor) - 1.0);
            let (left, right) = (a.min(b), a.max(b));
            let shadow = (color & 0xfcfcfc) >> 2;
            if self.inverts {
                let inverse = |color: u32| (color ^ 0xffffff) | 0xff;
                let area = (left, y - 1.0, right - left, rows);
                ui.rect(area.0, area.1, area.2, area.3, rgb(inverse(ground)), 0.0);
                let clip = ui.narrow_clip(area);
                let text = self.part(start, end);
                crate::v774_containers::shadowed(ui, x, y, text, inverse(color), inverse(shadow));
                ui.restore_clip(clip);
            } else {
                ui.rect(left, y - 1.0, right - left, rows, rgb(ground | 0xff), 0.0);
                let (from, to) = (
                    cursor.min(anchor).clamp(start, end),
                    cursor.max(anchor).clamp(start, end),
                );
                let at = place(ui, from);
                let text = self.part(from, to);
                crate::v774_containers::shadowed(ui, at, y, text, color, shadow | 0xff);
            }
        }
        if !focused || !blink(self.opened.elapsed().as_millis()) || !(start..=end).contains(&cursor)
        {
            return;
        }
        let at = place(ui, cursor);
        if open_end {
            label(ui, at + gap, y, "_", color, true);
        } else {
            ui.rect(at, y - 1.0, 1.0, rows, rgb(color), 0.0);
        }
    }
}

/// A clipboard for the keys that never reach the system's.
#[derive(Default)]
struct Board(String);

#[cfg(test)]
impl Board {
    fn new() -> Self {
        Self::default()
    }
}

impl Clipboard for Board {
    fn get(&mut self) -> Option<String> {
        Some(self.0.clone())
    }

    fn set(&mut self, text: &str) {
        self.0 = text.to_owned();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editing_keys_work_in_the_middle_of_the_text() {
        let mut field = Field::new(10);
        let press = |field: &mut Field, code, typed, ctrl, shift| {
            field.key(code, typed, Mods { ctrl, shift })
        };
        assert!(press(
            &mut field,
            KeyCode::KeyA,
            Some("stairs"),
            false,
            false
        ));
        assert!(!press(&mut field, KeyCode::ArrowLeft, None, false, false));
        assert!(press(&mut field, KeyCode::Backspace, None, false, false));
        assert_eq!(field.text(), "stais");
        assert!(!press(&mut field, KeyCode::KeyA, None, true, false));
        assert!(press(&mut field, KeyCode::KeyX, Some("x"), false, false));
        assert_eq!(field.text(), "x");
        assert!(press(
            &mut field,
            KeyCode::KeyA,
            Some("abcdefghijkl"),
            false,
            false
        ));
        assert_eq!(field.text(), "xabcdefghi");
    }

    /// All four boxes of `1.21.11-worlds-keys` (run 53165702962).
    #[test]
    fn left_and_right_go_on_from_the_cursor_of_a_selection() {
        let plain = Mods::default();
        let shift = Mods {
            shift: true,
            ..plain
        };
        let mut field = Field::new(32);
        field.set("Yone two thre");
        field.edit.place_cursor(9, false);
        for _ in 0..2 {
            field.key(KeyCode::ArrowLeft, None, shift);
        }
        field.key(KeyCode::ArrowRight, None, plain);
        assert_eq!((field.cursor(), field.edit.selection()), (8, None));
        field.edit.place_cursor(1, false);
        field.key(KeyCode::End, None, shift);
        field.key(KeyCode::ArrowLeft, None, plain);
        assert_eq!((field.cursor(), field.edit.selection()), (12, None));
    }

    #[test]
    fn a_key_that_types_nothing_leaves_the_selection() {
        let mut field = Field::new(10);
        field.set("stairs");
        field.select_all();
        for (code, typed) in [
            (KeyCode::ControlLeft, None),
            (KeyCode::ShiftLeft, None),
            (KeyCode::KeyB, Some("\u{2}")),
        ] {
            assert!(!field.key(code, typed, Mods::default()), "{code:?}");
        }
        assert_eq!(field.edit.selection(), Some((0, 6)));
    }
}
