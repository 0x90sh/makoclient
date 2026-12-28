//! The picture of a world in the world list: `icon.png` in the world's folder.

use std::path::Path;

use anyhow::{Context, Result, bail};
use mako_assets::Image;

pub const FILE: &str = "icon.png";
pub const SIZE: u32 = 64;
const MAX_FILE_BYTES: u64 = 256 * 1024;
/// The real client takes the picture when more sections than this are drawn: with 10 there was none, the
/// 11th brought it. A world that has one keeps it, and one deleted meanwhile does not come back (runs
/// 52362416442 and 52362421594).
pub const SECTIONS: u32 = 10;

/// The cubic of Mitchell and Netravali with B = C = 1/3. Of six well-known filters it is the one
/// that gives the edges in the real picture (run 52359923491): an edge at 218 of 480 pixels covers
/// 0.086, 0.841 and 1.009 of the rows 28 to 30, the filter 0.087, 0.842 and 1.010.
fn weight(distance: f32) -> f32 {
    let t = distance.abs();
    if t < 1.0 {
        (7.0 * t * t * t - 12.0 * t * t + 16.0 / 3.0) / 6.0
    } else if t < 2.0 {
        (-7.0 / 3.0 * t * t * t + 12.0 * t * t - 20.0 * t + 32.0 / 3.0) / 6.0
    } else {
        0.0
    }
}

/// For every pixel of the picture the pixels of a `length` long side it is made of.
fn shares(length: u32) -> Vec<(u32, Vec<f32>)> {
    let step = length as f32 / SIZE as f32;
    let wide = step.max(1.0);
    (0..SIZE)
        .map(|pixel| {
            let middle = (pixel as f32 + 0.5) * step;
            let first = (middle - 2.0 * wide).floor().max(0.0) as u32;
            let last = ((middle + 2.0 * wide).ceil() as u32).min(length);
            let mut parts: Vec<f32> = (first..last)
                .map(|at| weight((at as f32 + 0.5 - middle) / wide))
                .collect();
            let sum: f32 = parts.iter().sum();
            for part in &mut parts {
                *part /= sum;
            }
            (first, parts)
        })
        .collect()
}

/// The middle square of the view, 64 pixels wide.
pub fn from_view(view: &Image) -> Option<Image> {
    let (w, h) = (view.width as usize, view.height as usize);
    let edge = w.min(h);
    if edge == 0 || view.rgba.len() != w * h * 4 {
        return None;
    }
    let (left, top) = ((w - edge) / 2, (h - edge) / 2);
    let shares = shares(edge as u32);
    let size = SIZE as usize;
    let mut rows = vec![[0.0f32; 3]; size * edge];
    for (y, row) in rows.chunks_mut(size).enumerate() {
        let start = ((top + y) * w + left) * 4;
        let line = view.rgba[start..start + edge * 4].as_chunks::<4>().0;
        for (out, (first, parts)) in row.iter_mut().zip(&shares) {
            for (pixel, part) in line[*first as usize..].iter().zip(parts) {
                for (sum, value) in out.iter_mut().zip(pixel) {
                    *sum += f32::from(*value) * part;
                }
            }
        }
    }
    let mut rgba = Vec::with_capacity(size * size * 4);
    for (first, parts) in &shares {
        for x in 0..size {
            let mut sum = [0.0f32; 3];
            for (y, part) in parts.iter().enumerate() {
                for (sum, value) in sum.iter_mut().zip(rows[(*first as usize + y) * size + x]) {
                    *sum += value * part;
                }
            }
            rgba.extend(sum.map(|value| (value + 0.5) as u8));
            rgba.push(255);
        }
    }
    Some(Image {
        width: SIZE,
        height: SIZE,
        rgba,
    })
}

pub fn save(world: &Path, view: &Image) -> Result<()> {
    let Some(icon) = from_view(view) else {
        bail!("the view has an invalid size");
    };
    let bytes = mako_assets::encode_png(&icon).context("cannot encode the world's picture")?;
    let path = world.join(FILE);
    std::fs::write(&path, bytes).with_context(|| format!("cannot write {}", path.display()))
}

pub fn load(world: &Path) -> Option<Image> {
    let path = world.join(FILE);
    if std::fs::metadata(&path).ok()?.len() > MAX_FILE_BYTES {
        return None;
    }
    let image = mako_assets::decode_png(&std::fs::read(&path).ok()?).ok()?;
    (image.width == SIZE && image.height == SIZE).then_some(image)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(width: u32, height: u32, color: impl Fn(u32, u32) -> [u8; 3]) -> Image {
        let pixels = (0..height).flat_map(|y| (0..width).map(move |x| (x, y)));
        Image {
            width,
            height,
            rgba: pixels
                .flat_map(|(x, y)| {
                    let [r, g, b] = color(x, y);
                    [r, g, b, 7]
                })
                .collect(),
        }
    }

    /// The edges of run 52359923491, whose window was 854 x 480: a yellow block from row 218 to
    /// row 266 before the sky, and the horizon at 305.
    #[test]
    fn edges_look_like_in_the_real_picture() {
        let (sky, block, ground) = ([184, 210, 255], [190, 140, 22], [119, 120, 120]);
        let icon = from_view(&view(854, 480, |x, y| match y {
            218..266 if x < 400 => block,
            0..305 => sky,
            _ => ground,
        }))
        .unwrap();
        let blue = |x: u32, y: u32| i32::from(icon.rgba[((y * SIZE + x) * 4 + 2) as usize]);
        for (row, real) in [
            (28, 235),
            (29, 59),
            (30, 20),
            (31, 22),
            (34, 20),
            (35, 146),
            (36, 255),
        ] {
            assert!(
                (blue(13, row) - real).abs() <= 1,
                "row {row}: {}",
                blue(13, row)
            );
        }
        assert!((blue(30, 40) - 207).abs() <= 1, "{}", blue(30, 40));
        assert!(
            icon.rgba
                .as_chunks::<4>()
                .0
                .iter()
                .all(|pixel| pixel[3] == 255)
        );
    }

    #[test]
    fn the_picture_is_the_middle_of_the_view() {
        let sides = |x: u32| {
            if (100..200).contains(&x) {
                [9, 80, 40]
            } else {
                [255; 3]
            }
        };
        for icon in [
            from_view(&view(300, 100, |x, _| sides(x))).unwrap(),
            from_view(&view(100, 300, |_, y| sides(y))).unwrap(),
        ] {
            assert!((icon.rgba.as_chunks::<4>().0.iter()).all(|pixel| *pixel == [9, 80, 40, 255]));
        }
        assert!(from_view(&view(0, 5, |_, _| [0; 3])).is_none());
        assert!(from_view(&view(3, 5, |_, _| [1; 3])).is_some());
        let short = Image {
            width: 4,
            height: 4,
            rgba: vec![0; 3],
        };
        assert!(from_view(&short).is_none());
    }

    #[test]
    fn a_picture_comes_back_from_its_folder_and_a_broken_one_does_not() {
        let dir = tempfile::tempdir().unwrap();
        assert!(load(dir.path()).is_none());
        save(dir.path(), &view(120, 90, |_, _| [1, 2, 3])).unwrap();
        assert_eq!(load(dir.path()).unwrap().rgba[..4], [1, 2, 3, 255]);
        std::fs::write(dir.path().join(FILE), b"no picture").unwrap();
        assert!(load(dir.path()).is_none());
    }
}
