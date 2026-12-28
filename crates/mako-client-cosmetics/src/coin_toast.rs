use mako_render::{Ui, rgb, rgba};

use crate::font::BitmapFont;
use crate::widgets::Rect;

pub const MARGIN: f32 = 6.0;
const GOLD: u32 = 0xf5c542;
const TEXT: u32 = 0xffe9a8;
const PAD: f32 = 8.0;

pub fn rect(right: f32, y: f32, text_w: f32) -> Rect {
    let w = text_w + PAD * 2.0;
    Rect::new((right - w).max(0.0), y, w, 20.0)
}

pub fn draw(ui: &mut Ui, font: &BitmapFont, rect: Rect, text: &str) {
    ui.rect(rect.x, rect.y, rect.w, rect.h, rgba(0x111317, 0.85), 4.0);
    ui.stroke(rect.x, rect.y, rect.w, rect.h, rgba(GOLD, 0.8), 4.0, 1.0);
    font.draw(
        ui,
        rect.x + PAD,
        rect.y + (rect.h - 8.0) / 2.0,
        text,
        rgb(TEXT),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_narrow_screen_keeps_the_toast_on_screen() {
        assert_eq!(rect(10.0, 4.0, 200.0).x, 0.0);
    }

    #[test]
    fn the_toast_is_wider_than_its_text_and_ends_at_the_right_edge() {
        let toast = rect(400.0, 40.0, 120.0);
        assert_eq!(toast.x + toast.w, 400.0);
        assert!(toast.w > 120.0);
    }
}
