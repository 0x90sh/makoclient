use mako_render::{Ui, rgb, rgba};
use mako_world::SkinModel;

use crate::font::BitmapFont;
use crate::heads;
use crate::widgets::Rect;

pub const HEIGHT: f32 = 28.0;
const HEAD: f32 = 16.0;
const MARGIN: f32 = 6.0;
pub const GAP: f32 = 6.0;
const PAD_LEFT: f32 = 6.0;
pub const CHEVRON_W: f32 = 7.0;
const CHEVRON_H: f32 = 3.0;
pub const PAD_RIGHT: f32 = 10.0;
const GLYPH_GUESS: f32 = 6.0;
pub const NAME: u32 = 0xffffff;
pub const NAME_HOVER: u32 = 0xffffa0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    pub name: String,
    pub face: Option<u16>,
    pub model: SkinModel,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            name: String::new(),
            face: None,
            model: SkinModel::Classic,
        }
    }
}

impl Profile {
    pub fn set(&mut self, name: &str, face: Option<u16>, model: SkinModel) {
        if self.name != name {
            self.name = name.to_string();
        }
        self.face = face;
        self.model = model;
    }
}

pub fn rect(width: f32, y: f32, name: &str) -> Rect {
    let w = PAD_LEFT
        + HEAD
        + GAP
        + name.chars().count() as f32 * GLYPH_GUESS
        + GAP
        + CHEVRON_W
        + PAD_RIGHT;
    Rect::new((width - MARGIN - w).max(0.0), y, w, HEIGHT)
}

/// The dark glass of the chips in the top right corner.
pub fn panel(ui: &mut Ui, rect: Rect, radius: f32, hover: bool) {
    let (fill, edge) = if hover {
        (rgba(0x1c1f26, 0.88), rgba(0xffffff, 0.45))
    } else {
        (rgba(0x111317, 0.72), rgba(0xffffff, 0.24))
    };
    ui.rect(rect.x, rect.y, rect.w, rect.h, fill, radius);
    ui.stroke(rect.x, rect.y, rect.w, rect.h, edge, radius, 1.0);
}

/// The arrow at the right end of a chip.
pub fn chevron(ui: &mut Ui, chip: Rect, hover: bool) {
    let dim = rgba(0xffffff, if hover { 0.9 } else { 0.55 });
    let x = chip.x + chip.w - PAD_RIGHT - CHEVRON_W;
    let y = chip.y + ((HEIGHT - CHEVRON_H) / 2.0).floor() + 1.0;
    for (dx, dy, w) in [
        (0.0, 0.0, 2.0),
        (5.0, 0.0, 2.0),
        (1.0, 1.0, 2.0),
        (4.0, 1.0, 2.0),
        (2.0, 2.0, 3.0),
    ] {
        ui.rect(x + dx, y + dy, w, 1.0, dim, 0.0);
    }
}

pub fn draw(ui: &mut Ui, font: &BitmapFont, rect: Rect, profile: &Profile, cursor: (f32, f32)) {
    let text_w = font.width(&profile.name);
    let right = rect.x + rect.w;
    let pill_w = PAD_LEFT + HEAD + GAP + text_w + GAP + CHEVRON_W + PAD_RIGHT;
    let pill_x = right - pill_w;
    let hover = rect.contains(cursor);
    let pill = Rect::new(pill_x, rect.y, pill_w, HEIGHT);
    panel(ui, pill, HEIGHT / 2.0, hover);
    let head_y = rect.y + (HEIGHT - HEAD) / 2.0;
    heads::draw_sized_rounded(
        ui,
        pill_x + PAD_LEFT,
        head_y,
        HEAD,
        profile.model,
        profile.face,
        3.0,
    );
    let chevron_x = right - PAD_RIGHT - CHEVRON_W;
    let text_x = (chevron_x - GAP - text_w).floor();
    let text_y = rect.y + (HEIGHT - 8.0) / 2.0;
    let color = if hover { NAME_HOVER } else { NAME };
    font.draw(ui, text_x, text_y, &profile.name, rgb(color));
    chevron(ui, pill, hover);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_chip_sits_in_the_top_right_corner() {
        let chip = rect(427.0, 4.0, "Mako");
        assert_eq!(chip.y, 4.0);
        assert_eq!(chip.x + chip.w, 421.0);
        assert!(chip.contains((chip.x + 1.0, 7.0)));
        assert!(!chip.contains((chip.x - 1.0, 7.0)));
    }

    #[test]
    fn a_narrow_screen_keeps_the_chip_on_screen() {
        assert_eq!(rect(20.0, 4.0, "Mako_Dev_Long_Name").x, 0.0);
    }
}
