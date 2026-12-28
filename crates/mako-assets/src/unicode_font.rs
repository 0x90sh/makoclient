use crate::{Error, Image, Result};

pub const GLYPH_SIZES_PATH: &str = "assets/minecraft/font/glyph_sizes.bin";
pub const GLYPH_COUNT: usize = 65536;
pub const GLYPH_CELL: u32 = 16;
pub const GLYPH_CELL_BYTES: usize = (GLYPH_CELL * GLYPH_CELL * 4) as usize;

pub fn glyph_page_path(page: u8) -> String {
    format!("assets/minecraft/textures/font/unicode_page_{page:02x}.png")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GlyphSizes {
    bytes: Box<[u8]>,
}

impl GlyphSizes {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        if bytes.len() != GLYPH_COUNT {
            return Err(Error::InvalidGlyphSizes(bytes.len()));
        }
        Ok(Self {
            bytes: bytes.into(),
        })
    }

    fn raw(&self, point: u16) -> u8 {
        self.bytes[usize::from(point)]
    }

    pub fn is_blank(&self, point: u16) -> bool {
        self.raw(point) == 0
    }

    pub fn start(&self, point: u16) -> u32 {
        u32::from(self.raw(point) >> 4)
    }

    pub fn end(&self, point: u16) -> u32 {
        u32::from(self.raw(point) & 15) + 1
    }

    pub fn ink_width(&self, point: u16) -> u32 {
        self.end(point).saturating_sub(self.start(point))
    }

    pub fn advance(&self, point: u16) -> f32 {
        if self.is_blank(point) {
            return 0.0;
        }
        self.ink_width(point) as f32 / 2.0 + 1.0
    }
}

pub fn glyph_location(point: u16) -> (u8, u32, u32) {
    let index = u32::from(point & 0xff);
    ((point >> 8) as u8, index % 16, index / 16)
}

pub fn page_alpha(page: &Image) -> Option<Vec<u8>> {
    let valid = page.width == page.height
        && page.width >= GLYPH_CELL
        && page.width.is_multiple_of(16)
        && page.rgba.len() == (page.width * page.height * 4) as usize;
    valid.then(|| {
        page.rgba
            .as_chunks::<4>()
            .0
            .iter()
            .map(|px| px[3])
            .collect()
    })
}

/// The side of the largest page that is kept: 16 glyphs of `GLYPH_CELL` pixels.
pub(crate) const KEPT_PAGE_SIZE: u32 = GLYPH_CELL * 16;

/// A larger page cut down to the pixels `glyph_cell` samples from it, so the glyphs stay the
/// same. Smaller pages are kept as they are.
pub(crate) fn trim_page(alpha: Vec<u8>, page_size: u32) -> (u32, Vec<u8>) {
    if page_size <= KEPT_PAGE_SIZE
        || !page_size.is_multiple_of(16)
        || alpha.len() != page_size as usize * page_size as usize
    {
        return (page_size, alpha);
    }
    let source = page_size / 16;
    let at = |to: u32| to / GLYPH_CELL * source + to % GLYPH_CELL * source / GLYPH_CELL;
    let mut kept = Vec::with_capacity((KEPT_PAGE_SIZE * KEPT_PAGE_SIZE) as usize);
    for y in 0..KEPT_PAGE_SIZE {
        let row = at(y) as usize * page_size as usize;
        kept.extend((0..KEPT_PAGE_SIZE).map(|x| alpha[row + at(x) as usize]));
    }
    (KEPT_PAGE_SIZE, kept)
}

pub fn glyph_cell(alpha: &[u8], page_size: u32, point: u16) -> Option<[u8; GLYPH_CELL_BYTES]> {
    if page_size < GLYPH_CELL
        || !page_size.is_multiple_of(16)
        || alpha.len() != (page_size * page_size) as usize
    {
        return None;
    }
    let (_, column, row) = glyph_location(point);
    let source = page_size / 16;
    let mut cell = [0u8; GLYPH_CELL_BYTES];
    for y in 0..GLYPH_CELL {
        for x in 0..GLYPH_CELL {
            let sx = column * source + x * source / GLYPH_CELL;
            let sy = row * source + y * source / GLYPH_CELL;
            let value = alpha[(sy * page_size + sx) as usize];
            let at = ((y * GLYPH_CELL + x) * 4) as usize;
            cell[at..at + 4].copy_from_slice(&[255, 255, 255, value]);
        }
    }
    Some(cell)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sizes(entries: &[(u16, u8)]) -> GlyphSizes {
        let mut bytes = vec![0u8; GLYPH_COUNT];
        for &(point, value) in entries {
            bytes[usize::from(point)] = value;
        }
        GlyphSizes::parse(&bytes).unwrap()
    }

    #[test]
    fn nibbles_are_start_and_inclusive_end() {
        let table = sizes(&[(0x41, 0x25), (0x42, 0x0f)]);
        assert_eq!((table.start(0x41), table.end(0x41)), (2, 6));
        assert_eq!(table.ink_width(0x41), 4);
        assert_eq!(table.advance(0x41), 3.0);
        assert_eq!((table.start(0x42), table.end(0x42)), (0, 16));
        assert_eq!(table.advance(0x42), 9.0);
    }

    #[test]
    fn zero_entry_is_blank_with_no_advance() {
        let table = sizes(&[]);
        assert!(table.is_blank(0x4e2d));
        assert_eq!(table.advance(0x4e2d), 0.0);
    }

    #[test]
    fn backwards_range_has_no_ink() {
        let table = sizes(&[(0x30, 0x91)]);
        assert_eq!(table.ink_width(0x30), 0);
        assert_eq!(table.advance(0x30), 1.0);
    }

    #[test]
    fn wrong_file_size_is_rejected() {
        assert!(matches!(
            GlyphSizes::parse(&[0u8; 100]),
            Err(Error::InvalidGlyphSizes(100))
        ));
        assert!(GlyphSizes::parse(&vec![0u8; GLYPH_COUNT + 1]).is_err());
    }

    #[test]
    fn code_points_map_to_pages_and_cells() {
        assert_eq!(glyph_location(0x0041), (0x00, 1, 4));
        assert_eq!(glyph_location(0x042f), (0x04, 15, 2));
        assert_eq!(glyph_location(0x4e2d), (0x4e, 13, 2));
        assert_eq!(glyph_location(0xffff), (0xff, 15, 15));
    }

    #[test]
    fn page_paths_use_two_hex_digits() {
        assert_eq!(
            glyph_page_path(0x0a),
            "assets/minecraft/textures/font/unicode_page_0a.png"
        );
        assert_eq!(
            glyph_page_path(0xff),
            "assets/minecraft/textures/font/unicode_page_ff.png"
        );
    }

    #[test]
    fn cell_copies_the_right_square_of_a_page() {
        let mut alpha = vec![0u8; 256 * 256];
        let (_, column, row) = glyph_location(0x0412);
        alpha[((row * 16 + 3) * 256 + column * 16 + 5) as usize] = 200;
        let cell = glyph_cell(&alpha, 256, 0x0412).unwrap();
        let at = ((3 * GLYPH_CELL + 5) * 4) as usize;
        assert_eq!(&cell[at..at + 4], &[255, 255, 255, 200]);
        assert_eq!(
            cell.iter().skip(3).step_by(4).filter(|a| **a > 0).count(),
            1
        );
    }

    #[test]
    fn larger_pages_are_sampled_down_to_one_cell() {
        let mut alpha = vec![0u8; 512 * 512];
        let (_, column, row) = glyph_location(0x0001);
        for y in 0..32 {
            for x in 0..32 {
                alpha[((row * 32 + y) * 512 + column * 32 + x) as usize] = 255;
            }
        }
        let cell = glyph_cell(&alpha, 512, 0x0001).unwrap();
        assert!(cell.iter().skip(3).step_by(4).all(|a| *a == 255));
    }

    #[test]
    fn a_trimmed_page_gives_the_same_cells() {
        let alpha: Vec<u8> = (0..512u32 * 512).map(|i| (i % 251) as u8).collect();
        let (size, kept) = trim_page(alpha.clone(), 512);
        assert_eq!((size, kept.len()), (256, 256 * 256));
        for point in [0, 0x41, 0xff] {
            assert_eq!(
                glyph_cell(&kept, size, point),
                glyph_cell(&alpha, 512, point)
            );
        }
    }

    #[test]
    fn malformed_pages_are_rejected() {
        let wide = Image {
            width: 256,
            height: 128,
            rgba: vec![0; 256 * 128 * 4],
        };
        assert!(page_alpha(&wide).is_none());
        assert!(glyph_cell(&[0; 10], 256, 0).is_none());
        let page = Image {
            width: 256,
            height: 256,
            rgba: vec![9; 256 * 256 * 4],
        };
        assert_eq!(page_alpha(&page).unwrap().len(), 256 * 256);
    }
}
