//! Letters of the game's whole font for texts in the world. The sheet of the name tags has only
//! `font/ascii.png`; every other letter gets a cell of the entity sheet when a text needs it.

use std::sync::Arc;

use mako_assets::Image;
use mako_render::McFont;
use mako_render::mc_font::Ink;
use mako_render::v774::letters::{LETTER_CELL, LETTERS};
use rustc_hash::FxHashMap;

/// How far a letter moves the pen, and where its ink is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Letter {
    pub advance: f32,
    pub ink: Option<LetterInk>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LetterInk {
    pub cell: u16,
    pub top: f32,
    pub size: [f32; 2],
    pub texels: [f32; 2],
}

#[derive(Debug, Default)]
pub struct WorldLetters {
    font: Option<Arc<McFont>>,
    known: FxHashMap<char, Letter>,
    used: u16,
    fresh: Vec<(u16, Image)>,
}

impl WorldLetters {
    pub fn set_font(&mut self, font: Option<Arc<McFont>>) {
        *self = Self {
            font,
            ..Self::default()
        };
    }

    /// The letter `c`, the box of an unknown one, or `None` without the game's font.
    pub fn letter(&mut self, c: char) -> Option<Letter> {
        if let Some(&letter) = self.known.get(&c) {
            return Some(letter);
        }
        let info = {
            let font = self.font.as_ref()?;
            font.glyph(c).unwrap_or_else(McFont::missing)
        };
        let letter = Letter {
            advance: info.advance,
            ink: info.ink.as_ref().and_then(|ink| self.place(ink)),
        };
        self.known.insert(c, letter);
        Some(letter)
    }

    fn place(&mut self, ink: &Ink) -> Option<LetterInk> {
        if self.used >= LETTERS {
            return None;
        }
        let cell = self.used;
        let (image, texels) = cell_picture(ink);
        self.used += 1;
        self.fresh.push((cell, image));
        Some(LetterInk {
            cell,
            top: ink.top,
            size: [ink.width, ink.height],
            texels,
        })
    }

    /// Whether every cell is taken: then the texts have to be laid out anew.
    pub fn is_full(&self) -> bool {
        self.used >= LETTERS
    }

    pub fn start_over(&mut self) {
        self.known.clear();
        self.fresh.clear();
        self.used = 0;
    }

    /// The letters that are not in the sheet yet.
    pub fn take_fresh(&mut self) -> std::vec::Drain<'_, (u16, Image)> {
        self.fresh.drain(..)
    }
}

/// The ink as white texels in a cell, and how many texels it takes there. A pack's letter that is
/// larger than a cell loses rows and columns.
fn cell_picture(ink: &Ink) -> (Image, [f32; 2]) {
    let (w, h) = (ink.bitmap.w.max(1), ink.bitmap.h.max(1));
    let (tw, th) = (w.min(LETTER_CELL), h.min(LETTER_CELL));
    let mut rgba = vec![0u8; (LETTER_CELL * LETTER_CELL * 4) as usize];
    for y in 0..th {
        for x in 0..tw {
            let from = (y * h / th * w + x * w / tw) as usize;
            let to = ((y * LETTER_CELL + x) * 4) as usize;
            let alpha = ink.bitmap.alpha.get(from).copied().unwrap_or(0);
            rgba[to..to + 4].copy_from_slice(&[255, 255, 255, alpha]);
        }
    }
    let image = Image {
        width: LETTER_CELL,
        height: LETTER_CELL,
        rgba,
    };
    (image, [tw as f32, th as f32])
}

#[cfg(test)]
mod tests {
    use super::*;
    use mako_render::mc_font::Bitmap;

    fn ink(w: u32, h: u32) -> Ink {
        Ink {
            width: w as f32 / 2.0,
            height: h as f32 / 2.0,
            top: 0.0,
            bitmap: Bitmap {
                w,
                h,
                alpha: (0..w * h).map(|i| (i % 251) as u8).collect(),
            },
        }
    }

    #[test]
    fn a_letter_keeps_its_texels_and_a_large_one_loses_some() {
        let (image, texels) = cell_picture(&ink(9, 12));
        assert_eq!(texels, [9.0, 12.0]);
        assert_eq!(image.rgba[((2 * 16 + 3) * 4 + 3) as usize], 2 * 9 + 3);
        assert_eq!(image.rgba[(12 * 16 * 4 + 3) as usize], 0);
        let (_, texels) = cell_picture(&ink(32, 64));
        assert_eq!(texels, [16.0, 16.0]);
    }

    #[test]
    fn a_full_sheet_gives_no_more_cells_until_it_starts_over() {
        let mut letters = WorldLetters::default();
        for cell in 0..LETTERS {
            assert_eq!(letters.place(&ink(8, 8)).map(|ink| ink.cell), Some(cell));
        }
        assert!(letters.is_full() && letters.place(&ink(8, 8)).is_none());
        assert_eq!(letters.take_fresh().count(), usize::from(LETTERS));
        letters.start_over();
        assert_eq!(letters.place(&ink(8, 8)).map(|ink| ink.cell), Some(0));
        assert_eq!(
            letters.letter('ä'),
            None,
            "without a font there is no letter"
        );
    }
}
