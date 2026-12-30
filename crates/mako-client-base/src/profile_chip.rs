//! The small glass chips in the top right corner of the title screen and the pause menu: the account and, in Dev
//! builds, the game version. They are Mako's own, so they use Mako's font next to any style of buttons.

use mako_render::{Color, Ui, Weight, rgba};
use mako_world::SkinModel;

use crate::heads;
use crate::widgets::Rect;

pub const HEIGHT: f32 = 18.0;
pub const RADIUS: f32 = 5.0;
/// Between the chips, and between them and the edge of the screen.
pub const MARGIN: f32 = 6.0;
pub const GAP: f32 = 4.5;
pub const PAD: f32 = 6.0;
pub const TEXT_SIZE: f32 = 6.0;
pub const CHEVRON_W: f32 = 4.0;
const CHEVRON_H: f32 = 2.0;
const HEAD: f32 = 10.0;
const FACE_PIXELS: f32 = 8.0;
const WHITE: u32 = 0xffffff;
/// The width of a letter until the name was drawn once.
const GLYPH_GUESS: f32 = 3.6;

#[derive(Debug, Clone, PartialEq)]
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

pub fn text_width(ui: &mut Ui, text: &str) -> f32 {
    ui.text_width(text, TEXT_SIZE, Weight::SemiBold)
}

pub fn guess(name: &str) -> f32 {
    name.chars().count() as f32 * GLYPH_GUESS
}

/// A box that ends at `right`. Its width is whole, so that boxes below each other end on the same pixel.
pub fn ending_at(right: f32, y: f32, w: f32, h: f32) -> Rect {
    let w = w.ceil();
    Rect::new((right - w).max(0.0), y, w, h)
}

/// The account chip for a name that is `text_w` wide.
pub fn rect(width: f32, y: f32, text_w: f32) -> Rect {
    let w = (HEIGHT - HEAD) / 2.0 + HEAD + GAP + text_w + GAP + CHEVRON_W + PAD;
    ending_at(width - MARGIN, y, w, HEIGHT)
}

/// The dark glass of the chips and what opens below them.
pub fn panel(ui: &mut Ui, rect: Rect, hover: bool) {
    let (fill, edge) = if hover {
        (rgba(0x1b1f27, 0.8), rgba(WHITE, 0.26))
    } else {
        (rgba(0x0b0d11, 0.58), rgba(WHITE, 0.12))
    };
    ui.rect(rect.x, rect.y, rect.w, rect.h, fill, RADIUS);
    ui.stroke(rect.x, rect.y, rect.w, rect.h, edge, RADIUS, 0.7);
}

pub fn ink(hover: bool) -> Color {
    rgba(WHITE, if hover { 1.0 } else { 0.82 })
}

/// The arrow at the right end of a chip.
pub fn chevron(ui: &mut Ui, chip: Rect, hover: bool) {
    let color = rgba(WHITE, if hover { 0.8 } else { 0.42 });
    let x = chip.x + chip.w - PAD - CHEVRON_W;
    let y = chip.y + (HEIGHT - CHEVRON_H) / 2.0;
    let tip = (x + CHEVRON_W / 2.0, y + CHEVRON_H);
    ui.line((x, y), tip, 0.8, color);
    ui.line(tip, (x + CHEVRON_W, y), 0.8, color);
}

/// The text of a chip, with its capital letters in the middle of the height.
pub fn label(ui: &mut Ui, x: f32, chip: Rect, text: &str, color: Color) {
    let y = chip.y + (chip.h - ui.line_height(TEXT_SIZE)) / 2.0;
    ui.text(x, y, text, TEXT_SIZE, Weight::SemiBold, color);
}

/// The size of the head for which every pixel of the face is equally large on the screen.
fn head_size(scale: f32) -> f32 {
    let pixel = (HEAD * scale / FACE_PIXELS).round().max(1.0);
    pixel * FACE_PIXELS / scale.max(0.01)
}

pub fn draw(ui: &mut Ui, rect: Rect, profile: &Profile, cursor: (f32, f32)) {
    let hover = rect.contains(cursor);
    panel(ui, rect, hover);
    let size = head_size(ui.scale());
    let inset = (HEIGHT - size) / 2.0;
    heads::draw_sized_rounded(
        ui,
        rect.x + inset,
        rect.y + inset,
        size,
        profile.model,
        profile.face,
        2.0,
    );
    let text_x = rect.x + inset + size + GAP;
    label(ui, text_x, rect, &profile.name, ink(hover));
    chevron(ui, rect, hover);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_chip_sits_in_the_top_right_corner() {
        let chip = rect(427.0, 4.0, 20.3);
        assert_eq!(chip.y, 4.0);
        assert_eq!(chip.w.fract(), 0.0);
        assert_eq!(chip.x + chip.w, 421.0);
        assert!(chip.contains((chip.x + 1.0, 7.0)));
        assert!(!chip.contains((chip.x - 1.0, 7.0)));
    }

    #[test]
    fn a_narrow_screen_keeps_the_chip_on_screen() {
        assert_eq!(rect(20.0, 4.0, 90.0).x, 0.0);
    }

    #[test]
    fn the_pixels_of_the_head_are_whole_and_it_fits_the_chip() {
        for scale in [1.0, 2.0, 3.0, 4.0, 5.0, 6.0] {
            let size = head_size(scale);
            let pixel = size * scale / FACE_PIXELS;
            assert!((pixel - pixel.round()).abs() < 1e-4, "{scale}: {pixel}");
            assert!((8.0..=14.0).contains(&size), "{scale}: {size}");
        }
    }

    #[test]
    fn the_name_ends_before_the_arrow() {
        let mut ui = Ui::new();
        ui.begin(1280, 720, 3.0);
        let text_w = text_width(&mut ui, "Sixteen_Letters_");
        let chip = rect(427.0, 6.0, text_w);
        let size = head_size(ui.scale());
        let text_end = chip.x + (HEIGHT - size) / 2.0 + size + GAP + text_w;
        assert!(text_end + 2.0 <= chip.x + chip.w - PAD - CHEVRON_W);
    }
}
