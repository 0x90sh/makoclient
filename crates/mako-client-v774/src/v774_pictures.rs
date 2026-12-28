//! Pictures of the interface from the game or a resource pack, in whatever size the pack has them.

use mako_assets::{Image, PackPicture, VersionJar};
use mako_render::{Motion, Picture, Scaling};
use serde_json::Value;

/// Sprites of the interface: they can be animated and say themselves how they fill a place.
pub const SPRITES: &str = "assets/minecraft/textures/gui/sprites/";

fn read(jar: &mut VersionJar, path: &str) -> Option<PackPicture> {
    match jar.read_picture(path) {
        Ok(picture) => Some(picture),
        Err(error) => {
            log::warn!("cannot read the picture {path}: {error}");
            None
        }
    }
}

/// What the game shows for a picture it cannot use.
pub fn missing() -> Image {
    let size = 16;
    let rgba = (0..size * size)
        .flat_map(|i| {
            let magenta = (i % size < size / 2) != (i / size < size / 2);
            if magenta {
                [0xf8, 0, 0xf8, 0xff]
            } else {
                [0, 0, 0, 0xff]
            }
        })
        .collect();
    Image {
        width: size,
        height: size,
        rgba,
    }
}

/// The sprite at `path` for a place on the GUI sheet.
pub fn sprite(jar: &mut VersionJar, path: &str, place: [u32; 4]) -> Option<Picture> {
    let PackPicture { image, meta, .. } = read(jar, path)?;
    let meta = meta.and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok());
    let meta = meta.unwrap_or_default();
    let scaling = scaling(&meta["gui"]["scaling"]);
    if let Scaling::NineSlice {
        width,
        height,
        border: [left, top, right, bottom],
        ..
    } = scaling
        && (left + right >= width || top + bottom >= height)
    {
        // Seen on a slider's handle of 8 pixels with borders of 6 and 4, and on the locator bar of
        // 5 with 2 and 3 (runs 52212135877 and 52213793811).
        log::warn!("the borders of {path} leave nothing between them");
        return Some(Picture::new(place, missing()));
    }
    let motion = match meta.get("animation") {
        Some(animation) => Some(motion(&image, animation)?),
        None => None,
    };
    let first = motion.as_ref().and_then(|motion| {
        let &(frame, _) = motion.order.first()?;
        motion.frames.get(frame).cloned()
    });
    Some(Picture {
        scaling,
        motion: motion.filter(|motion| motion.order.len() > 1),
        ..Picture::new(place, first.unwrap_or(image))
    })
}

/// The most pixels a picture keeps across and down for one of the interface: with the largest GUI
/// scale of a 4K screen no more can be seen.
const FINEST: u32 = 8;
/// So many pixels, 64 MiB, are kept of the pictures that are loaded together.
const MOST_PIXELS: usize = 1 << 24;

/// Adds a picture to those that were loaded before it, not finer than it can be seen. A pack may
/// have hundreds of them, each of 64 MiB: when they take too much together all get coarser.
pub fn keep(pictures: &mut Vec<Picture>, mut picture: Picture) {
    while picture.is_finer_than(FINEST) {
        picture.halve();
    }
    pictures.push(picture);
    while pictures.iter().map(Picture::pixels).sum::<usize>() > MOST_PIXELS {
        let mut finer = pictures
            .iter_mut()
            .filter(|picture| picture.is_finer_than(1))
            .peekable();
        if finer.peek().is_none() {
            // Then it is the number of their frames.
            pictures
                .iter_mut()
                .for_each(|picture| picture.motion = None);
            return;
        }
        finer.for_each(Picture::halve);
    }
}

/// The part of the picture at `path` that starts top left and covers `place` in the game's own
/// size: the screens of containers use only a part of their pictures.
pub fn part(jar: &mut VersionJar, path: &str, place: [u32; 4]) -> Option<Picture> {
    let PackPicture {
        image, own_size, ..
    } = read(jar, path)?;
    let [_, _, w, h] = place;
    if own_size.0 < w || own_size.1 < h {
        log::warn!("the picture {path} is smaller than its place");
        return None;
    }
    let across = image.width as f32 / own_size.0 as f32;
    let down = image.height as f32 / own_size.1 as f32;
    let span = [w as f32 * across, h as f32 * down];
    let image = cut(&image, span.map(|v| v.ceil() as u32))?;
    Some(Picture {
        span,
        ..Picture::new(place, image)
    })
}

/// The top left `width` by `height` pixels.
fn cut(image: &Image, [width, height]: [u32; 2]) -> Option<Image> {
    let (width, height) = (width.min(image.width), height.min(image.height));
    if width == 0 || height == 0 {
        return None;
    }
    if (width, height) == (image.width, image.height) {
        return Some(image.clone());
    }
    let rows = image.rgba.chunks_exact(image.width as usize * 4);
    let rgba = rows
        .take(height as usize)
        .flat_map(|row| &row[..width as usize * 4])
        .copied()
        .collect();
    Some(Image {
        width,
        height,
        rgba,
    })
}

/// More frames or steps than this are left out.
const MAX_FRAMES: usize = 256;

/// The frames of an animated sprite, only those that are shown, and their order.
fn motion(image: &Image, animation: &Value) -> Option<Motion> {
    let given = |key: &str| {
        let size = animation.get(key)?.as_u64()?;
        u32::try_from(size).ok().filter(|&size| size > 0)
    };
    // Without a size a frame is a square.
    let square = image.width.min(image.height);
    let (width, height) = match (given("width"), given("height")) {
        (None, None) => (square, square),
        (width, height) => (width.unwrap_or(image.width), height.unwrap_or(image.height)),
    };
    let (columns, rows) = (image.width / width, image.height / height);
    let count = u64::from(columns) * u64::from(rows);
    let ticks = |time: Option<&Value>| Some(time?.as_u64()?.clamp(1, 100_000) as u32);
    let usual = ticks(animation.get("frametime")).unwrap_or(1);
    let steps: Vec<(u64, u32)> = match animation.get("frames").and_then(Value::as_array) {
        Some(frames) => frames
            .iter()
            .filter_map(|frame| match frame.as_u64() {
                Some(index) => Some((index, usual)),
                None => {
                    let time = ticks(frame.get("time")).unwrap_or(usual);
                    Some((frame.get("index")?.as_u64()?, time))
                }
            })
            .filter(|&(index, _)| index < count)
            .take(MAX_FRAMES)
            .collect(),
        None => (0..count.min(MAX_FRAMES as u64))
            .map(|index| (index, usual))
            .collect(),
    };
    // One step alone does not move, and then it is the first frame of the file that shows, whichever
    // the step names (`{"frames": [1]}` in runs 52212135877 and 52213793811).
    let steps = match steps[..] {
        [(_, time)] => vec![(0, time)],
        _ => steps,
    };
    let mut used: Vec<u64> = steps.iter().map(|&(index, _)| index).collect();
    used.sort_unstable();
    used.dedup();
    let order = steps
        .iter()
        .filter_map(|&(index, time)| Some((used.binary_search(&index).ok()?, time)))
        .collect();
    let frame = |index: u64| {
        let index = index as u32;
        let (left, top) = (index % columns * width, index / columns * height);
        let mut rgba = Vec::with_capacity(width as usize * height as usize * 4);
        for row in top..top + height {
            let start = (row as usize * image.width as usize + left as usize) * 4;
            rgba.extend_from_slice(&image.rgba[start..start + width as usize * 4]);
        }
        Image {
            width,
            height,
            rgba,
        }
    };
    let frames: Vec<Image> = used.into_iter().map(frame).collect();
    (!frames.is_empty()).then_some(Motion { frames, order })
}

fn scaling(json: &Value) -> Scaling {
    let size = |key: &str| {
        let size = json[key]
            .as_f64()
            .filter(|size| (1.0..=4096.0).contains(size));
        size.map(|size| size as f32)
    };
    let (Some(width), Some(height)) = (size("width"), size("height")) else {
        return Scaling::Stretch;
    };
    match json["type"].as_str() {
        Some("tile") => Scaling::Tile { width, height },
        Some("nine_slice") => {
            let border = &json["border"];
            let side = |name: &str| {
                let side = border.as_f64().or_else(|| border[name].as_f64());
                side.unwrap_or(0.0).clamp(0.0, 4096.0) as f32
            };
            let border = [side("left"), side("top"), side("right"), side("bottom")];
            Scaling::NineSlice {
                width,
                height,
                border,
                stretch_inner: json["stretch_inner"] == true,
            }
        }
        _ => Scaling::Stretch,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn image(width: u32, height: u32) -> Image {
        let pixel = |i: u32| [(i % width) as u8, (i / width) as u8, 0, 255];
        Image {
            width,
            height,
            rgba: (0..width * height).flat_map(pixel).collect(),
        }
    }

    #[test]
    fn frames_have_the_size_and_order_their_file_gives() {
        let start = |image: &Image| [image.rgba[0], image.rgba[1]];
        let strip = image(8, 24);
        let plain = motion(&strip, &json!({"frametime": 3})).unwrap();
        assert_eq!(plain.order, [(0, 3), (1, 3), (2, 3)]);
        assert_eq!(start(&plain.frames[2]), [0, 16]);
        assert_eq!((plain.frames[0].width, plain.frames[0].height), (8, 8));

        let given = json!({"height": 4, "frames": [{"index": 5, "time": 2}, 0, 5, 77]});
        let given = motion(&strip, &given).unwrap();
        assert_eq!(given.order, [(1, 2), (0, 1), (1, 1)]);
        assert_eq!(given.frames.len(), 2, "only what is shown");
        assert_eq!(start(&given.frames[1]), [0, 20]);

        let columns = json!({"width": 4, "height": 4, "frames": [3, 0]});
        let columns = motion(&strip, &columns).unwrap();
        assert_eq!(columns.order, [(1, 1), (0, 1)]);
        assert_eq!(start(&columns.frames[1]), [4, 4]);

        let alone = motion(&strip, &json!({"frames": [2]})).unwrap();
        assert_eq!((alone.order.len(), start(&alone.frames[0])), (1, [0, 0]));
        assert!(motion(&strip, &json!({"frames": [9]})).is_none());
        assert!(motion(&strip, &json!({"width": 64})).is_none());
    }

    #[test]
    fn scaling_is_read_and_nonsense_stretches() {
        let nine = json!({"type": "nine_slice", "width": 200, "height": 20, "border": 3});
        let slices = Scaling::NineSlice {
            width: 200.0,
            height: 20.0,
            border: [3.0; 4],
            stretch_inner: false,
        };
        assert_eq!(scaling(&nine), slices);
        let sides = json!({"type": "nine_slice", "width": 8, "height": 20, "stretch_inner": true,
            "border": {"left": 1, "top": 2, "right": 3, "bottom": 4}});
        let slices = Scaling::NineSlice {
            width: 8.0,
            height: 20.0,
            border: [1.0, 2.0, 3.0, 4.0],
            stretch_inner: true,
        };
        assert_eq!(scaling(&sides), slices);
        let tile = json!({"type": "tile", "width": 5, "height": 6});
        let tiles = Scaling::Tile {
            width: 5.0,
            height: 6.0,
        };
        assert_eq!(scaling(&tile), tiles);
        for json in [
            json!(null),
            json!({"type": "stretch"}),
            json!({"type": "tile", "width": 0, "height": 6}),
        ] {
            assert_eq!(scaling(&json), Scaling::Stretch);
        }
    }

    #[test]
    fn a_pack_of_huge_pictures_takes_no_more_than_its_share() {
        let place = |n: u32| [n % 16 * 64, n / 16 * 64, 64, 64];
        let mut pictures = Vec::new();
        keep(&mut pictures, Picture::new(place(0), image(2048, 1024)));
        assert_eq!(pictures[0].span, [512.0, 256.0]);
        let total = |pictures: &[Picture]| pictures.iter().map(Picture::pixels).sum::<usize>();
        for n in 1..200 {
            keep(&mut pictures, Picture::new(place(n), image(512, 512)));
            assert!(total(&pictures) <= MOST_PIXELS);
        }
        // Four times as fine as the game's own there is room for all.
        assert!(
            pictures[..50]
                .iter()
                .all(|picture| picture.span[0] == 256.0)
        );

        // So many frames that even the coarsest take too much.
        let mut moving = Vec::new();
        for n in 0..100 {
            let motion = Motion {
                frames: vec![image(64, 64); 100],
                order: (0..100).map(|frame| (frame, 1)).collect(),
            };
            let mut picture = Picture::new(place(n), image(64, 64));
            picture.motion = Some(motion);
            keep(&mut moving, picture);
            assert!(total(&moving) <= MOST_PIXELS);
        }
        assert_eq!(moving.len(), 100);
    }

    #[test]
    fn a_part_is_cut_from_the_top_left() {
        let part = cut(&image(8, 8), [3, 2]).unwrap();
        assert_eq!((part.width, part.height), (3, 2));
        assert_eq!(&part.rgba[12..16], [0, 1, 0, 255]);
        assert!(cut(&image(8, 8), [0, 2]).is_none());
        assert_eq!(cut(&image(8, 8), [9, 9]).unwrap().width, 8);
    }
}
