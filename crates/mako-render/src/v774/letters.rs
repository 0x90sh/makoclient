//! Letters in the world that the 128 x 128 sheet of the name tags does not have: umlauts, Cyrillic,
//! Japanese, symbols. The 1.21.11 client writes the ones it needs into a free part of the entity
//! sheet, one cell each.

use mako_assets::Image;

use crate::entities::{
    EntityRenderer, LETTERS_ORIGIN, LabelInk, LabelPiece, Region, SHEET_WIDTH, sheet_uv,
};
use crate::queue_gate::GatedQueue;
use crate::ui::Color;

/// The side of a cell in texels: a letter of the game's largest font fits in. A pack's larger picture
/// takes a block of cells.
pub const LETTER_CELL: u32 = 16;
pub const LETTER_COLUMNS: u32 = (SHEET_WIDTH - LETTERS_ORIGIN.0) / LETTER_CELL;
/// The largest picture of a font, 256 texels high, just fits.
pub const LETTER_ROWS: u32 = 16;
/// How many letters of one cell the sheet holds at a time.
pub const LETTERS: u16 = (LETTER_COLUMNS * LETTER_ROWS) as u16;

fn letter_origin(cell: u16) -> (u32, u32) {
    let cell = u32::from(cell.min(LETTERS - 1));
    (
        LETTERS_ORIGIN.0 + cell % LETTER_COLUMNS * LETTER_CELL,
        LETTERS_ORIGIN.1 + cell / LETTER_COLUMNS * LETTER_CELL,
    )
}

/// The picture of a letter from its first cell on: the top in text units from the top of its line, the size in
/// text units and in texels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LetterInk {
    pub cell: u16,
    pub top: f32,
    pub size: [f32; 2],
    pub texels: [f32; 2],
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LetterPicture {
    /// A character code of the 128 x 128 sheet.
    Sheet(u8),
    Cell(LetterInk),
}

/// A letter of a text in the world, `x` text units from the left of its line and `y` below its place in
/// it: 1 for a shadow.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WorldLetter {
    pub x: f32,
    pub y: f32,
    pub picture: LetterPicture,
    pub color: Color,
    pub italic: bool,
}

impl LabelInk for WorldLetter {
    fn color(&self) -> Color {
        self.color
    }

    fn with_color(self, color: Color) -> Self {
        Self { color, ..self }
    }

    fn piece(&self) -> Option<LabelPiece> {
        let ink = match self.picture {
            LetterPicture::Sheet(code) => {
                let mut piece = (code, self.x, self.color, self.italic).piece()?;
                piece.at[1] += self.y;
                return Some(piece);
            }
            LetterPicture::Cell(ink) => ink,
        };
        // The same slant as the letters of the sheet: one unit to the right at the top of a line and
        // one to the left eight units below; an umlaut's dots reach higher than that.
        let lean = |y: f32| if self.italic { 1.0 - y / 4.0 } else { 0.0 };
        let origin = letter_origin(ink.cell);
        let [w, h] = ink.texels;
        Some(LabelPiece {
            at: [self.x, ink.top + self.y],
            size: ink.size,
            lean: [lean(ink.top), lean(ink.top + ink.size[1])],
            uv: [
                sheet_uv(origin, 0.0, 0.0),
                sheet_uv(origin, w, 0.0),
                sheet_uv(origin, w, h),
                sheet_uv(origin, 0.0, h),
            ],
        })
    }
}

impl EntityRenderer {
    /// Writes a letter into the block of cells that starts at `cell`. `false` when it does not fit.
    pub fn set_letter(&self, queue: &GatedQueue, cell: u16, image: &Image) -> bool {
        let (w, h) = (image.width, image.height);
        let fits = letter_fits(cell, w, h) && image.rgba.len() == (w * h * 4) as usize;
        if fits {
            let layout = Region::image(w, h);
            self.write_region(queue, &image.rgba, letter_origin(cell), layout);
        }
        fits
    }
}

fn letter_fits(cell: u16, w: u32, h: u32) -> bool {
    let cell = u32::from(cell);
    let room = |cells: u32, at: u32| cells.saturating_sub(at) * LETTER_CELL;
    w > 0
        && h > 0
        && w <= room(LETTER_COLUMNS, cell % LETTER_COLUMNS)
        && h <= room(LETTER_ROWS, cell / LETTER_COLUMNS)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::{BORDER_TEXTURE_SIZE, EntityMesh, LabelStyle, SHEET_HEIGHT};
    use crate::{WorldTextPlane, entities::Layer};
    use glam::Vec3;

    fn letters() -> [WorldLetter; 2] {
        let ink = LetterInk {
            cell: 3,
            top: -1.0,
            size: [5.0, 9.0],
            texels: [10.0, 16.0],
        };
        [LetterPicture::Sheet(b'a'), LetterPicture::Cell(ink)].map(|picture| WorldLetter {
            x: 2.0,
            y: 0.0,
            picture,
            color: [1.0; 4],
            italic: false,
        })
    }

    /// How many quads of a layer show the picture of the cell.
    fn cells(mesh: &EntityMesh, layer: Layer) -> usize {
        let (x, y) = letter_origin(3);
        let corner = sheet_uv((x, y), 0.0, 0.0);
        let quads = mesh.batches[layer as usize].vertices.chunks(4);
        quads.filter(|quad| quad[0].uv == corner).count()
    }

    #[test]
    fn a_name_draws_the_letters_of_cells_like_those_of_the_sheet() {
        let mut mesh = EntityMesh::default();
        let style = LabelStyle {
            shadow: true,
            ..LabelStyle::default()
        };
        mesh.label_styled(
            Vec3::ZERO,
            (Vec3::X, Vec3::Y),
            12.0,
            (letters().into_iter(), std::iter::empty()),
            (false, false),
            style,
        );
        // Behind walls and in view, each with its shadow.
        assert_eq!(cells(&mesh, Layer::SeeThrough), 2);
        assert_eq!(cells(&mesh, Layer::DepthOnly), 1);
        assert_eq!(cells(&mesh, Layer::Label), 1);
        assert_eq!(mesh.batches[Layer::Label as usize].vertices.len(), 2 * 4);
        let bright = &mesh.batches[Layer::Label as usize].vertices[4..8];
        let size = bright[2].pos[0] - bright[0].pos[0];
        assert!((size - 5.0 * crate::entities::NAME_TAG_SCALE).abs() < 1e-6);
    }

    #[test]
    fn a_glowing_sign_puts_its_outline_around_letters_of_cells() {
        let mut mesh = EntityMesh::default();
        let plane = WorldTextPlane {
            anchor: Vec3::ZERO,
            right: Vec3::X,
            up: Vec3::Y,
            px: 0.01,
            lift: Vec3::Z,
        };
        let dark = Some([0.0, 0.0, 0.0, 1.0]);
        mesh.world_text(plane, letters().into_iter(), std::iter::empty(), dark);
        assert_eq!(cells(&mesh, Layer::Label), 9);
    }

    #[test]
    fn a_block_of_cells_stays_inside_the_letters() {
        let last_row = LETTERS - LETTER_COLUMNS as u16;
        assert!(letter_fits(0, 256, 256));
        assert!(!letter_fits(LETTER_COLUMNS as u16, 256, 256));
        assert!(letter_fits(LETTERS - 1, 16, 16));
        assert!(!letter_fits(LETTERS - 1, 17, 16));
        assert!(letter_fits(last_row, 16 * LETTER_COLUMNS, 16));
        assert!(!letter_fits(last_row, 16, 17));
        assert!(!letter_fits(LETTERS, 16, 16));
        assert!(!letter_fits(0, 0, 16));
    }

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
