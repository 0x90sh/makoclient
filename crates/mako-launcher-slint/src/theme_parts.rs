//! The per-part looks of a `.makotheme` launcher section (`launcher.components`, `launcher.effects`,
//! `launcher.font_family`): read off the main thread, handed to the window as finished values and pictures. A part
//! the theme does not style keeps the launcher's default look (`ThemeParts` in `ui/theme.slint`).

use mako_mods::{FONT_FAMILIES, LauncherEffects, LauncherPart, LauncherParts, LauncherTheme};
use slint::{Color, ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer};

use crate::ui::{AppWindow, Theme, ThemeParts};

type Pixels = SharedPixelBuffer<Rgba8Pixel>;

/// The pictures are decoded by the caller (`theme_art`), which knows the theme's files.
#[derive(Clone, Default)]
pub struct Parts {
    parts: LauncherParts,
    effects: LauncherEffects,
    font: Option<&'static str>,
    top_bar: Option<Pixels>,
    sidebar: Option<Pixels>,
    play: Option<Pixels>,
    /// The text colour, for the card border's default.
    text: Option<u32>,
}

impl Parts {
    pub fn new(
        launcher: &LauncherTheme,
        mut picture: impl FnMut(&LauncherPart) -> Option<Pixels>,
    ) -> Self {
        Self {
            parts: launcher.parts.clone(),
            effects: launcher.effects,
            font: launcher.font_family.as_deref().and_then(|name| {
                FONT_FAMILIES
                    .iter()
                    .copied()
                    .find(|known| known.eq_ignore_ascii_case(name))
            }),
            top_bar: picture(&launcher.parts.top_bar),
            sidebar: picture(&launcher.parts.sidebar),
            play: picture(&launcher.parts.play_button),
            text: launcher.palette.text,
        }
    }
}

fn solid(rgb: u32) -> Color {
    Color::from_rgb_u8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

fn with_opacity(rgb: u32, opacity: Option<f32>) -> Color {
    let alpha = (opacity.unwrap_or(1.0).clamp(0.0, 1.0) * 255.0).round() as u8;
    Color::from_argb_u8(alpha, (rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

/// The window colour a part's colour is blended over, when no picture decides.
const BEHIND: u32 = 0x111317;

/// Which text a part's own colour needs: 0 leaves it to the picture or the normal look, 1 light, 2 dark, whichever
/// has more contrast with the colour (blended over the window colour). A mostly clear colour (under half
/// opaque) leaves the picture behind it to decide.
fn ink_for(bg: Option<u32>, opacity: Option<f32>) -> i32 {
    let Some(bg) = bg else { return 0 };
    let alpha = opacity.unwrap_or(1.0).clamp(0.0, 1.0);
    if alpha < 0.5 {
        return 0;
    }
    let mix = |shift: u32| {
        let over = f32::from((BEHIND >> shift) as u8);
        let on = f32::from((bg >> shift) as u8);
        (on * alpha + over * (1.0 - alpha)).round() as u32
    };
    let blended = mix(16) << 16 | mix(8) << 8 | mix(0);
    let lum = crate::contrast::luminance_of(blended);
    let light = crate::contrast::contrast(
        lum,
        crate::contrast::luminance_of(crate::contrast::LIGHT_MUTED),
    );
    let dark = crate::contrast::contrast(lum, crate::contrast::luminance_of(0x343e4d));
    if dark > light { 2 } else { 1 }
}

fn image(pixels: &Option<Pixels>, to_image: &mut dyn FnMut(Pixels) -> Image) -> (bool, Image) {
    match pixels {
        Some(pixels) => (true, to_image(pixels.clone())),
        None => (false, Image::default()),
    }
}

/// Puts the parts on the window, or the default look for `None`. Main thread only.
pub fn apply(app: &AppWindow, parts: &Parts, to_image: &mut dyn FnMut(Pixels) -> Image) {
    let global = app.global::<ThemeParts>();
    let button = &parts.parts.button;
    global.set_has_button(button.bg.is_some());
    global.set_button_custom(solid(button.bg.unwrap_or(0)));
    global.set_has_button_hover(button.hover.is_some());
    global.set_button_hover_custom(solid(button.hover.unwrap_or(0)));
    global.set_has_button_pressed(button.pressed.is_some());
    global.set_button_pressed_custom(solid(button.pressed.unwrap_or(0)));
    global.set_has_button_text(button.text.is_some());
    global.set_button_text_custom(solid(button.text.unwrap_or(0)));
    global.set_has_button_border(button.border.is_some());
    global.set_button_border_custom(solid(button.border.unwrap_or(0)));
    global.set_has_button_radius(button.radius.is_some());
    global.set_button_radius_custom(button.radius.unwrap_or(0.0));

    let input = &parts.parts.input;
    global.set_has_input_bg(input.bg.is_some());
    global.set_input_bg_custom(solid(input.bg.unwrap_or(0)));
    global.set_has_input_border(input.border.is_some());
    global.set_input_border_custom(solid(input.border.unwrap_or(0)));
    global.set_has_input_text(input.text.is_some());
    global.set_input_text_custom(solid(input.text.unwrap_or(0)));

    let top = &parts.parts.top_bar;
    global.set_has_top_bar_bg(top.bg.is_some());
    global.set_top_bar_bg(with_opacity(top.bg.unwrap_or(0), top.opacity));
    global.set_top_bar_ink(ink_for(top.bg, top.opacity));
    let (has, picture) = image(&parts.top_bar, to_image);
    global.set_has_top_bar_image(has);
    global.set_top_bar_image(picture);
    let side = &parts.parts.sidebar;
    global.set_has_sidebar_bg(side.bg.is_some());
    global.set_sidebar_bg(with_opacity(side.bg.unwrap_or(0), side.opacity));
    global.set_sidebar_ink(ink_for(side.bg, side.opacity));
    let (has, picture) = image(&parts.sidebar, to_image);
    global.set_has_sidebar_image(has);
    global.set_sidebar_image(picture);
    let (has, picture) = image(&parts.play, to_image);
    global.set_has_play_image(has);
    global.set_play_image(picture);

    global.set_vignette(parts.effects.vignette.unwrap_or(0.0));
    global.set_pan(parts.effects.pan.unwrap_or(0.0));

    let theme = app.global::<Theme>();
    theme.set_font(parts.font.unwrap_or("Poppins").into());
    // Card borders: the theme's colour, else the text colour at 7 % (what the launcher always drew).
    theme.set_edge(match parts.parts.card.border {
        Some(border) => solid(border),
        None => with_opacity(parts.text.unwrap_or(0xeef4fa), Some(18.5 / 255.0)),
    });
}

/// `--screenshot --page play --state themed-parts`: a drawn background with a vignette, a tinted top bar and
/// the theme's own button colours.
pub fn fixture(app: &AppWindow) {
    use mako_mods::{LauncherButton, LauncherPalette};
    let launcher = LauncherTheme {
        palette: LauncherPalette {
            text: Some(0xfff0f5),
            ..LauncherPalette::default()
        },
        parts: LauncherParts {
            top_bar: LauncherPart {
                bg: Some(0x3a1c4a),
                opacity: Some(0.85),
                ..LauncherPart::default()
            },
            card: LauncherPart {
                border: Some(0xf2a7c3),
                ..LauncherPart::default()
            },
            button: LauncherButton {
                bg: Some(0xe0508a),
                hover: Some(0xf06a9f),
                pressed: Some(0xb03a6a),
                text: Some(0xffffff),
                border: Some(0xffd6e6),
                radius: Some(2.0),
            },
            ..LauncherParts::default()
        },
        effects: LauncherEffects {
            vignette: Some(0.8),
            pan: Some(0.5),
        },
        font_family: Some("Tektur".into()),
        ..LauncherTheme::default()
    };
    apply(
        app,
        &Parts::new(&launcher, |_| None),
        &mut Image::from_rgba8,
    );
    let sky = image::RgbaImage::from_fn(640, 360, |_, y| {
        let t = u8::try_from(y * 150 / 360).unwrap_or(0);
        image::Rgba([250 - t / 3, 170 - t / 2, 120 + t / 2, 255])
    });
    let mut pixels = Pixels::new(sky.width(), sky.height());
    pixels.make_mut_bytes().copy_from_slice(sky.as_raw());
    let art = app.global::<crate::ui::ThemeArt>();
    art.set_background(Image::from_rgba8(pixels));
    art.set_has_background(true);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_theme_without_parts_has_none() {
        let parts = Parts::new(&LauncherTheme::default(), |_| None);
        assert!(parts.parts.is_empty());
        assert!(parts.font.is_none());
        assert!(parts.top_bar.is_none());
    }

    #[test]
    fn the_font_is_one_of_the_built_in_ones() {
        let theme = LauncherTheme {
            font_family: Some("tektur".into()),
            ..LauncherTheme::default()
        };
        assert_eq!(Parts::new(&theme, |_| None).font, Some("Tektur"));
        let unknown = LauncherTheme {
            font_family: Some("Comic Sans".into()),
            ..LauncherTheme::default()
        };
        assert_eq!(Parts::new(&unknown, |_| None).font, None);
    }

    #[test]
    fn a_part_colour_picks_the_text_that_reads_on_it() {
        assert_eq!(ink_for(None, None), 0);
        assert_eq!(ink_for(Some(0xf5f0e8), None), 2);
        assert_eq!(ink_for(Some(0x101820), None), 1);
        // Mostly clear: the picture behind decides.
        assert_eq!(ink_for(Some(0xf5f0e8), Some(0.3)), 0);
        // A light colour at 60 % over the dark window is mid grey: still decided by contrast, never 0.
        assert_ne!(ink_for(Some(0xf5f0e8), Some(0.6)), 0);
    }

    #[test]
    fn opacity_goes_into_the_alpha() {
        assert_eq!(with_opacity(0x102030, Some(0.0)).alpha(), 0);
        assert_eq!(with_opacity(0x102030, None).alpha(), 255);
    }
}
