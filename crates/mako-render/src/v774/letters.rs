//! Letters in the world that the 128 x 128 sheet of the name tags does not have: umlauts, Cyrillic,
//! Japanese, symbols. The 1.21.11 client writes the ones it needs into a free part of the entity
//! sheet, one cell each.

use glam::{Mat4, Vec3};
use mako_assets::Image;

use crate::entities::{
    EntityMesh, EntityRenderer, LETTERS_ORIGIN, Layer, Region, SHEET_WIDTH, sheet_uv,
};
use crate::queue_gate::GatedQueue;
use crate::ui::Color;

/// The side of a cell in texels: a letter of the game's largest font fits in.
pub const LETTER_CELL: u32 = 16;
const COLUMNS: u32 = (SHEET_WIDTH - LETTERS_ORIGIN.0) / LETTER_CELL;
pub(crate) const LETTER_ROWS: u32 = 16;
/// How many letters the sheet holds at a time.
pub const LETTERS: u16 = (COLUMNS * LETTER_ROWS) as u16;

fn letter_origin(cell: u16) -> (u32, u32) {
    let cell = u32::from(cell.min(LETTERS - 1));
    (
        LETTERS_ORIGIN.0 + cell % COLUMNS * LETTER_CELL,
        LETTERS_ORIGIN.1 + cell / COLUMNS * LETTER_CELL,
    )
}

/// A letter's ink on its line: the corner and size in text units, and its size in texels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WorldLetter {
    pub cell: u16,
    pub at: [f32; 2],
    pub size: [f32; 2],
    pub texels: [f32; 2],
    pub italic: bool,
}

impl EntityMesh {
    /// A letter of a display entity's text: `m` maps text units (x right, y down) to the render
    /// origin's space, and `y` is the top of its line.
    pub fn display_letter(
        &mut self,
        m: &Mat4,
        see_through: bool,
        (left, y): (f32, f32),
        letter: &WorldLetter,
        color: Color,
    ) {
        let layer = if see_through {
            Layer::SeeThrough
        } else {
            Layer::Label
        };
        let at = |x: f32, y: f32| m.transform_point3(Vec3::new(x, -y, 0.0));
        let (x0, y0) = (left + letter.at[0], y + letter.at[1]);
        let (x1, y1) = (x0 + letter.size[0], y0 + letter.size[1]);
        // The same slant as the letters of the sheet: one unit to the right at the top of a line and
        // one to the left eight units below; an umlaut's dots reach higher than that.
        let lean = |y: f32| {
            if letter.italic { 1.0 - y / 4.0 } else { 0.0 }
        };
        let (top, bottom) = (lean(letter.at[1]), lean(letter.at[1] + letter.size[1]));
        let origin = letter_origin(letter.cell);
        let [w, h] = letter.texels;
        self.quad(
            layer,
            [
                at(x0 + top, y0),
                at(x1 + top, y0),
                at(x1 + bottom, y1),
                at(x0 + bottom, y1),
            ],
            [
                sheet_uv(origin, 0.0, 0.0),
                sheet_uv(origin, w, 0.0),
                sheet_uv(origin, w, h),
                sheet_uv(origin, 0.0, h),
            ],
            color,
            [1.0, 0.0],
        );
    }
}

impl EntityRenderer {
    /// Writes a letter into its cell. `false` when the picture is no cell.
    pub fn set_letter(&self, queue: &GatedQueue, cell: u16, image: &Image) -> bool {
        let side = LETTER_CELL;
        let fits = cell < LETTERS
            && (image.width, image.height) == (side, side)
            && image.rgba.len() == (side * side * 4) as usize;
        if fits {
            let layout = Region::image(side, side);
            self.write_region(queue, &image.rgba, letter_origin(cell), layout);
        }
        fits
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::{BORDER_TEXTURE_SIZE, SHEET_HEIGHT};

    #[test]
    fn the_cells_lie_beside_the_art_of_the_maps() {
        assert_eq!(LETTER_ROWS * LETTER_CELL, BORDER_TEXTURE_SIZE);
        for cell in [0, 1, LETTERS / 2, LETTERS - 1] {
            let (x, y) = letter_origin(cell);
            assert!(x >= LETTERS_ORIGIN.0 && x + LETTER_CELL <= SHEET_WIDTH);
            assert!(y >= LETTERS_ORIGIN.1);
            assert!(y + LETTER_CELL <= LETTERS_ORIGIN.1 + BORDER_TEXTURE_SIZE);
            assert!(y + LETTER_CELL <= SHEET_HEIGHT);
        }
    }
}
