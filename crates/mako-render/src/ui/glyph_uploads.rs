use super::ATLAS_SIZE;
use crate::queue_gate::GatedQueue;

/// New glyphs on one shelf of the atlas, from column `left` to column `right`.
struct Strip {
    top: u32,
    left: u32,
    right: u32,
    /// Whole atlas rows, so that a taller glyph only adds rows.
    rows: Vec<u8>,
}

/// Glyphs packed since the last frame. They are freed once the graphics card has them.
#[derive(Default)]
pub(super) struct GlyphUploads {
    clear: bool,
    strips: Vec<Strip>,
}

impl GlyphUploads {
    /// Adds a bitmap of `w` by `h`. The atlas fills its shelves from left to right.
    pub(super) fn add(&mut self, [x, y, w, h]: [u32; 4], bitmap: &[u8]) {
        if w == 0 || h == 0 {
            return;
        }
        if self.strips.last().is_none_or(|strip| strip.top != y) {
            self.strips.push(Strip {
                top: y,
                left: x,
                right: x,
                rows: Vec::new(),
            });
        }
        let Some(strip) = self.strips.last_mut() else {
            return;
        };
        strip.right = x + w;
        let stride = ATLAS_SIZE as usize;
        let wanted = h as usize * stride;
        if strip.rows.len() < wanted {
            strip.rows.resize(wanted, 0);
        }
        let (x, w) = (x as usize, w as usize);
        let rows = strip.rows.chunks_exact_mut(stride);
        for (row, glyph) in rows.zip(bitmap.chunks_exact(w)) {
            row[x..x + w].copy_from_slice(glyph);
        }
    }

    /// The atlas starts again from empty.
    pub(super) fn restart(&mut self) {
        self.clear = true;
        self.strips.clear();
    }

    pub(super) fn send(&mut self, queue: &GatedQueue, atlas: &wgpu::Texture) {
        if std::mem::take(&mut self.clear) {
            let empty = vec![0; (ATLAS_SIZE * ATLAS_SIZE) as usize];
            write(queue, atlas, [0, 0, ATLAS_SIZE, ATLAS_SIZE], &empty);
        }
        for strip in self.strips.drain(..) {
            let height = strip.rows.len() as u32 / ATLAS_SIZE;
            let end = strip.rows.len() - (ATLAS_SIZE - strip.right) as usize;
            write(
                queue,
                atlas,
                [strip.left, strip.top, strip.right - strip.left, height],
                &strip.rows[strip.left as usize..end],
            );
        }
    }
}

fn write(queue: &GatedQueue, atlas: &wgpu::Texture, [x, y, w, h]: [u32; 4], rows: &[u8]) {
    let mut destination = atlas.as_image_copy();
    destination.origin = wgpu::Origin3d { x, y, z: 0 };
    queue.write_texture(
        destination,
        rows,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(ATLAS_SIZE),
            rows_per_image: None,
        },
        wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glyphs_of_one_shelf_go_up_together_and_only_their_columns() {
        let mut uploads = GlyphUploads::default();
        uploads.add([5, 1, 2, 1], &[1, 2]);
        uploads.add([8, 1, 1, 2], &[3, 4]);
        uploads.add([1, 9, 1, 1], &[5]);
        assert_eq!(uploads.strips.len(), 2);

        let shelf = &uploads.strips[0];
        let stride = ATLAS_SIZE as usize;
        assert_eq!((shelf.top, shelf.left, shelf.right), (1, 5, 9));
        assert_eq!(shelf.rows.len(), 2 * stride);
        assert_eq!(shelf.rows[5..9], [1, 2, 0, 3]);
        assert_eq!(shelf.rows[stride + 5..stride + 9], [0, 0, 0, 4]);

        uploads.restart();
        assert!(uploads.clear);
        assert!(
            uploads.strips.is_empty(),
            "old glyphs are not sent any more"
        );
    }
}
