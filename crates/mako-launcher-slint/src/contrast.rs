//! Readable text over a theme's background picture. When a theme is shown, the picture (with the theme's dim
//! over it) is shrunk to a small grid of luminance values. When the window size changes, each text area of the
//! window (top bar, page header, side menu, main column, footer, or the whole body) looks at the grid cells under
//! it and picks light or dark text, whichever has more contrast. If even the better one is under WCAG's 4.5:1,
//! the text in that area gets a small local shade of the needed strength (`Shade` in `ui/theme.slint`), never a
//! wash over the picture. The top bar sits on dark glass (`BAR_GLASS`), which counts here. Nothing here runs per
//! frame: once per theme and once per resize.

use std::cell::RefCell;

use slint::{ComponentHandle, Rgba8Pixel, SharedPixelBuffer};

use crate::ui::{AppWindow, ThemeArt};

pub use mako_mods::picture_contrast::{
    Area, Grid, LIGHT_MUTED, MIN_CONTRAST, Pick, contrast, luminance, luminance_of,
};
#[cfg(test)]
use mako_mods::picture_contrast::{DARK_MUTED, decode, encode, veiled};

/// How dark the glass under the top bar is over a picture (black, blended in sRGB). Must match
/// `ThemeArt.bar-glass` in `ui/theme.slint`.
pub const BAR_GLASS: f32 = 0.4;

/// The picture as the shared luminance grid (`mako_mods::picture_contrast`).
pub fn grid(
    pixels: &SharedPixelBuffer<Rgba8Pixel>,
    dim: f32,
    window_colour: u32,
    contain: bool,
) -> Option<Grid> {
    Grid::from_rgba(
        pixels.width() as usize,
        pixels.height() as usize,
        pixels.as_bytes(),
        dim,
        window_colour,
        contain,
    )
}

/// The text areas of a `width` x `height` window: top bar, page header, side menu column, main column, footer,
/// and the whole body (side and main together, for pages without a side menu). They follow the layout in
/// `ui/app.slint` (bar, footer, page gutter) and `ui/pages/settings.slint` (the menu column).
pub fn areas(width: f32, height: f32) -> [Area; 6] {
    let rem = 16.0;
    let bar = 4.5 * rem;
    let footer = 3.125 * rem;
    let header = 5.5 * rem;
    let gutter = (width * 0.016 + 0.75 * rem).clamp(1.5 * rem, 4.0 * rem);
    let inline = gutter.max((width - 140.0 * rem) / 2.0);
    let side = inline + 12.5 * rem + rem;
    let body_top = bar + header;
    let body = (height - footer - body_top).max(0.0);
    [
        Area {
            x: 0.0,
            y: 0.0,
            width,
            height: bar,
        },
        // The page title and its line under it sit at the left.
        Area {
            x: inline,
            y: bar,
            width: (width - 2.0 * inline).min(40.0 * rem),
            height: header,
        },
        // The Settings menu: the menu rows from the top of the body.
        Area {
            x: 0.0,
            y: body_top,
            width: side,
            height: body.min(21.0 * rem),
        },
        Area {
            x: side,
            y: body_top,
            width: (width - side).max(0.0),
            height: body,
        },
        Area {
            x: 0.0,
            y: height - footer,
            width,
            height: footer,
        },
        Area {
            x: 0.0,
            y: body_top,
            width,
            height: body,
        },
    ]
}

/// The game's title screen in GUI units: a 1920 x 1080 window at its automatic GUI scale 4, as the Theme Studio's
/// "In game" preview shows it (`ui/game_preview.slint`).
pub const GAME_SIZE: (f32, f32) = (480.0, 270.0);

/// Where the game's title screen puts its logo and its notes, as `Menu::title_layout` and `Menu::title_inks` in
/// `crates/mako-client/src/menu.rs` work them out (account chip shown, modern buttons): the logo's area and
/// the strip at the bottom.
pub fn game_areas((width, height): (f32, f32)) -> [Area; 2] {
    const LINE_HEIGHT: f32 = 1.5;
    let top = 6.0 + 28.0 + 4.0;
    let bottom = height - 12.0 - 24.0 - 8.0;
    let room = bottom - top - (3.0 * 26.0 + 2.0 * 6.0);
    let fitted = ((room - 16.0 - 8.0) / LINE_HEIGHT).min(26.0);
    let logo_size = if fitted >= 8.0 { fitted } else { 0.0 };
    let logo = if logo_size > 0.0 {
        logo_size * LINE_HEIGHT + 16.0
    } else {
        0.0
    };
    let logo_top = top + ((room - logo) * 0.45).max(0.0);
    [
        Area {
            x: width * 0.2,
            y: logo_top,
            width: width * 0.6,
            height: (logo_size * LINE_HEIGHT).max(1.0),
        },
        Area {
            x: 0.0,
            y: height - 14.0,
            width,
            height: 14.0,
        },
    ]
}

/// The game's picks over the picture: the backing its light brand logo needs (`Shown::light_ink`) and the
/// colour of its notes (`Shown::ink`).
pub fn game_picks(grid: &Grid, custom: Option<u32>) -> (Pick, Pick) {
    let (width, height) = GAME_SIZE;
    let [logo, footer] = game_areas(GAME_SIZE);
    // The game's light text (`launcher_look::LIGHT_TEXT`).
    let light = Some(luminance_of(0xf5f8fc));
    (
        grid.pick_with(width, height, logo, light, 0.0),
        grid.pick_with(width, height, footer, custom.map(luminance_of), 0.0),
    )
}

thread_local! {
    /// The grid of the picture on the window. UI thread only.
    static SHOWN: RefCell<Option<(Grid, Option<u32>)>> = const { RefCell::new(None) };
    /// The logical size of the launcher that last reported one (`ThemeArt.resized`): the window, or the Theme
    /// Studio's preview, which is the launcher at its default size inside the studio's window.
    static SIZE: std::cell::Cell<Option<(f32, f32)>> = const { std::cell::Cell::new(None) };
}

/// Sets the picture now on the window (`None`: no picture) and works out the text colours for the window's size.
/// `custom` is the theme's own colour for text over the picture (`palette.picture_text`), if it has one.
pub fn show(app: &AppWindow, grid: Option<Grid>, custom: Option<u32>) {
    let art = app.global::<ThemeArt>();
    let (logo, footer) = grid
        .as_ref()
        .map(|grid| game_picks(grid, custom))
        .map_or((0.0, (false, 0.0)), |(logo, footer)| {
            (logo.scrim, (footer.dark, footer.scrim))
        });
    art.set_game_logo_scrim(logo);
    art.set_game_footer_dark(footer.0);
    art.set_game_footer_scrim(footer.1);
    SHOWN.with(|shown| *shown.borrow_mut() = grid.map(|grid| (grid, custom)));
    art.set_custom_text(custom.is_some());
    if let Some(colour) = custom {
        let [_, r, g, b] = colour.to_be_bytes();
        art.set_custom_colour(slint::Color::from_rgb_u8(r, g, b));
    }
    let (width, height) = SIZE.get().unwrap_or_else(|| {
        let size = app.window().size().to_logical(app.window().scale_factor());
        (size.width, size.height)
    });
    update(app, width, height);
}

/// Works out the text colours for a window of this logical size.
pub fn update(app: &AppWindow, width: f32, height: f32) {
    let picks = SHOWN.with(|shown| {
        shown.borrow().as_ref().map(|(grid, custom)| {
            let ink = custom.map(luminance_of);
            let mut index = 0;
            areas(width, height).map(|area| {
                let pick = if index == 0 {
                    // The bar is dark glass with light text whatever the theme's text colour.
                    let light = Some(luminance_of(LIGHT_MUTED));
                    grid.pick_with(width, height, area, light, BAR_GLASS)
                } else {
                    grid.pick_with(width, height, area, ink, 0.0)
                };
                index += 1;
                pick
            })
        })
    });
    let art = app.global::<ThemeArt>();
    let none = Pick {
        dark: false,
        low: 0.0,
        high: 0.0,
        scrim: 0.0,
    };
    let [bar, header, side, main, footer, body] = picks.unwrap_or([none; 6]);
    // The environment badge (BETA) keeps the accent when that reads on the bar, else it takes the bar's ink.
    let accent = app.global::<crate::ui::Theme>().get_accent_bright();
    let accent = luminance(accent.red(), accent.green(), accent.blue());
    art.set_badge_reads(contrast(accent, bar.low).min(contrast(accent, bar.high)) >= MIN_CONTRAST);
    art.set_bar_dark(bar.dark);
    art.set_bar_scrim(bar.scrim);
    art.set_header_dark(header.dark);
    art.set_header_scrim(header.scrim);
    art.set_side_dark(side.dark);
    art.set_side_scrim(side.scrim);
    art.set_main_dark(main.dark);
    art.set_main_scrim(main.scrim);
    art.set_footer_dark(footer.dark);
    art.set_footer_scrim(footer.scrim);
    art.set_body_dark(body.dark);
    art.set_body_scrim(body.scrim);
}

/// Follows the window size.
pub fn init(app: &AppWindow) {
    let window = app.as_weak();
    app.global::<ThemeArt>().on_resized(move |width, height| {
        SIZE.set(Some((width, height)));
        if let Some(app) = window.upgrade() {
            update(&app, width, height);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(
        width: u32,
        height: u32,
        colour: impl Fn(u32, u32) -> [u8; 3],
    ) -> SharedPixelBuffer<Rgba8Pixel> {
        let mut pixels = SharedPixelBuffer::<Rgba8Pixel>::new(width, height);
        let w = width;
        for (i, pixel) in pixels.make_mut_slice().iter_mut().enumerate() {
            let i = u32::try_from(i).unwrap_or(0);
            let [r, g, b] = colour(i % w, i / w);
            *pixel = Rgba8Pixel::new(r, g, b, 255);
        }
        pixels
    }

    const WINDOW: u32 = 0x07090d;

    #[test]
    fn luminance_matches_wcag() {
        assert!((luminance(255, 255, 255) - 1.0).abs() < 1e-4);
        assert!(luminance(0, 0, 0).abs() < 1e-6);
        assert!((contrast(1.0, 0.0) - 21.0).abs() < 1e-3);
        // The two inks themselves are far apart, so one of them always reads on a flat colour.
        assert!(contrast(luminance_of(LIGHT_MUTED), luminance_of(DARK_MUTED)) > 6.0);
    }

    #[test]
    fn a_dark_picture_gets_light_text_and_no_scrim() {
        let grid = super::grid(&picture(320, 180, |_, _| [20, 30, 40]), 0.0, WINDOW, false);
        let Some(grid) = grid else { panic!("no grid") };
        for area in areas(1280.0, 800.0) {
            let pick = grid.pick(1280.0, 800.0, area);
            assert!(!pick.dark);
            assert!(pick.scrim.abs() < f32::EPSILON);
        }
    }

    #[test]
    fn the_game_preview_glows_the_logo_on_a_light_picture_only() {
        // The layout numbers of the game's title screen at 480 x 270 (`Menu::title_layout`).
        let [logo, footer] = game_areas(GAME_SIZE);
        assert!((logo.y - 57.35).abs() < 0.01);
        assert!((logo.height - 39.0).abs() < 0.01);
        assert!((footer.y - 256.0).abs() < f32::EPSILON);
        let pick = |rgb: [u8; 3]| {
            let grid = super::grid(&picture(320, 180, |_, _| rgb), 0.0, WINDOW, false);
            let Some(grid) = grid else { panic!("no grid") };
            game_picks(&grid, None)
        };
        let (logo, footer) = pick([20, 30, 40]);
        assert!(logo.scrim.abs() < f32::EPSILON);
        assert!(!footer.dark);
        let (logo, footer) = pick([250, 250, 250]);
        assert!(logo.scrim > 0.1);
        assert!(footer.dark);
        assert!(footer.scrim.abs() < f32::EPSILON);
    }

    #[test]
    fn a_white_picture_gets_dark_text_and_no_scrim() {
        let grid = super::grid(
            &picture(320, 180, |_, _| [250, 250, 250]),
            0.0,
            WINDOW,
            false,
        );
        let Some(grid) = grid else { panic!("no grid") };
        let pick = grid.pick(1280.0, 800.0, areas(1280.0, 800.0)[2]);
        assert!(pick.dark);
        assert!(pick.scrim.abs() < f32::EPSILON);
    }

    #[test]
    fn each_area_looks_at_its_own_part_of_the_picture() {
        // Bright left half, dark right half: the side menu gets dark text, the main column light text.
        let grid = super::grid(
            &picture(1600, 1000, |x, _| {
                if x < 300 {
                    [245, 240, 230]
                } else {
                    [10, 12, 20]
                }
            }),
            0.0,
            WINDOW,
            false,
        );
        let Some(grid) = grid else { panic!("no grid") };
        let [_, _, side, main, _, _] = areas(1600.0, 1000.0);
        assert!(grid.pick(1600.0, 1000.0, side).dark);
        assert!(!grid.pick(1600.0, 1000.0, main).dark);
    }

    #[test]
    fn a_busy_picture_gets_a_scrim_that_reaches_the_minimum() {
        // Fine black and white stripes: neither ink reads well on its own.
        let grid = super::grid(
            &picture(1280, 800, |x, _| {
                if (x / 40) % 2 == 0 {
                    [255, 255, 255]
                } else {
                    [0, 0, 0]
                }
            }),
            0.0,
            WINDOW,
            false,
        );
        let Some(grid) = grid else { panic!("no grid") };
        let area = areas(1280.0, 800.0)[3];
        let pick = grid.pick(1280.0, 800.0, area);
        assert!(pick.scrim > 0.0);
        let values = grid.under(1280.0, 800.0, area);
        let worst = if pick.dark {
            let darkest = values.iter().copied().fold(f32::MAX, f32::min);
            contrast(luminance_of(DARK_MUTED), veiled(darkest, pick.scrim, true))
        } else {
            let brightest = values.iter().copied().fold(0.0, f32::max);
            contrast(
                luminance_of(LIGHT_MUTED),
                veiled(brightest, pick.scrim, false),
            )
        };
        assert!(worst >= MIN_CONTRAST - 0.05, "contrast {worst}");
    }

    #[test]
    fn the_bar_is_dark_glass_with_light_text_even_on_a_white_picture() {
        let white = picture(320, 180, |_, _| [252, 252, 252]);
        let Some(grid) = super::grid(&white, 0.0, WINDOW, false) else {
            panic!("no grid")
        };
        let bar = areas(1280.0, 800.0)[0];
        let light = Some(luminance_of(LIGHT_MUTED));
        let pick = grid.pick_with(1280.0, 800.0, bar, light, BAR_GLASS);
        assert!(!pick.dark);
        assert!(contrast(luminance_of(LIGHT_MUTED), pick.high) >= MIN_CONTRAST - 0.05);
        // On a dark picture the glass alone is enough.
        let dark = picture(320, 180, |_, _| [30, 40, 50]);
        let Some(grid) = super::grid(&dark, 0.0, WINDOW, false) else {
            panic!("no grid")
        };
        let pick = grid.pick_with(1280.0, 800.0, bar, light, BAR_GLASS);
        assert!(pick.scrim.abs() < f32::EPSILON);
    }

    #[test]
    fn srgb_round_trip() {
        for l in [0.0, 0.002, 0.05, 0.2, 0.5, 1.0] {
            assert!((decode(encode(l)) - l).abs() < 1e-4);
        }
    }

    #[test]
    fn a_custom_colour_keeps_its_colour_and_gets_the_scrim_it_needs() {
        let white = picture(320, 180, |_, _| [250, 250, 250]);
        let Some(grid) = super::grid(&white, 0.0, WINDOW, false) else {
            panic!("no grid")
        };
        let area = areas(1280.0, 800.0)[2];
        // White text on a white picture: a black scrim, strong enough for 4.5:1.
        let pick = grid.pick_with(1280.0, 800.0, area, Some(1.0), 0.0);
        assert!(!pick.dark);
        assert!(
            contrast(1.0, veiled(luminance(250, 250, 250), pick.scrim, false))
                >= MIN_CONTRAST - 0.05
        );
        // Black text on it needs nothing.
        let pick = grid.pick_with(1280.0, 800.0, area, Some(0.0), 0.0);
        assert!(pick.dark);
        assert!(pick.scrim.abs() < f32::EPSILON);
    }

    #[test]
    fn the_dim_counts() {
        let bright = picture(320, 180, |_, _| [200, 200, 200]);
        let Some(plain) = super::grid(&bright, 0.0, WINDOW, false) else {
            panic!("no grid")
        };
        let Some(dimmed) = super::grid(&bright, 0.9, WINDOW, false) else {
            panic!("no grid")
        };
        let area = areas(1280.0, 800.0)[1];
        assert!(plain.pick(1280.0, 800.0, area).dark);
        assert!(!dimmed.pick(1280.0, 800.0, area).dark);
    }

    #[test]
    fn a_contained_picture_leaves_the_window_colour_at_the_sides() {
        // A tall white picture in a wide window: the sides are the dark window colour.
        let grid = super::grid(
            &picture(100, 400, |_, _| [255, 255, 255]),
            0.0,
            WINDOW,
            true,
        );
        let Some(grid) = grid else { panic!("no grid") };
        let left = Area {
            x: 0.0,
            y: 100.0,
            width: 200.0,
            height: 400.0,
        };
        assert!(!grid.pick(1600.0, 800.0, left).dark);
    }
}
