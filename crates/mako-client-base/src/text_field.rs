use mako_inventory::text_edit::{EditKey, TextEdit};
use mako_render::{Ui, rgb, rgba};

use winit::keyboard::KeyCode;

use crate::font::BitmapFont;

const CURSOR_COLOR: u32 = 0xd0d0d0;
const SELECTION_COLOR: u32 = 0x0000ff;
const LINE_HEIGHT: f32 = 9.0;
const BLINK_MS: u128 = 300;

#[derive(Debug, Clone, Default)]
pub struct FieldView {
    scroll: usize,
    edges: Vec<f32>,
}

impl FieldView {
    pub fn at(scroll: usize) -> Self {
        Self {
            scroll,
            edges: Vec::new(),
        }
    }

    pub fn scroll(&self) -> usize {
        self.scroll
    }

    pub fn cursor_at(&self, relative_x: f32) -> usize {
        let steps = self
            .edges
            .iter()
            .take_while(|edge| **edge <= relative_x)
            .count();
        self.scroll + steps.saturating_sub(1)
    }

    pub fn reset(&mut self) {
        self.scroll = 0;
        self.edges.clear();
    }

    /// Shows the part of the text that has the cursor in it. The view moves only when the cursor
    /// would leave it. Texts can be 32767 letters long, so this looks at each letter only once.
    pub fn follow(&mut self, font: &BitmapFont, edit: &TextEdit, width: f32) {
        let chars = edit.chars();
        let cursor = edit.cursor().min(chars.len());
        let mut first = cursor;
        let mut taken = 0.0;
        while first > self.scroll {
            taken += font.char_advance(chars[first - 1]);
            if taken > width {
                break;
            }
            first -= 1;
        }
        self.scroll = first;
        self.edges.clear();
        self.edges.push(0.0);
        let mut edge = 0.0;
        for &c in &chars[first..] {
            edge += font.char_advance(c);
            if edge > width {
                break;
            }
            self.edges.push(edge);
        }
    }
}

pub fn edit_key(code: KeyCode, ctrl: bool) -> Option<EditKey> {
    match code {
        KeyCode::ArrowLeft => Some(EditKey::Left),
        KeyCode::ArrowRight => Some(EditKey::Right),
        KeyCode::Home => Some(EditKey::Home),
        KeyCode::End => Some(EditKey::End),
        KeyCode::Delete => Some(EditKey::Delete),
        KeyCode::KeyA if ctrl => Some(EditKey::SelectAll),
        KeyCode::KeyC if ctrl => Some(EditKey::Copy),
        KeyCode::KeyX if ctrl => Some(EditKey::Cut),
        KeyCode::KeyV if ctrl => Some(EditKey::Paste),
        _ => None,
    }
}

pub fn blink(elapsed_ms: u128) -> bool {
    (elapsed_ms / BLINK_MS).is_multiple_of(2)
}

#[allow(clippy::too_many_arguments)]
pub fn draw(
    ui: &mut Ui,
    font: &BitmapFont,
    edit: &TextEdit,
    view: &mut FieldView,
    (x, y, width): (f32, f32, f32),
    color: u32,
    show_cursor: bool,
    max_units: usize,
) {
    view.follow(font, edit, width);
    let count = edit.len();
    let cursor = edit.cursor().min(count);
    let scroll = view.scroll;
    let end = scroll + view.edges.len() - 1;
    let shown = edit.slice(scroll, end);
    font.draw(ui, x, y, &shown, rgb(color));
    if let Some((from, to)) = edit.selection() {
        let (from, to) = (from.clamp(scroll, end), to.clamp(scroll, end));
        let (left, right) = (view.edges[from - scroll], view.edges[to - scroll]);
        ui.rect(
            x + left,
            y - 1.0,
            right - left,
            LINE_HEIGHT + 1.0,
            rgba(SELECTION_COLOR, 0.6),
            0.0,
        );
    }
    if show_cursor && (scroll..=end).contains(&cursor) {
        let cursor_x = x + view.edges[cursor - scroll];
        if cursor < count || count >= max_units {
            ui.rect(
                cursor_x,
                y - 1.0,
                1.0,
                LINE_HEIGHT + 1.0,
                rgb(CURSOR_COLOR),
                0.0,
            );
        } else {
            font.draw(ui, cursor_x, y, "_", rgb(color));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edit(text: &str) -> TextEdit {
        let mut edit = TextEdit::new(32767);
        edit.set_as_given(text.chars());
        edit
    }

    /// How far the text reaches from one letter to another.
    fn width(font: &BitmapFont, edit: &TextEdit, from: usize, to: usize) -> f32 {
        font.width(&edit.slice(from, to))
    }

    #[test]
    fn the_view_moves_only_as_far_as_the_cursor_needs() {
        let font = BitmapFont::from_atlas(&[]);
        let mut edit = edit("one two three four five");
        let mut view = FieldView::default();
        for cursor in [0, 9, 23, 20, 15, 3, 23, 0] {
            edit.place_cursor(cursor, false);
            let before = view.scroll();
            view.follow(&font, &edit, 40.0);
            let first = (before.min(cursor)..=cursor)
                .find(|&first| width(&font, &edit, first, cursor) <= 40.0);
            assert_eq!(Some(view.scroll()), first, "cursor {cursor}");
            let end = view.scroll() + view.edges.len() - 1;
            assert!(width(&font, &edit, view.scroll(), end) <= 40.0);
            assert!(end == edit.len() || width(&font, &edit, view.scroll(), end + 1) > 40.0);
        }
    }

    #[test]
    fn a_view_beyond_a_shorter_text_comes_back() {
        let font = BitmapFont::from_atlas(&[]);
        let mut view = FieldView::at(500);
        view.follow(&font, &edit("abc"), 40.0);
        assert_eq!((view.scroll(), view.edges.len()), (3, 1));
        view.follow(&font, &edit(""), 40.0);
        assert_eq!((view.scroll(), view.cursor_at(12.0)), (0, 0));
    }
}
