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
    let count = edit.len();
    let cursor = edit.cursor().min(count);
    let mut scroll = view.scroll.min(count).min(cursor);
    while scroll < cursor && font.width(&edit.slice(scroll, cursor)) > width {
        scroll += 1;
    }
    let mut end = scroll;
    while end < count && font.width(&edit.slice(scroll, end + 1)) <= width {
        end += 1;
    }
    view.scroll = scroll;
    view.edges.clear();
    view.edges
        .extend((scroll..=end).map(|at| font.width(&edit.slice(scroll, at))));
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
