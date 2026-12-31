//! Texts in the world in the game's whole font: name tags, signs and text displays. The sheet of the
//! name tags has only `font/ascii.png`; every other letter gets a cell of the entity sheet when a text
//! needs it.

use std::sync::Arc;

use mako_assets::Image;
use mako_render::mc_font::Ink;
use mako_render::v774::letters::{LETTER_CELL, LETTERS, LetterInk, LetterPicture, WorldLetter};
use mako_render::{LabelLine, McFont, rgb};
use rustc_hash::FxHashMap;

use crate::font::{BitmapFont, Format};
use crate::v774_chat::{FlatSpan, MARK_ITALIC, MARK_STRIKE, MARK_UNDERLINE};

/// Frames for which a full sheet of letters stays as it is, so that texts with more letters than it
/// holds do not fill it anew in every frame.
const FULL_FRAMES: u64 = 200;

/// How far a letter moves the pen, and where its ink is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Letter {
    pub advance: f32,
    pub ink: Option<LetterInk>,
}

#[derive(Debug, Default)]
pub struct WorldLetters {
    font: Option<Arc<McFont>>,
    known: FxHashMap<char, Letter>,
    used: u16,
    fresh: Vec<(u16, Image)>,
    frame: u64,
    /// The frame in which the cells were last given out anew.
    filled: u64,
    round: u64,
}

impl WorldLetters {
    pub fn set_font(&mut self, font: Option<Arc<McFont>>) {
        self.font = font;
        self.start_over();
    }

    /// Before the texts of a frame are laid out: a full sheet is given out anew now and then.
    pub fn begin_frame(&mut self) {
        self.frame = self.frame.wrapping_add(1);
        if self.used >= LETTERS && self.frame.wrapping_sub(self.filled) > FULL_FRAMES {
            self.filled = self.frame;
            self.start_over();
        }
    }

    /// Changes whenever the cells are given out anew: texts laid out before show other letters then.
    pub fn round(&self) -> u64 {
        self.round
    }

    /// The letter `c`, the box of an unknown one, or `None` without the game's font.
    fn letter(&mut self, c: char) -> Option<Letter> {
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

    fn start_over(&mut self) {
        self.known.clear();
        self.fresh.clear();
        self.used = 0;
        self.round = self.round.wrapping_add(1);
    }

    /// The letters that are not in the sheet yet.
    pub fn take_fresh(&mut self) -> std::vec::Drain<'_, (u16, Image)> {
        self.fresh.drain(..)
    }
}

/// The sheet of the name tags, and the game's whole font for what that does not have.
pub struct Fonts<'a> {
    pub sheet: &'a BitmapFont,
    pub letters: &'a mut WorldLetters,
}

/// A laid out line: its letters and the strokes through and under them.
#[derive(Debug, Default)]
pub struct Row {
    pub letters: Vec<WorldLetter>,
    pub strokes: Vec<LabelLine>,
    pub width: f32,
}

impl Row {
    pub fn content(
        &self,
    ) -> (
        impl Iterator<Item = WorldLetter> + Clone + '_,
        impl Iterator<Item = LabelLine> + Clone + '_,
    ) {
        (self.letters.iter().copied(), self.strokes.iter().copied())
    }
}

impl Fonts<'_> {
    /// How far `c` moves the pen, and its ink when it is not on the sheet.
    fn letter(&mut self, c: char, bold: bool) -> Option<(f32, Option<LetterInk>)> {
        if c.is_ascii() {
            return None;
        }
        let letter = self.letters.letter(c)?;
        let bold = if bold { 1.0 } else { 0.0 };
        Some((letter.advance + bold, letter.ink))
    }

    pub fn width(&mut self, text: &str, bold: bool) -> f32 {
        text.chars()
            .map(|c| match self.letter(c, bold) {
                Some((advance, _)) => advance,
                None => self.sheet.char_advance_styled(c, bold),
            })
            .sum()
    }

    /// Puts the letters of a line in their places.
    pub fn row(&mut self, line: &[FlatSpan]) -> Row {
        let mut row = Row::default();
        let mut pen = 0.0f32;
        for span in line {
            let start = pen;
            let color = rgb(span.color);
            let italic = span.marks & MARK_ITALIC != 0;
            let mut put = |x, picture| {
                row.letters.push(WorldLetter {
                    x,
                    picture,
                    color,
                    italic,
                });
            };
            for c in span.text.chars() {
                let Some((advance, ink)) = self.letter(c, span.bold) else {
                    let format = Format {
                        bold: span.bold,
                        ..Format::default()
                    };
                    let (code, advance, echo) = self.sheet.label_char(c, format);
                    put(pen, LetterPicture::Sheet(code));
                    if let Some(dx) = echo {
                        put(pen + dx, LetterPicture::Sheet(code));
                    }
                    pen += advance;
                    continue;
                };
                if let Some(ink) = ink {
                    put(pen, LetterPicture::Cell(ink));
                    if span.bold {
                        put(pen + 1.0, LetterPicture::Cell(ink));
                    }
                }
                pen += advance;
            }
            let mut stroke = |from, y| {
                row.strokes.push(LabelLine {
                    from,
                    to: pen,
                    y,
                    color,
                });
            };
            if span.marks & MARK_STRIKE != 0 {
                stroke(start, 3.0);
            }
            if span.marks & MARK_UNDERLINE != 0 {
                stroke(start - 1.0, 8.0);
            }
        }
        row.width = pen;
        row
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

/// Letters of a font with one glyph for each of `chars`, two wide and with ink.
#[cfg(test)]
pub(crate) fn test_letters(chars: &str) -> WorldLetters {
    let width = 4 * chars.chars().count() as u32;
    let png = mako_assets::encode_png(&Image {
        width,
        height: 4,
        rgba: (0..width * 4)
            .flat_map(|at| [255, 255, 255, if at % 4 < 2 { 255 } else { 0 }])
            .collect(),
    });
    let json = format!(
        r#"{{"providers":[{{"type":"bitmap","file":"t:f.png","ascent":3,"height":4,"chars":["{chars}"]}}]}}"#
    );
    let png = png.expect("a picture");
    let mut read = |path: &str| match path {
        "assets/minecraft/font/default.json" => Some(json.clone().into_bytes()),
        "assets/t/textures/f.png" => Some(png.clone()),
        _ => None,
    };
    let mut letters = WorldLetters::default();
    letters.set_font(McFont::load(&mut read).map(Arc::new));
    letters
}

/// What a row draws: the code of a letter of the sheet, or `None` for one with a cell of its own.
#[cfg(test)]
pub(crate) fn sheet_codes(row: &Row) -> Vec<Option<char>> {
    let codes = row.letters.iter().map(|letter| match letter.picture {
        LetterPicture::Sheet(code) => Some(char::from(code)),
        LetterPicture::Cell(_) => None,
    });
    codes.collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v774_chat::flatten;
    use mako_protocol::v774::nbt::Nbt;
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
        assert!(letters.place(&ink(8, 8)).is_none());
        assert_eq!(letters.take_fresh().count(), usize::from(LETTERS));
        let round = letters.round();
        for _ in 0..=FULL_FRAMES {
            assert_eq!(letters.round(), round);
            letters.begin_frame();
        }
        assert_ne!(letters.round(), round, "the texts are laid out anew");
        assert_eq!(letters.place(&ink(8, 8)).map(|ink| ink.cell), Some(0));
        assert_eq!(
            letters.letter('ä'),
            None,
            "without a font there is no letter"
        );
    }

    #[test]
    fn every_letter_beyond_the_sheet_has_a_place_and_an_echo_when_bold() {
        let sheet = BitmapFont::from_atlas(&[]);
        let mut letters = test_letters("éě❤");
        let mut fonts = Fonts {
            sheet: &sheet,
            letters: &mut letters,
        };
        let part = |text: &str, key: &str| {
            Nbt::Compound(vec![
                ("text".into(), Nbt::String(text.into())),
                (key.into(), Nbt::Byte(1)),
            ])
        };
        let mut spans = flatten(&part("é1", "bold"), &Default::default());
        spans.extend(flatten(&part("ě❤", "underlined"), &Default::default()));
        let row = fonts.row(&spans);
        assert_eq!(
            sheet_codes(&row),
            [None, None, Some('1'), Some('1'), None, None]
        );
        let one = sheet.char_advance_styled('1', true);
        let xs: Vec<f32> = row.letters.iter().map(|letter| letter.x).collect();
        assert_eq!(xs, [0.0, 1.0, 4.0, 5.0, 4.0 + one, 7.0 + one]);
        assert_eq!(row.width, 10.0 + one);
        assert_eq!(
            row.width,
            fonts.width("é1", true) + fonts.width("ě❤", false)
        );
        let line = row.strokes[0];
        assert_eq!((line.from, line.to), (3.0 + one, row.width));
        assert_eq!(letters.take_fresh().count(), 3);
    }
}
