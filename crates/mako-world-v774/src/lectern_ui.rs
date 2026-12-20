//! The lectern screen's buttons: turn a page back or forward, take the book.
//! Positions are relative to the middle of the window (x) and its top (y),
//! as in the book screens. Checked against the real client's packets by the
//! `1.21.11-lectern` traces in `mako-difftest`.

use mako_protocol::v774::slot::{DataComponent, Slot};

/// Container button ids the lectern menu understands.
pub const PAGE_BACK: i32 = 1;
pub const PAGE_FORWARD: i32 = 2;
pub const TAKE_BOOK: i32 = 3;

const PAGE_BUTTON_WIDTH: f32 = 23.0;
const PAGE_BUTTON_HEIGHT: f32 = 13.0;
const PAGE_BUTTON_Y: f32 = 159.0;
const FORWARD_X: f32 = 20.0;
const BACK_X: f32 = -53.0;
const TAKE_X: f32 = 2.0;
const TAKE_Y: f32 = 196.0;
const TAKE_WIDTH: f32 = 98.0;
const TAKE_HEIGHT: f32 = 20.0;

/// How many pages the book on the lectern has.
pub fn page_count(book: &Slot) -> usize {
    book.added
        .iter()
        .find_map(|component| match component {
            DataComponent::WrittenBookContent(content) => Some(content.pages.len()),
            _ => None,
        })
        .unwrap_or(0)
}

fn inside(point: (f32, f32), x: f32, y: f32, w: f32, h: f32) -> bool {
    point.0 >= x && point.0 < x + w && point.1 >= y && point.1 < y + h
}

/// The container button a press at `point` (x from the window's middle, y from
/// its top) clicks, with the book on `page` of `pages`.
pub fn press(point: (f32, f32), page: usize, pages: usize, may_build: bool) -> Option<i32> {
    let page_button = |x: f32| {
        inside(
            point,
            x,
            PAGE_BUTTON_Y,
            PAGE_BUTTON_WIDTH,
            PAGE_BUTTON_HEIGHT,
        )
    };
    if page_button(FORWARD_X) && page + 1 < pages {
        Some(PAGE_FORWARD)
    } else if page_button(BACK_X) && page > 0 {
        Some(PAGE_BACK)
    } else if may_build && inside(point, TAKE_X, TAKE_Y, TAKE_WIDTH, TAKE_HEIGHT) {
        Some(TAKE_BOOK)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_buttons_hide_at_the_ends() {
        assert_eq!(press((30.0, 165.0), 0, 3, true), Some(PAGE_FORWARD));
        assert_eq!(press((30.0, 165.0), 2, 3, true), None);
        assert_eq!(press((-40.0, 165.0), 0, 3, true), None);
        assert_eq!(press((-40.0, 165.0), 2, 3, true), Some(PAGE_BACK));
    }

    #[test]
    fn taking_the_book_needs_permission_to_build() {
        assert_eq!(press((50.0, 206.0), 0, 1, true), Some(TAKE_BOOK));
        assert_eq!(press((50.0, 206.0), 0, 1, false), None);
    }
}
