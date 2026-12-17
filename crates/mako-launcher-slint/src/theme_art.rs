//! The pictures of a `.makotheme` launcher section: decoded once on a worker thread, handed to the window as
//! finished images. Nothing reads the disk while the window draws.

use std::io::Cursor;
use std::path::Path;
use std::sync::Arc;

use mako_mods::{ArtSide, BackgroundFit, BackgroundKind, ThemeBundle};
use slint::{ComponentHandle, Rgba8Pixel, SharedPixelBuffer};

use crate::appearance::Look;
use crate::contrast;
use crate::theme_particles::{self, Particles};
use crate::theme_parts::{self, Parts};
use crate::ui::{AppWindow, ThemeArt};
use crate::ui_sound::ThemeSounds;

/// The old place of the launcher theme: `launcher.makotheme` in the config folder. It still shows in the picker.
pub const FILE_NAME: &str = "launcher.makotheme";
/// Backgrounds are scaled down to a 4K screen, art to this many pixels on the long side.
const MAX_BACKGROUND: (u32, u32) = (3840, 2160);
const MAX_ART: u32 = 2048;
/// Each of several figures: smaller, so eight of them stay within a sensible amount of memory.
const MAX_FIGURE: u32 = 1536;
const MAX_LOGO: u32 = 512;
/// A picture for the top bar, the side menu or the Play button.
const MAX_PART: u32 = 1920;
/// The picture on a theme's card in the picker: twice the card size for sharp HiDPI screens.
const THUMB: (u32, u32) = (384, 216);
/// A small file can unpack to a huge picture: refuse before allocating.
const MAX_DECODE_BYTES: u64 = 256 * 1024 * 1024;

/// How much the picture is darkened when the theme does not say (`ThemeArt.dim`). None: the text picks its colour
/// from the picture and a scrim is added only where that is not enough (`contrast.rs`), so a bright picture
/// stays bright instead of turning grey.
const DEFAULT_DIM: f32 = 0.0;

type Pixels = SharedPixelBuffer<Rgba8Pixel>;

/// A theme read off the main thread: its look and its finished pictures. `Default` is the default look.
#[derive(Default)]
pub struct Loaded {
    pub look: Look,
    background: Option<Pixels>,
    contain: bool,
    dim: Option<f32>,
    art: Option<(Pixels, bool, f32, f32)>,
    /// Freely placed figures: picture (mirrored when flipped), x, y, height and opacity.
    figures: Vec<(Pixels, f32, f32, f32, f32)>,
    pub sounds: Option<ThemeSounds>,
    logo: Option<Pixels>,
    particles: Option<Particles>,
    /// Per-part colours, pictures, effects and the font.
    parts: Parts,
    /// A colour or video background: the Play page shows the window colour, not the reef scene.
    plain: bool,
    video: bool,
    /// The background picture as luminance values, for the text colours over it (`contrast.rs`).
    grid: Option<contrast::Grid>,
    /// The theme's own colour for text over the picture.
    picture_text: Option<u32>,
}

/// Puts the pictures on the window and clears the ones a previous theme left. Main thread only.
pub fn apply(app: &AppWindow, loaded: Loaded) {
    let art = app.global::<ThemeArt>();
    art.set_plain_background(loaded.plain);
    art.set_has_video(loaded.video);
    match loaded.logo {
        Some(logo) => {
            art.set_logo(slint::Image::from_rgba8(logo));
            art.set_has_logo(true);
        }
        None => {
            art.set_has_logo(false);
            art.set_logo(slint::Image::default());
        }
    }
    theme_particles::apply(app, loaded.particles);
    theme_parts::apply(app, &loaded.parts);
    contrast::show(app, loaded.grid, loaded.picture_text);
    match loaded.background {
        Some(background) => {
            art.set_background(slint::Image::from_rgba8(background));
            art.set_background_contain(loaded.contain);
            art.set_dim(loaded.dim.unwrap_or(DEFAULT_DIM));
            art.set_has_background(true);
        }
        None => {
            art.set_has_background(false);
            art.set_background(slint::Image::default());
        }
    }
    match loaded.art {
        Some((pixels, left, scale, opacity)) => {
            art.set_art(slint::Image::from_rgba8(pixels));
            art.set_art_left(left);
            art.set_art_scale(scale);
            art.set_art_opacity(opacity);
            art.set_has_art(true);
        }
        None => {
            art.set_has_art(false);
            art.set_art(slint::Image::default());
        }
    }
    let figures: Vec<crate::ui::Figure> = loaded
        .figures
        .into_iter()
        .map(|(pixels, x, y, height, opacity)| crate::ui::Figure {
            image: slint::Image::from_rgba8(pixels),
            x,
            y,
            height,
            opacity,
        })
        .collect();
    art.set_figures(slint::ModelRc::new(slint::VecModel::from(figures)));
}

/// A soft copy of a picture for the theme's blur effect (`launcher.blur`, 0 to 32). It is worked out once, on
/// the worker thread, on a copy at a quarter of the size (the window scales it back up, which only adds to the
/// softness), so a 4K picture takes well under a second.
fn blurred(pixels: &Pixels, strength: f32) -> Pixels {
    const SHRINK: u32 = 4;
    let (width, height) = (pixels.width(), pixels.height());
    let Some(source) = image::RgbaImage::from_raw(width, height, pixels.as_bytes().to_vec()) else {
        return pixels.clone();
    };
    let small =
        image::imageops::thumbnail(&source, (width / SHRINK).max(1), (height / SHRINK).max(1));
    let soft = image::imageops::blur(&small, (strength / SHRINK as f32).max(0.5));
    let mut out = Pixels::new(soft.width(), soft.height());
    out.make_mut_bytes().copy_from_slice(soft.as_raw());
    out
}

/// Mirrors a picture left to right, in place.
fn mirror(pixels: &mut Pixels) {
    let width = pixels.width() as usize;
    for row in pixels.make_mut_slice().chunks_exact_mut(width.max(1)) {
        row.reverse();
    }
}

pub fn load(path: &Path) -> Option<Loaded> {
    from_bundle(&ThemeBundle::load_file(path).ok()?)
}

/// The look and pictures of a theme that is already read, for example the one the theme editor builds.
pub fn from_bundle(bundle: &ThemeBundle) -> Option<Loaded> {
    let launcher = bundle.theme().launcher()?;
    let background = launcher.background.as_ref().and_then(|background| {
        // A video only plays in the game; the launcher shows the theme's colours instead.
        (background.kind == BackgroundKind::Image).then_some(())?;
        let bytes = bundle.asset(background.file.as_deref()?).ok()?;
        let pixels = decode(&bytes, MAX_BACKGROUND.0, MAX_BACKGROUND.1)?;
        Some(match launcher.blur {
            Some(blur) if blur > 0.0 => blurred(&pixels, blur),
            _ => pixels,
        })
    });
    // Placed figures replace the single `art`, which a theme keeps only for older launchers.
    let figures: Vec<_> = launcher
        .figures
        .iter()
        .filter_map(|figure| {
            let bytes = bundle.asset(&figure.file).ok()?;
            let mut pixels = decode(&bytes, MAX_FIGURE, MAX_FIGURE)?;
            if figure.flip {
                mirror(&mut pixels);
            }
            Some((pixels, figure.x, figure.y, figure.height, figure.opacity))
        })
        .collect();
    let art = launcher
        .art
        .as_ref()
        .filter(|_| launcher.figures.is_empty())
        .and_then(|art| {
            let bytes = bundle.asset(&art.file).ok()?;
            let pixels = decode(&bytes, MAX_ART, MAX_ART)?;
            Some((pixels, art.side == ArtSide::Left, art.scale, art.opacity))
        });
    let sound = |name: &Option<String>| {
        let bytes = bundle.asset(name.as_deref()?).ok()?;
        mako_audio::decode_any(&bytes).ok().map(Arc::new)
    };
    let sounds = ThemeSounds {
        click: sound(&launcher.sounds.click),
        hover: sound(&launcher.sounds.hover),
        launch: sound(&launcher.sounds.launch),
    };
    let logo = launcher
        .logo
        .as_deref()
        .and_then(|file| bundle.asset(file).ok())
        .and_then(|bytes| decode(&bytes, MAX_LOGO, MAX_LOGO));
    let kind = launcher
        .background
        .as_ref()
        .map(|background| background.kind);
    let look = Look::from_theme(launcher);
    let contain = launcher.fit == Some(BackgroundFit::Contain);
    let grid = background.as_ref().and_then(|pixels| {
        contrast::grid(
            pixels,
            launcher.dim.unwrap_or(DEFAULT_DIM),
            look.bg,
            contain,
        )
    });
    Some(Loaded {
        sounds: Some(sounds),
        look,
        grid,
        picture_text: launcher.palette.picture_text,
        logo,
        particles: launcher.particles.as_ref().and_then(theme_particles::build),
        parts: Parts::new(launcher, |part| {
            let bytes = bundle.asset(part.image.as_deref()?).ok()?;
            decode(&bytes, MAX_PART, MAX_PART)
        }),
        plain: matches!(kind, Some(BackgroundKind::Color | BackgroundKind::Video)),
        video: kind == Some(BackgroundKind::Video),
        background,
        contain,
        dim: launcher.dim,
        art,
        figures,
    })
}

/// The theme's background picture, small, for its card in the picker. None for a colour or video background.
pub fn thumbnail(bundle: &ThemeBundle) -> Option<Pixels> {
    let background = bundle.theme().launcher()?.background.as_ref()?;
    (background.kind == BackgroundKind::Image).then_some(())?;
    let bytes = bundle.asset(background.file.as_deref()?).ok()?;
    decode(&bytes, THUMB.0, THUMB.1)
}

/// A background picture for the Theme Studio's framing step, small enough to draw quickly.
pub fn frame_pixels(bytes: &[u8]) -> Option<Pixels> {
    decode(bytes, 1600, 1000)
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

    #[test]
    fn mirroring_reverses_each_row() {
        let mut pixels = Pixels::new(3, 2);
        for (i, pixel) in pixels.make_mut_slice().iter_mut().enumerate() {
            pixel.r = u8::try_from(i).unwrap();
        }
        mirror(&mut pixels);
        let reds: Vec<u8> = pixels.as_slice().iter().map(|pixel| pixel.r).collect();
        assert_eq!(reds, [2, 1, 0, 5, 4, 3]);
    }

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
