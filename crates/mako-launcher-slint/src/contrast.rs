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

/// The grid is at most this many cells wide or high.
const GRID: usize = 48;
/// WCAG AA for normal text.
pub const MIN_CONTRAST: f32 = 4.5;
/// The dimmest text of each ink (`muted` of `light-ink` and `dark-ink` in `ui/theme.slint`): the contrast is
/// checked against these, so every text of that ink passes when they do.
const LIGHT_MUTED: u32 = 0xc4cedb;
const DARK_MUTED: u32 = 0x343e4d;
/// The share of cells that may be brighter (or darker) than the value used, so a few specks do not decide.
const SPECKS: f32 = 0.05;
/// How dark the glass under the top bar is over a picture (black, blended in sRGB). Must match
/// `ThemeArt.bar-glass` in `ui/theme.slint`.
pub const BAR_GLASS: f32 = 0.4;

/// The picture as luminance values, row by row, after the theme's dim.
#[derive(Clone, Debug, PartialEq)]
pub struct Grid {
    width: usize,
    height: usize,
    luminance: Vec<f32>,
    /// Shown whole inside the window (`fit: contain`) instead of covering it.
    contain: bool,
    /// The window colour around a contained picture.
    window: f32,
}

/// What one text area gets.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pick {
    pub dark: bool,
    /// The darkest and brightest backdrop under the area after the glass and the shade (ignoring specks).
    pub low: f32,
    pub high: f32,
    /// 0 to 1: the strength of the scrim behind the area (black behind light text, white behind dark).
    pub scrim: f32,
}

/// A rectangle of the window in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

fn linear(channel: u8) -> f32 {
    decode(f32::from(channel) / 255.0)
}

/// sRGB level (0 to 1) to linear light.
fn decode(c: f32) -> f32 {
    if c <= 0.040_45 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// Linear light to sRGB level. The window blends a scrim or the dim in sRGB levels, so the math does too.
fn encode(l: f32) -> f32 {
    let l = l.clamp(0.0, 1.0);
    if l <= 0.003_130_8 {
        l * 12.92
    } else {
        1.055 * l.powf(1.0 / 2.4) - 0.055
    }
}

#[cfg(test)]
/// The luminance of a grey of luminance `l` after a black (`white` false) or white scrim of strength `s`.
fn veiled(l: f32, s: f32, white: bool) -> f32 {
    let level = encode(l);
    decode(if white {
        level + (1.0 - level) * s
    } else {
        level * (1.0 - s)
    })
}

/// WCAG relative luminance of an sRGB colour.
pub fn luminance(r: u8, g: u8, b: u8) -> f32 {
    0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
}

fn rgb(colour: u32) -> (u8, u8, u8) {
    let [_, r, g, b] = colour.to_be_bytes();
    (r, g, b)
}

pub fn contrast(a: f32, b: f32) -> f32 {
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

impl Grid {
    /// Shrinks the picture to the grid. `dim` (0 to 1) of `window_colour` is laid over it, as the window does.
    pub fn new(
        pixels: &SharedPixelBuffer<Rgba8Pixel>,
        dim: f32,
        window_colour: u32,
        contain: bool,
    ) -> Option<Self> {
        let (source_width, source_height) = (pixels.width() as usize, pixels.height() as usize);
        if source_width == 0 || source_height == 0 {
            return None;
        }
        let long = source_width.max(source_height);
        let width = (source_width * GRID).div_ceil(long).max(1);
        let height = (source_height * GRID).div_ceil(long).max(1);
        let (wr, wg, wb) = rgb(window_colour);
        let under = [linear(wr), linear(wg), linear(wb)];
        let dim = dim.clamp(0.0, 1.0);
        let source = pixels.as_slice();
        let mut luminance = Vec::with_capacity(width * height);
        for row in 0..height {
            let y0 = row * source_height / height;
            let y1 = ((row + 1) * source_height / height).max(y0 + 1);
            for column in 0..width {
                let x0 = column * source_width / width;
                let x1 = ((column + 1) * source_width / width).max(x0 + 1);
                // Average in linear light; step over big cells, a few hundred samples are plenty.
                let step = ((x1 - x0) * (y1 - y0) / 256).max(1).isqrt().max(1);
                let mut sum = [0.0f32; 3];
                let mut count = 0.0f32;
                for y in (y0..y1).step_by(step) {
                    for x in (x0..x1).step_by(step) {
                        let pixel = source[y * source_width + x];
                        let alpha = f32::from(pixel.a) / 255.0;
                        for (i, channel) in [pixel.r, pixel.g, pixel.b].into_iter().enumerate() {
                            sum[i] += linear(channel) * alpha + under[i] * (1.0 - alpha);
                        }
                        count += 1.0;
                    }
                }
                // The window lays the dim over the picture in sRGB levels.
                let mix = |i: usize| {
                    decode(encode(sum[i] / count) * (1.0 - dim) + encode(under[i]) * dim)
                };
                luminance.push(0.2126 * mix(0) + 0.7152 * mix(1) + 0.0722 * mix(2));
            }
        }
        Some(Self {
            width,
            height,
            luminance,
            contain,
            window: luminance_of(window_colour),
        })
    }

    /// The luminance values under `area` of a `window_width` x `window_height` window.
    fn under(&self, window_width: f32, window_height: f32, area: Area) -> Vec<f32> {
        let (grid_width, grid_height) = (self.width as f32, self.height as f32);
        let scale = if self.contain {
            (window_width / grid_width).min(window_height / grid_height)
        } else {
            (window_width / grid_width).max(window_height / grid_height)
        };
        let left = (window_width - grid_width * scale) / 2.0;
        let top = (window_height - grid_height * scale) / 2.0;
        // Sample on a fine raster over the area, so a narrow area still finds the cells under it.
        let columns = 24;
        let rows = 12;
        let mut values = Vec::with_capacity(columns * rows);
        for row in 0..rows {
            let y = area.y + area.height * (row as f32 + 0.5) / rows as f32;
            for column in 0..columns {
                let x = area.x + area.width * (column as f32 + 0.5) / columns as f32;
                let gx = ((x - left) / scale).floor();
                let gy = ((y - top) / scale).floor();
                let inside = gx >= 0.0 && gy >= 0.0 && gx < grid_width && gy < grid_height;
                values.push(if inside {
                    // In range: checked just above.
                    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                    let index = gy as usize * self.width + gx as usize;
                    self.luminance[index]
                } else {
                    self.window
                });
            }
        }
        values
    }

    /// Light or dark text for `area`, and the scrim it still needs.
    #[cfg(test)]
    pub fn pick(&self, window_width: f32, window_height: f32, area: Area) -> Pick {
        self.pick_with(window_width, window_height, area, None, 0.0)
    }

    /// As `pick`, but with the theme's own text colour (its luminance) instead of a choice: only the scrim is
    /// worked out, black behind light text and white behind dark text.
    pub fn pick_with(
        &self,
        window_width: f32,
        window_height: f32,
        area: Area,
        custom: Option<f32>,
        glass: f32,
    ) -> Pick {
        let mut values = self.under(window_width, window_height, area);
        if values.is_empty() {
            return Pick {
                dark: false,
                low: self.window,
                high: self.window,
                scrim: 0.0,
            };
        }
        let glass = glass.clamp(0.0, 1.0);
        if glass > 0.0 {
            for value in &mut values {
                *value = decode(encode(*value) * (1.0 - glass));
            }
        }
        values.sort_by(f32::total_cmp);
        let last = values.len() - 1;
        // Rounded down: in range, at most `last`.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let specks = (last as f32 * SPECKS) as usize;
        let brightest = values[last - specks];
        let darkest = values[specks];
        let (light_ink, dark_ink) = match custom {
            Some(ink) => (ink, ink),
            None => (luminance_of(LIGHT_MUTED), luminance_of(DARK_MUTED)),
        };
        let light = contrast(light_ink, brightest);
        let dark = contrast(dark_ink, darkest);
        // Mid grey (0.18) splits light from dark text.
        let use_light = custom.map_or(light >= dark, |ink| ink >= 0.18);
        if use_light {
            // A black scrim of strength s turns `brightest` into brightest * (1 - s).
            let needed = (light_ink + 0.05) / MIN_CONTRAST - 0.05;
            let scrim = if light >= MIN_CONTRAST {
                0.0
            } else {
                1.0 - encode(needed) / encode(brightest)
            };
            let scrim = scrim.clamp(0.0, 0.9);
            let shaded = |l: f32| decode(encode(l) * (1.0 - scrim));
            Pick {
                dark: false,
                low: shaded(darkest),
                high: shaded(brightest),
                scrim,
            }
        } else {
            // A white scrim of strength s turns `darkest` into darkest + (1 - darkest) * s.
            let needed = MIN_CONTRAST * (dark_ink + 0.05) - 0.05;
            let scrim = if dark >= MIN_CONTRAST {
                0.0
            } else {
                (encode(needed) - encode(darkest)) / (1.0 - encode(darkest))
            };
            let scrim = scrim.clamp(0.0, 0.9);
            let shaded = |l: f32| {
                let level = encode(l);
                decode(level + (1.0 - level) * scrim)
            };
            Pick {
                dark: true,
                low: shaded(darkest),
                high: shaded(brightest),
                scrim,
            }
        }
    }
}

fn luminance_of(colour: u32) -> f32 {
    let (r, g, b) = rgb(colour);
    luminance(r, g, b)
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
        // The Settings menu: seven rows from the top of the body.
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

thread_local! {
    /// The grid of the picture on the window. UI thread only.
    static SHOWN: RefCell<Option<(Grid, Option<u32>)>> = const { RefCell::new(None) };
}

/// Sets the picture now on the window (`None`: no picture) and works out the text colours for the window's size.
/// `custom` is the theme's own colour for text over the picture (`palette.picture_text`), if it has one.
pub fn show(app: &AppWindow, grid: Option<Grid>, custom: Option<u32>) {
    SHOWN.with(|shown| *shown.borrow_mut() = grid.map(|grid| (grid, custom)));
    let art = app.global::<ThemeArt>();
    art.set_custom_text(custom.is_some());
    if let Some(colour) = custom {
        let [_, r, g, b] = colour.to_be_bytes();
        art.set_custom_colour(slint::Color::from_rgb_u8(r, g, b));
    }
    let size = app.window().size().to_logical(app.window().scale_factor());
    update(app, size.width, size.height);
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
        let grid = Grid::new(&picture(320, 180, |_, _| [20, 30, 40]), 0.0, WINDOW, false);
        let Some(grid) = grid else { panic!("no grid") };
        for area in areas(1280.0, 800.0) {
            let pick = grid.pick(1280.0, 800.0, area);
            assert!(!pick.dark);
            assert!(pick.scrim.abs() < f32::EPSILON);
        }
    }

    #[test]
    fn a_white_picture_gets_dark_text_and_no_scrim() {
        let grid = Grid::new(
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
        let grid = Grid::new(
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
        let grid = Grid::new(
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
        let Some(grid) = Grid::new(&white, 0.0, WINDOW, false) else {
            panic!("no grid")
        };
        let bar = areas(1280.0, 800.0)[0];
        let light = Some(luminance_of(LIGHT_MUTED));
        let pick = grid.pick_with(1280.0, 800.0, bar, light, BAR_GLASS);
        assert!(!pick.dark);
        assert!(contrast(luminance_of(LIGHT_MUTED), pick.high) >= MIN_CONTRAST - 0.05);
        // On a dark picture the glass alone is enough.
        let dark = picture(320, 180, |_, _| [30, 40, 50]);
        let Some(grid) = Grid::new(&dark, 0.0, WINDOW, false) else {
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
        let Some(grid) = Grid::new(&white, 0.0, WINDOW, false) else {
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
        let Some(plain) = Grid::new(&bright, 0.0, WINDOW, false) else {
            panic!("no grid")
        };
        let Some(dimmed) = Grid::new(&bright, 0.9, WINDOW, false) else {
            panic!("no grid")
        };
        let area = areas(1280.0, 800.0)[1];
        assert!(plain.pick(1280.0, 800.0, area).dark);
        assert!(!dimmed.pick(1280.0, 800.0, area).dark);
    }

    #[test]
    fn a_contained_picture_leaves_the_window_colour_at_the_sides() {
        // A tall white picture in a wide window: the sides are the dark window colour.
        let grid = Grid::new(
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
