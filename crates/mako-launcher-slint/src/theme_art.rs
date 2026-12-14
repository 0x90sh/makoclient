//! The pictures of a `.makotheme` launcher section: decoded once on a worker thread, handed to the window as
//! finished images. Nothing reads the disk while the window draws.

use std::io::Cursor;
use std::path::{Path, PathBuf};

use mako_mods::{ArtSide, BackgroundFit, BackgroundKind, ThemeBundle};
use slint::{ComponentHandle, Rgba8Pixel, SharedPixelBuffer};

use crate::ui::{AppWindow, ThemeArt};

/// The theme the launcher shows: `launcher.makotheme` in the config folder, or the file `MAKO_LAUNCHER_THEME` names.
pub const FILE_NAME: &str = "launcher.makotheme";
const ENV: &str = "MAKO_LAUNCHER_THEME";
/// Backgrounds are scaled down to a 4K screen, art to this many pixels on the long side.
const MAX_BACKGROUND: (u32, u32) = (3840, 2160);
const MAX_ART: u32 = 2048;
/// A small file can unpack to a huge picture: refuse before allocating.
const MAX_DECODE_BYTES: u64 = 256 * 1024 * 1024;

type Pixels = SharedPixelBuffer<Rgba8Pixel>;

struct Loaded {
    background: Option<Pixels>,
    contain: bool,
    dim: Option<f32>,
    art: Option<(Pixels, bool, f32, f32)>,
}

pub fn attach(app: &AppWindow, config_dir: &Path) {
    let path = std::env::var_os(ENV)
        .map(PathBuf::from)
        .unwrap_or_else(|| config_dir.join(FILE_NAME));
    if !path.is_file() {
        return;
    }
    let handle = app.as_weak();
    std::thread::spawn(move || {
        let Some(loaded) = load(&path) else {
            return;
        };
        let _ = handle.upgrade_in_event_loop(move |app| apply(&app, loaded));
    });
}

fn apply(app: &AppWindow, loaded: Loaded) {
    let art = app.global::<ThemeArt>();
    if let Some(background) = loaded.background {
        art.set_background(slint::Image::from_rgba8(background));
        art.set_background_contain(loaded.contain);
        if let Some(dim) = loaded.dim {
            art.set_dim(dim);
        }
        art.set_has_background(true);
    }
    if let Some((pixels, left, scale, opacity)) = loaded.art {
        art.set_art(slint::Image::from_rgba8(pixels));
        art.set_art_left(left);
        art.set_art_scale(scale);
        art.set_art_opacity(opacity);
        art.set_has_art(true);
    }
}

fn load(path: &Path) -> Option<Loaded> {
    let bundle = ThemeBundle::load_file(path).ok()?;
    let launcher = bundle.theme().launcher()?;
    let background = launcher.background.as_ref().and_then(|background| {
        // The video is not played yet (a later step): only a still image is drawn.
        (background.kind == BackgroundKind::Image).then_some(())?;
        let bytes = bundle.asset(background.file.as_deref()?).ok()?;
        decode(&bytes, MAX_BACKGROUND.0, MAX_BACKGROUND.1)
    });
    let art = launcher.art.as_ref().and_then(|art| {
        let bytes = bundle.asset(&art.file).ok()?;
        let pixels = decode(&bytes, MAX_ART, MAX_ART)?;
        Some((pixels, art.side == ArtSide::Left, art.scale, art.opacity))
    });
    Some(Loaded {
        background,
        contain: launcher.fit == Some(BackgroundFit::Contain),
        dim: launcher.dim,
        art,
    })
}

fn decode(bytes: &[u8], max_width: u32, max_height: u32) -> Option<Pixels> {
    let mut reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::no_limits();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(MAX_DECODE_BYTES);
    reader.limits(limits);
    let picture = reader.decode().ok()?;
    let picture = if picture.width() > max_width || picture.height() > max_height {
        picture.thumbnail(max_width, max_height)
    } else {
        picture
    };
    let rgba = picture.to_rgba8();
    let mut pixels = Pixels::new(rgba.width(), rgba.height());
    pixels.make_mut_bytes().copy_from_slice(rgba.as_raw());
    Some(pixels)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut out = Vec::new();
        image::DynamicImage::new_rgba8(width, height)
            .write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png)
            .unwrap();
        out
    }

    #[test]
    fn a_big_picture_is_scaled_down_and_garbage_is_refused() {
        let pixels = decode(&png(400, 200), 100, 100).unwrap();
        assert_eq!((pixels.width(), pixels.height()), (100, 50));
        assert!(decode(b"not a picture", 100, 100).is_none());
    }
}
