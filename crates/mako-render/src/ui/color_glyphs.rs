use super::GLYPH_PADDING;
use super::lazy_texture::LazyTexture;
use crate::queue_gate::GatedQueue;

/// The side of the texture. 16 MiB, taken when a resource pack's first coloured glyph is drawn: room for
/// 49 of the largest ones or thousands of icons.
pub(super) const COLOR_SIZE: u32 = 2048;

/// The glyphs with colours of their own, on shelves in a texture beside the glyph atlas.
#[derive(Default)]
pub(super) struct ColorGlyphs {
    /// Where the next one goes, and how tall its shelf is.
    x: u32,
    y: u32,
    tall: u32,
    clear: bool,
    /// Those the graphics card does not have yet.
    fresh: Vec<([u32; 4], Vec<u8>)>,
}

impl ColorGlyphs {
    /// Its texture rectangle, or `None` when it does not fit any more.
    pub(super) fn pack(&mut self, w: u32, h: u32, rgba: &[u8]) -> Option<[f32; 4]> {
        if w == 0 || h == 0 || w > COLOR_SIZE || rgba.len() != (w * h * 4) as usize {
            return None;
        }
        if self.x + w > COLOR_SIZE {
            self.y += self.tall + GLYPH_PADDING;
            (self.x, self.tall) = (0, 0);
        }
        if self.y + h > COLOR_SIZE {
            return None;
        }
        let (x, y) = (self.x, self.y);
        self.fresh.push(([x, y, w, h], rgba.to_vec()));
        self.x += w + GLYPH_PADDING;
        self.tall = self.tall.max(h);
        Some([x, y, x + w, y + h].map(|side| side as f32 / COLOR_SIZE as f32))
    }

    /// Starts again from an empty texture.
    pub(super) fn restart(&mut self) {
        *self = Self {
            clear: true,
            ..Self::default()
        };
    }

    pub(super) fn send(&mut self, queue: &GatedQueue, texture: &LazyTexture) {
        if std::mem::take(&mut self.clear) {
            texture.free();
        }
        for (place, rgba) in self.fresh.drain(..) {
            texture.write(queue, place, &rgba);
        }
    }
}

#[cfg(test)]
impl ColorGlyphs {
    /// How many the graphics card does not have yet.
    pub(super) fn waiting(&self) -> usize {
        self.fresh.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glyphs_lie_apart_until_the_texture_is_full() {
        let mut glyphs = ColorGlyphs::default();
        let picture = vec![7; 256 * 256 * 4];
        let mut places: Vec<[f32; 4]> = Vec::new();
        while let Some(place) = glyphs.pack(256, 256, &picture) {
            places.push(place.map(|side| side * COLOR_SIZE as f32));
        }
        assert_eq!(places.len(), 49);
        for (index, [x0, y0, x1, y1]) in places.iter().enumerate() {
            assert!(*x1 <= COLOR_SIZE as f32 && *y1 <= COLOR_SIZE as f32);
            for [a0, b0, a1, b1] in &places[..index] {
                assert!(x1 < a0 || a1 < x0 || y1 < b0 || b1 < y0);
            }
        }
        glyphs.restart();
        assert!(glyphs.clear && glyphs.fresh.is_empty());
        assert!(glyphs.pack(256, 256, &picture).is_some());
        assert_eq!(glyphs.pack(2, 2, &[0; 3]), None);
    }
}
