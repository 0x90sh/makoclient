//! Pictures for places on the entity sheet that have the size of the game's own picture. A resource
//! pack may have them finer, coarser or in an odd size: they are taken texel by texel, so the model
//! shows the same part of the picture as it does in the real client, only less fine.

use mako_assets::{Image, decode_png};

use super::entities::fine_cells::FineCell;

pub type Read<'a> = dyn FnMut(&str) -> Option<Vec<u8>> + 'a;

/// What goes into a cell of the sheet, and the file it is from if that is finer.
pub type Upload = (u16, Image, Option<FineCell>);

/// The picture at `path`, `size` texels large. `None` when there is none or it can't be read.
pub fn load(path: &str, size: [u32; 2], read: &mut Read<'_>) -> Option<Image> {
    load_fine(path, size, read).map(|(image, _)| image)
}

/// The same for a picture that has a cell for itself.
pub fn load_fine(
    path: &str,
    size: [u32; 2],
    read: &mut Read<'_>,
) -> Option<(Image, Option<FineCell>)> {
    let bytes = read(path)?;
    match decode_png(&bytes) {
        Ok(image) => {
            let finer = image.width > size[0] || image.height > size[1];
            let path = path.into();
            let fine = finer.then_some(FineCell { path, own: size });
            Some((fitted(image, size), fine))
        }
        Err(error) => {
            log::warn!("cannot read {path}: {error}");
            None
        }
    }
}

/// `image` with `size` texels, each the one in the middle of what it stands for.
pub fn fitted(image: Image, size: [u32; 2]) -> Image {
    let from = [image.width, image.height];
    if from == size {
        return image;
    }
    let at = |axis: usize, to: u32| (2 * to + 1) * from[axis] / (2 * size[axis]);
    let mut rgba = Vec::with_capacity((size[0] * size[1] * 4) as usize);
    for y in 0..size[1] {
        for x in 0..size[0] {
            let start = ((at(1, y) * from[0] + at(0, x)) * 4) as usize;
            rgba.extend_from_slice(&image.rgba[start..start + 4]);
        }
    }
    Image {
        width: size[0],
        height: size[1],
        rgba,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every texel says where it lies.
    fn marked(width: u32, height: u32) -> Image {
        let texels = (0..height).flat_map(|y| (0..width).map(move |x| [x as u8, y as u8, 0, 255]));
        Image {
            width,
            height,
            rgba: texels.flatten().collect(),
        }
    }

    #[test]
    fn a_picture_of_any_size_keeps_its_parts_in_place() {
        for [width, height] in [[8, 4], [16, 8], [32, 16], [4, 2], [12, 6], [7, 13], [1, 1]] {
            let ours = fitted(marked(width, height), [8, 4]);
            assert_eq!(
                [ours.width, ours.height, 128],
                [8, 4, ours.rgba.len() as u32]
            );
            for y in 0..4 {
                for x in 0..8 {
                    let at = ((y * 8 + x) * 4) as usize;
                    // The middle of the texel, in the pack's own texels.
                    let middle = [
                        (f64::from(x) + 0.5) / 8.0 * f64::from(width),
                        (f64::from(y) + 0.5) / 4.0 * f64::from(height),
                    ];
                    assert_eq!(ours.rgba[at], middle[0] as u8, "{width}x{height}");
                    assert_eq!(ours.rgba[at + 1], middle[1] as u8, "{width}x{height}");
                }
            }
        }
    }

    #[test]
    fn a_finer_picture_says_where_it_is_from() {
        let fine = |width, height| {
            let png = mako_assets::encode_png(&marked(width, height)).unwrap();
            let (image, fine) = load_fine("bell", [8, 4], &mut |_| Some(png.clone())).unwrap();
            assert_eq!([image.width, image.height], [8, 4]);
            fine.map(|fine| (fine.path.to_string(), fine.own))
        };
        assert_eq!(fine(16, 8), Some(("bell".to_string(), [8, 4])));
        assert_eq!(fine(8, 4), None);
        assert_eq!(fine(4, 2), None);
    }

    #[test]
    fn what_is_no_picture_is_left_out() {
        assert!(load("a", [16, 16], &mut |_| None).is_none());
        assert!(load("a", [16, 16], &mut |_| Some(vec![1, 2, 3])).is_none());
    }
}
