//! Glyph choice and widths shared by the GUI font and the sign text in the world mesh, so both pick the same
//! glyph for a character.

use crate::UnicodeFont;

pub const SHEET_CELL: u32 = 8;
pub const SPACE_WIDTH: u8 = 3;

pub const SHEET_LEAD: [char; 25] = [
    'À', 'Á', 'Â', 'È', 'Ê', 'Ë', 'Í', 'Ó', 'Ô', 'Õ', 'Ú', 'ß', 'ã', 'õ', 'ğ', 'İ', 'ı', 'Œ', 'œ',
    'Ş', 'ş', 'Ŵ', 'ŵ', 'ž', 'ȇ',
];

pub const SHEET_HIGH: [char; 128] = [
    'Ç', 'ü', 'é', 'â', 'ä', 'à', 'å', 'ç', 'ê', 'ë', 'è', 'ï', 'î', 'ì', 'Ä', 'Å', 'É', 'æ', 'Æ',
    'ô', 'ö', 'ò', 'û', 'ù', 'ÿ', 'Ö', 'Ü', 'ø', '£', 'Ø', '×', 'ƒ', 'á', 'í', 'ó', 'ú', 'ñ', 'Ñ',
    'ª', 'º', '¿', '®', '¬', '½', '¼', '¡', '«', '»', '░', '▒', '▓', '│', '┤', '╡', '╢', '╖', '╕',
    '╣', '║', '╗', '╝', '╜', '╛', '┐', '└', '┴', '┬', '├', '─', '┼', '╞', '╟', '╚', '╔', '╩', '╦',
    '╠', '═', '╬', '╧', '╨', '╤', '╥', '╙', '╘', '╒', '╓', '╫', '╪', '┘', '┌', '█', '▄', '▌', '▐',
    '▀', 'α', 'β', 'Γ', 'π', 'Σ', 'σ', 'μ', 'τ', 'Φ', 'Θ', 'Ω', 'δ', '∞', '∅', '∈', '∩', '≡', '±',
    '≥', '≤', '⌠', '⌡', '÷', '≈', '°', '∙', '·', '√', 'ⁿ', '²', '■', '\0',
];

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Glyph {
    Space,
    Sheet(u8),
    Page(u16),
    Empty,
}

pub fn sheet_code(c: char) -> Option<u8> {
    match c {
        ' '..='~' => Some(c as u8),
        '\0' => None,
        _ if c.is_ascii() => None,
        _ => {
            if let Some(i) = SHEET_LEAD.iter().position(|&l| l == c) {
                return Some(i as u8);
            }
            SHEET_HIGH
                .iter()
                .position(|&h| h == c)
                .map(|i| (128 + i) as u8)
        }
    }
}

/// Width of each `ascii.png` glyph: the last used pixel column of its 8x8 cell.
pub fn glyph_widths(alpha: impl Fn(u32, u32) -> u8) -> [u8; 256] {
    let mut widths = [4; 256];
    for (code, width) in widths.iter_mut().enumerate() {
        let (cx, cy) = (code as u32 % 16, code as u32 / 16);
        let mut right = 0;
        for x in 0..SHEET_CELL {
            let column_used =
                (0..SHEET_CELL).any(|y| alpha(cx * SHEET_CELL + x, cy * SHEET_CELL + y) > 0);
            if column_used {
                right = x + 1;
            }
        }
        *width = right as u8;
    }
    widths[b' ' as usize] = SPACE_WIDTH;
    widths
}

/// The glyph the game draws for `c`: an `ascii.png` cell, a unicode page glyph, or nothing.
pub fn glyph_for(c: char, unicode: Option<&UnicodeFont>) -> Glyph {
    if c == ' ' {
        return Glyph::Space;
    }
    let forced = unicode.is_some_and(UnicodeFont::forced);
    if !forced && let Some(code) = sheet_code(c) {
        return Glyph::Sheet(code);
    }
    let Some(unicode) = unicode else {
        return Glyph::Sheet(b'?');
    };
    // A character past the basic plane is two UTF-16 halves to the game, and the size table marks every half as
    // blank, so the game draws nothing for it. Servers rely on that to put emoji in lines as invisible spacers.
    let Ok(point) = u16::try_from(u32::from(c)) else {
        let mut halves = [0u16; 2];
        return if c
            .encode_utf16(&mut halves)
            .iter()
            .all(|&h| unicode.sizes().is_blank(h))
        {
            Glyph::Empty
        } else {
            Glyph::Sheet(b'?')
        };
    };
    if unicode.sizes().is_blank(point) {
        Glyph::Empty
    } else {
        Glyph::Page(point)
    }
}

/// Extra advance of a bold glyph (it is drawn twice, this far apart).
pub fn bold_offset(glyph: Glyph) -> f32 {
    match glyph {
        Glyph::Page(_) | Glyph::Empty => 0.5,
        Glyph::Space | Glyph::Sheet(_) => 1.0,
    }
}

/// Pen advance of `glyph` in GUI pixels, bold included.
pub fn glyph_advance(
    glyph: Glyph,
    widths: &[u8; 256],
    unicode: Option<&UnicodeFont>,
    bold: bool,
) -> f32 {
    let base = match glyph {
        Glyph::Space => f32::from(SPACE_WIDTH) + 1.0,
        Glyph::Sheet(code) => f32::from(widths[usize::from(code)]) + 1.0,
        Glyph::Page(point) => unicode.map_or(0.0, |u| u.sizes().advance(point)),
        Glyph::Empty => 0.0,
    };
    base + if bold { bold_offset(glyph) } else { 0.0 }
}
