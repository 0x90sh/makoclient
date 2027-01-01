//! Texts in the world in the game's whole font: name tags, signs and text displays. The sheet of the
//! name tags has only `font/ascii.png`; every other letter gets cells of the entity sheet when a text
//! needs it.

use std::sync::Arc;

use mako_assets::Image;
use mako_render::mc_font::Ink;
use mako_render::v774::letters::{
    LETTER_CELL, LETTER_COLUMNS, LETTER_ROWS, LetterInk, LetterPicture, WorldLetter,
};
use mako_render::{LabelLine, McFont, NamedFonts, rgb};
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
    /// How far to the right bold text draws it again, and how much wider it is then.
    pub bold: f32,
    /// A sprite or a head: drawn once and upright, whatever the text looks like.
    pub object: bool,
    pub ink: Option<LetterInk>,
}

/// Which cells of the sheet are taken: a bit for each column of each row.
#[derive(Debug, Default)]
struct Cells([u128; LETTER_ROWS as usize]);

impl Cells {
    /// The first free block of `w` by `h` cells, taken from now on.
    fn take(&mut self, w: u32, h: u32) -> Option<u16> {
        const ALL: u128 = (1 << LETTER_COLUMNS) - 1;
        if w == 0 || h == 0 || w > LETTER_COLUMNS || h > LETTER_ROWS {
            return None;
        }
        for top in 0..=LETTER_ROWS - h {
            let rows = &mut self.0[top as usize..(top + h) as usize];
            let mut free = !rows.iter().fold(0, |taken, row| taken | row) & ALL;
            for _ in 1..w {
                free &= free >> 1;
            }
            if free != 0 {
                let left = free.trailing_zeros();
                let block = ((1u128 << w) - 1) << left;
                rows.iter_mut().for_each(|row| *row |= block);
                return Some((top * LETTER_COLUMNS + left) as u16);
            }
        }
        None
    }
}

#[derive(Debug, Default)]
pub struct WorldLetters {
    font: Option<Arc<McFont>>,
    named: Arc<NamedFonts>,
    /// The named fonts that `known` has letters of, and `NamedFonts::changes` when they were looked at.
    used: FxHashMap<usize, Option<Arc<McFont>>>,
    changes: u64,
    /// By the number of a named font, `None` for the usual one.
    known: FxHashMap<(Option<usize>, char), Letter>,
    cells: Cells,
    /// A letter found no room.
    full: bool,
    fresh: Vec<(u16, Image)>,
    frame: u64,
    /// The frame in which the cells were last given out anew.
    filled: u64,
    round: u64,
}

impl WorldLetters {
    pub fn set_font(&mut self, font: Option<Arc<McFont>>, named: Arc<NamedFonts>) {
        self.font = font;
        self.named = named;
        self.start_over();
    }

    /// Before the texts of a frame are laid out: a full sheet is given out anew now and then.
    pub fn begin_frame(&mut self) {
        self.frame = self.frame.wrapping_add(1);
        if self.full && self.frame.wrapping_sub(self.filled) > FULL_FRAMES {
            self.filled = self.frame;
            self.start_over();
        }
        let changes = self.named.changes();
        if self.changes != changes {
            self.changes = changes;
            self.forget_changed();
        }
    }

    /// Forgets the objects that have another picture now.
    fn forget_changed(&mut self) {
        let before = self.used.len();
        self.used.retain(|&number, font| {
            let now = self.named.get(number);
            font.as_ref().map(Arc::as_ptr) == now.as_ref().map(Arc::as_ptr)
        });
        if self.used.len() < before {
            self.known.retain(|(number, _), _| {
                number.is_none_or(|number| self.used.contains_key(&number))
            });
            self.round = self.round.wrapping_add(1);
        }
    }

    /// Changes whenever the cells are given out anew: texts laid out before show other letters then.
    pub fn round(&self) -> u64 {
        self.round
    }

    /// The letter `c`, the box of an unknown one, or `None` without the game's font.
    fn letter(&mut self, named: Option<usize>, c: char) -> Option<Letter> {
        if let Some(&letter) = self.known.get(&(named, c)) {
            return Some(letter);
        }
        let usual = self.font.as_ref()?;
        let font = match named {
            Some(number) => {
                let font = self.named.get(number);
                self.used.insert(number, font.clone());
                font
            }
            None => Some(Arc::clone(usual)),
        };
        let info = font
            .and_then(|font| font.glyph(c))
            .unwrap_or_else(McFont::missing);
        let letter = Letter {
            advance: info.advance,
            bold: info.bold,
            object: info.object,
            ink: info.ink.as_ref().and_then(|ink| self.place(ink)),
        };
        self.known.insert((named, c), letter);
        Some(letter)
    }

    fn place(&mut self, ink: &Ink) -> Option<LetterInk> {
        let size = [ink.bitmap.w, ink.bitmap.h];
        let [w, h] = size.map(|side| side.div_ceil(LETTER_CELL));
        let Some(cell) = self.cells.take(w, h) else {
            self.full = true;
            return None;
        };
        self.fresh.push((cell, cell_picture(ink)));
        Some(LetterInk {
            cell,
            top: ink.top,
            size: [ink.width, ink.height],
            texels: size.map(|side| side as f32),
        })
    }

    fn start_over(&mut self) {
        self.known.clear();
        self.used.clear();
        self.fresh.clear();
        self.cells = Cells::default();
        self.full = false;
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
    /// The shadows of the letters and strokes, in their places.
    pub shadow: Option<Box<Row>>,
}

impl Row {
    /// The shadows and what lies on them, in the order they are drawn.
    pub fn parts(&self) -> impl Iterator<Item = &Row> {
        self.shadow.as_deref().into_iter().chain([self])
    }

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
    /// The number of a span's font.
    fn named(&self, span: &FlatSpan) -> Option<usize> {
        span.font().map(|id| self.letters.named.number(id))
    }

    /// `None` for a letter of the sheet.
    fn letter(&mut self, named: Option<usize>, c: char) -> Option<Letter> {
        if named.is_none() && c.is_ascii() && !self.sheet.stretched() {
            return None;
        }
        self.letters.letter(named, c)
    }

    /// How wide `text` is in the looks of `span`.
    pub fn width(&mut self, text: &str, span: &FlatSpan) -> f32 {
        let named = self.named(span);
        text.chars()
            .map(|c| match self.letter(named, c) {
                Some(letter) if span.bold => letter.advance + letter.bold,
                Some(letter) => letter.advance,
                None => self.sheet.char_advance_styled(c, span.bold),
            })
            .sum()
    }

    /// Puts the letters of a line in their places, and their shadows when `shadows` or a span wants them.
    pub fn row(&mut self, line: &[FlatSpan], shadows: bool) -> Row {
        let mut row = Row::default();
        let mut below = Row::default();
        let mut pen = 0.0f32;
        for span in line {
            let start = pen;
            let color = rgb(span.color);
            let named = self.named(span);
            let shadow = span.shadow(shadows);
            let italic = span.marks & MARK_ITALIC != 0;
            let mut put = |x, picture, italic| {
                let letter = WorldLetter {
                    x,
                    y: 0.0,
                    picture,
                    color,
                    italic,
                };
                row.letters.push(letter);
                if let Some(color) = shadow {
                    below.letters.push(WorldLetter {
                        x: x + 1.0,
                        y: 1.0,
                        color,
                        ..letter
                    });
                }
            };
            for c in span.text.chars() {
                let Some(letter) = self.letter(named, c) else {
                    let format = Format {
                        bold: span.bold,
                        ..Format::default()
                    };
                    let (code, advance, echo) = self.sheet.label_char(c, format);
                    put(pen, LetterPicture::Sheet(code), italic);
                    if let Some(dx) = echo {
                        put(pen + dx, LetterPicture::Sheet(code), italic);
                    }
                    pen += advance;
                    continue;
                };
                let bold = if span.bold { letter.bold } else { 0.0 };
                if let Some(ink) = letter.ink {
                    let italic = italic && !letter.object;
                    put(pen, LetterPicture::Cell(ink), italic);
                    if span.bold && !letter.object {
                        put(pen + bold, LetterPicture::Cell(ink), italic);
                    }
                }
                pen += letter.advance + bold;
            }
            let mut stroke = |from: f32, y: f32| {
                row.strokes.push(LabelLine {
                    from,
                    to: pen,
                    y,
                    color,
                });
                if let Some(color) = shadow {
                    below.strokes.push(LabelLine {
                        from: from + 1.0,
                        to: pen + 1.0,
                        y: y + 1.0,
                        color,
                    });
                }
            };
            if span.marks & MARK_STRIKE != 0 {
                stroke(start - 1.0, 3.5);
            }
            if span.marks & MARK_UNDERLINE != 0 {
                stroke(start - 1.0, 8.0);
            }
        }
        row.width = pen;
        if !(below.letters.is_empty() && below.strokes.is_empty()) {
            row.shadow = Some(Box::new(below));
        }
        row
    }
}

/// The ink in the upper left corner of its cells, the rest of them clear.
fn cell_picture(ink: &Ink) -> Image {
    let [w, h] = [ink.bitmap.w, ink.bitmap.h];
    let [width, height] = [w, h].map(|side| side.next_multiple_of(LETTER_CELL));
    let mut rgba = vec![0u8; (width * height * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let to = ((y * width + x) * 4) as usize;
            let texel = ink.bitmap.pixels.rgba((y * w + x) as usize);
            rgba[to..to + 4].copy_from_slice(&texel);
        }
    }
    Image {
        width,
        height,
        rgba,
    }
}

/// Letters of a font with one glyph for each of `chars`, two wide and with ink. The font `hud` has
/// the same.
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
        "assets/minecraft/font/default.json" | "assets/minecraft/font/hud.json" => {
            Some(json.clone().into_bytes())
        }
        "assets/t/textures/f.png" => Some(png.clone()),
        _ => None,
    };
    let mut letters = WorldLetters::default();
    let (font, named) = NamedFonts::load(&["minecraft:hud".into()], Default::default(), &mut read);
    letters.set_font(font, Arc::new(named));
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
    use mako_render::mc_font::{Bitmap, Pixels};
    use mako_render::v774::letters::LETTERS;

    fn ink(w: u32, h: u32) -> Ink {
        Ink {
            width: w as f32 / 2.0,
            height: h as f32 / 2.0,
            top: 0.0,
            bitmap: Bitmap {
                w,
                h,
                pixels: Pixels::Alpha((0..w * h).map(|i| (i % 251) as u8).collect()),
            },
        }
    }

    #[test]
    fn a_letter_keeps_its_texels() {
        let image = cell_picture(&ink(9, 12));
        assert_eq!([image.width, image.height], [16, 16]);
        assert_eq!(image.rgba[((2 * 16 + 3) * 4 + 3) as usize], 2 * 9 + 3);
        assert_eq!(image.rgba[(12 * 16 * 4 + 3) as usize], 0);
    }

    #[test]
    fn a_large_coloured_picture_takes_a_block_of_cells() {
        let mut picture = ink(40, 20);
        let colors = (0..40 * 20).flat_map(|at| [(at % 40) as u8, (at / 40) as u8, 7, 255]);
        picture.bitmap.pixels = Pixels::Rgba(colors.collect());
        let mut letters = WorldLetters::default();
        let small = letters.place(&ink(8, 8)).expect("room for a letter");
        let large = letters.place(&picture).expect("room for a picture");
        assert_eq!((small.cell, large.cell), (0, 1));
        assert_eq!(large.texels, [40.0, 20.0]);
        assert_eq!(large.size, [20.0, 10.0]);
        // Past the three columns of the picture.
        let next = [(); 3].map(|()| letters.place(&ink(16, 16)).map(|ink| ink.cell));
        assert_eq!(next, [4, 5, 6].map(Some));
        let (cell, image) = letters.take_fresh().nth(1).expect("the picture");
        assert_eq!((cell, image.width, image.height), (1, 48, 32));
        let texel = |x: usize, y: usize| &image.rgba[(y * 48 + x) * 4..][..4];
        assert_eq!(texel(39, 19), [39, 19, 7, 255]);
        assert_eq!(texel(40, 19), [0; 4]);
        assert_eq!(texel(0, 20), [0; 4]);
    }

    #[test]
    fn blocks_of_cells_never_overlap() {
        let mut cells = Cells::default();
        let mut taken = vec![false; usize::from(LETTERS)];
        let mixed = (0..200u32).map(|step| (1 + step * 7 % 16, 1 + step * 5 % 16));
        for (w, h) in mixed.chain(std::iter::repeat_n((1, 1), taken.len())) {
            let Some(cell) = cells.take(w, h) else {
                continue;
            };
            let (left, top) = (
                u32::from(cell) % LETTER_COLUMNS,
                u32::from(cell) / LETTER_COLUMNS,
            );
            assert!(left + w <= LETTER_COLUMNS && top + h <= LETTER_ROWS);
            for at in (top..top + h).flat_map(|y| (left..left + w).map(move |x| (x, y))) {
                let cell = &mut taken[(at.1 * LETTER_COLUMNS + at.0) as usize];
                assert!(!std::mem::replace(cell, true));
            }
        }
        assert!(taken.iter().all(|&cell| cell), "single cells fill the gaps");
        assert_eq!(cells.take(1, 1), None);
        assert_eq!(Cells::default().take(17, 17), None);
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
            letters.letter(None, 'ä'),
            None,
            "without a font there is no letter"
        );
    }

    #[test]
    fn a_pack_with_a_finer_sheet_draws_its_names_with_the_whole_font() {
        let drawn = |side: u32| {
            let sheet = BitmapFont::from_sheet(&Image {
                width: side,
                height: side,
                rgba: vec![255; (side * side * 4) as usize],
            });
            let mut letters = test_letters("ab");
            let mut fonts = Fonts {
                sheet: &sheet,
                letters: &mut letters,
            };
            let line = flatten(&Nbt::String("ab".into()), &Default::default());
            sheet_codes(&fonts.row(&line, false))
        };
        assert_eq!(drawn(128), [Some('a'), Some('b')]);
        assert_eq!(drawn(256), [None, None]);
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
        let row = fonts.row(&spans, false);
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
            fonts.width("é1", &spans[0]) + fonts.width("ě❤", &spans[1])
        );
        let line = row.strokes[0];
        assert_eq!((line.from, line.to), (3.0 + one, row.width));
        assert_eq!(letters.take_fresh().count(), 3);
    }

    /// `1.21.11-shots-fonts`, frames `tags`, `displays` and `chat_objects`.
    #[test]
    fn an_object_is_one_upright_letter_that_can_change() {
        let sheet = BitmapFont::from_atlas(&[]);
        let mut letters = test_letters("a");
        let stone = Nbt::Compound(vec![
            ("sprite".into(), Nbt::String("block/stone".into())),
            ("bold".into(), Nbt::Byte(1)),
            ("italic".into(), Nbt::Byte(1)),
        ]);
        let line = flatten(&stone, &Default::default());
        let row = |letters: &mut WorldLetters| {
            letters.begin_frame();
            let sheet = &sheet;
            Fonts { sheet, letters }.row(&line, false)
        };
        let empty = row(&mut letters);
        assert_eq!((empty.width, empty.letters.len()), (9.0, 0));
        let named = Arc::clone(&letters.named);
        let ids = named.take_wanted(9);
        for side in [16, 8] {
            let round = letters.round();
            let picture = Image {
                width: side,
                height: side,
                rgba: vec![90; (side * side * 4) as usize],
            };
            named.set_object(&ids[0], &picture);
            let shown = row(&mut letters);
            assert_ne!(letters.round(), round, "other texts are laid out anew too");
            assert_eq!((shown.width, shown.letters.len()), (9.0, 1));
            assert!(!shown.letters[0].italic);
            let LetterPicture::Cell(ink) = shown.letters[0].picture else {
                panic!("it is no letter of the sheet");
            };
            assert_eq!((ink.top, ink.size), (-1.0, [8.0; 2]));
            assert_eq!(ink.texels, [side as f32; 2]);
        }
        let round = letters.round();
        row(&mut letters);
        assert_eq!(letters.round(), round);
    }

    /// `1.21.11-shots-fonts`, frames `tags` and `world_shadow`.
    #[test]
    fn spans_have_letters_of_their_font_and_shadows_of_their_colour() {
        let sheet = BitmapFont::from_atlas(&[]);
        let mut letters = test_letters("aé");
        let mut fonts = Fonts {
            sheet: &sheet,
            letters: &mut letters,
        };
        let span = |font: &str, shadow| {
            let text = Nbt::Compound(vec![
                ("text".into(), Nbt::String("a".into())),
                ("font".into(), Nbt::String(font.into())),
                ("shadow_color".into(), Nbt::Int(shadow)),
            ]);
            flatten(&text, &Default::default())
        };
        let line = [span("hud", 0), span("default", -65536), span("none", 0)].concat();
        let row = fonts.row(&line, true);
        assert_eq!(sheet_codes(&row), [None, Some('a'), None]);
        let box_width = 6.0;
        assert_eq!(
            row.width,
            3.0 + sheet.char_advance_styled('a', false) + box_width
        );
        let shadow = row.shadow.as_deref().expect("the shadow of the middle one");
        assert_eq!(sheet_codes(shadow), [Some('a')]);
        let dark = shadow.letters[0];
        assert_eq!((dark.x, dark.y), (4.0, 1.0));
        assert_eq!(dark.color, [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(row.parts().count(), 2);
        assert!(fonts.row(&line[..1], true).shadow.is_none());

        let usual = flatten(&Nbt::String("é".into()), &Default::default());
        assert!(fonts.row(&usual, false).shadow.is_none());
        let shadow = fonts.row(&usual, true).shadow.expect("a usual shadow");
        assert_eq!(shadow.letters[0].color, [0.25, 0.25, 0.25, 1.0]);
    }
}
