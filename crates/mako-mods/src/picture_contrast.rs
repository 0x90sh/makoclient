//! Readable text over a theme's background picture, shared by the launcher and the game. The picture (with the
//! theme's dim over it) is shrunk once to a small grid of luminance values. Each text area then looks at the grid
//! cells under it and picks light or dark text, whichever has more contrast; if even the better one is under
//! WCAG's 4.5:1, the area gets a local scrim of the needed strength. Nothing here runs per frame.

/// The grid is at most this many cells wide or high.
const GRID: usize = 48;
/// WCAG AA for normal text.
pub const MIN_CONTRAST: f32 = 4.5;
/// The dimmest text of each ink (`muted` of `light-ink` and `dark-ink` in the launcher's `ui/theme.slint`): the contrast is
/// checked against these, so every text of that ink passes when they do.
pub const LIGHT_MUTED: u32 = 0xc4cedb;
pub const DARK_MUTED: u32 = 0x343e4d;
/// The share of cells that may be brighter (or darker) than the value used, so a few specks do not decide.
const SPECKS: f32 = 0.05;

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
pub fn decode(c: f32) -> f32 {
    if c <= 0.040_45 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// Linear light to sRGB level. The window blends a scrim or the dim in sRGB levels, so the math does too.
pub fn encode(l: f32) -> f32 {
    let l = l.clamp(0.0, 1.0);
    if l <= 0.003_130_8 {
        l * 12.92
    } else {
        1.055 * l.powf(1.0 / 2.4) - 0.055
    }
}

/// The luminance of a grey of luminance `l` after a black (`white` false) or white scrim of strength `s`.
pub fn veiled(l: f32, s: f32, white: bool) -> f32 {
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

pub fn rgb(colour: u32) -> (u8, u8, u8) {
    let [_, r, g, b] = colour.to_be_bytes();
    (r, g, b)
}

pub fn contrast(a: f32, b: f32) -> f32 {
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

impl Grid {
    /// Shrinks a `source_width` x `source_height` RGBA picture (`rgba`, 4 bytes a pixel, row by row) to the grid.
    /// `dim` (0 to 1) of `window_colour` is laid over it, as the window does.
    pub fn from_rgba(
        source_width: usize,
        source_height: usize,
        rgba: &[u8],
        dim: f32,
        window_colour: u32,
        contain: bool,
    ) -> Option<Self> {
        if source_width == 0 || source_height == 0 || rgba.len() < source_width * source_height * 4
        {
            return None;
        }
        let long = source_width.max(source_height);
        let width = (source_width * GRID).div_ceil(long).max(1);
        let height = (source_height * GRID).div_ceil(long).max(1);
        let (wr, wg, wb) = rgb(window_colour);
        let under = [linear(wr), linear(wg), linear(wb)];
        let dim = dim.clamp(0.0, 1.0);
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
                        let at = (y * source_width + x) * 4;
                        let pixel = &rgba[at..at + 4];
                        let alpha = f32::from(pixel[3]) / 255.0;
                        for (i, channel) in [pixel[0], pixel[1], pixel[2]].into_iter().enumerate() {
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
    pub fn under(&self, window_width: f32, window_height: f32, area: Area) -> Vec<f32> {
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

pub fn luminance_of(colour: u32) -> f32 {
    let (r, g, b) = rgb(colour);
    luminance(r, g, b)
}
