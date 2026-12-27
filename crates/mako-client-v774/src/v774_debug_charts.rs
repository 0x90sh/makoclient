//! The charts of F3+2 and F3+3: how long the last frames, server ticks and pings took. Sizes, places and colours
//! are read from the real client's pictures (oracle run 52139258582, scenario `charts`).

use mako_render::{Ui, Weight, rgb, rgba};

/// As many samples as the real chart keeps ("the last 240 frames", Minecraft Wiki, "Debug
/// screen").
const SAMPLES: usize = 240;
const HEIGHT: f32 = 60.0;
const TEXT_SIZE: f32 = 8.0;
const TEXT: u32 = 0xdddddd;
const TEXT_SHADOW: u32 = 0x373737;
const BACKGROUND: u32 = 0x505050;
const BACKGROUND_ALPHA: f32 = 0.56;
const LIMIT: u32 = 0x00ffff;
const TICK_IDLE: u32 = 0x00ff00;
const TICK_WORK: u32 = 0x991111;
/// Milliseconds per server tick.
const TICK: f32 = 50.0;

/// The last samples of something: milliseconds, or bytes per second.
#[derive(Debug, Clone, Default)]
pub struct Samples {
    ring: Vec<f32>,
    next: usize,
}

impl Samples {
    pub fn push(&mut self, sample: f32) {
        let sample = if sample.is_finite() {
            sample.max(0.0)
        } else {
            0.0
        };
        if self.ring.len() < SAMPLES {
            self.ring.push(sample);
        } else {
            self.ring[self.next] = sample;
        }
        self.next = (self.next + 1) % SAMPLES;
    }

    /// The last `count` samples, the oldest first.
    fn last(&self, count: usize) -> impl Iterator<Item = f32> {
        let len = self.ring.len();
        let shown = count.min(len);
        (0..shown).map(move |n| self.ring[(self.next + SAMPLES - shown + n) % SAMPLES])
    }
}

#[derive(Debug, Clone, Copy)]
pub enum Chart {
    /// The frames, on the left, and the frame limit.
    Frames {
        limit: Option<u32>,
    },
    Ticks,
    /// The way to the server and back, in the right corner.
    Pings,
    /// What the server sends, on the left: three pixels for every doubling of a byte per second.
    Bandwidth,
}

/// From green at 0 ms over yellow at 28 ms to red at 56 ms (fitted to the columns of four charts,
/// 11 to 33 ms).
fn frame_colour(millis: f32) -> u32 {
    let along = (millis / 28.0).clamp(0.0, 2.0);
    let red = (along.min(1.0) * 255.0).round() as u32;
    let green = ((2.0 - along).min(1.0) * 255.0).round() as u32;
    red << 16 | green << 8
}

/// Cyan without traffic, light purple at 10 kB/s and slowly redder from there (fitted to the bars
/// of oracle run 52147120523, 200 B/s to 1.6 MB/s).
fn bandwidth_colour(bytes: f32) -> u32 {
    const STOPS: [(f32, [f32; 3]); 3] = [
        (0.0, [0.0, 255.0, 255.0]),
        (1.0e4, [160.0, 159.0, 255.0]),
        (1.0e7, [245.0, 13.0, 11.0]),
    ];
    let [low, middle, high] = STOPS;
    let (from, to) = if bytes < middle.0 {
        (low, middle)
    } else {
        (middle, high)
    };
    let along = ((bytes - from.0) / (to.0 - from.0)).clamp(0.0, 1.0);
    from.1.iter().zip(to.1).fold(0, |colour, (from, to)| {
        colour << 8 | (from + (to - from) * along).round() as u32
    })
}

impl Chart {
    /// How many pixels tall a sample is.
    fn tall(self, sample: f32) -> f32 {
        let full = match self {
            Self::Frames { .. } => 1000.0 / 30.0,
            Self::Ticks => TICK,
            Self::Pings => 500.0,
            Self::Bandwidth => return (sample.max(1.0).log2() * 3.0).round(),
        };
        (sample * HEIGHT / full).round()
    }

    fn label(self, sample: f32) -> String {
        match self {
            Self::Bandwidth if sample >= 1024.0 * 1024.0 => {
                format!("{:.1} MiB/s", sample / (1024.0 * 1024.0))
            }
            Self::Bandwidth if sample >= 1024.0 => format!("{:.1} KiB/s", sample / 1024.0),
            Self::Bandwidth => format!("{} B/s", sample.round()),
            _ => format!("{} ms", sample.round()),
        }
    }

    pub fn draw(self, ui: &mut Ui, samples: &Samples) {
        let (w, h) = ui.size();
        let half = (w / 2.0).floor();
        let (x, width) = match self {
            Self::Frames { .. } | Self::Bandwidth => (0.0, half),
            Self::Ticks | Self::Pings => (w - half, half),
        };
        let top = h - HEIGHT;
        ui.rect(
            x,
            top,
            width,
            HEIGHT,
            rgba(BACKGROUND, BACKGROUND_ALPHA),
            0.0,
        );
        let columns = (width - 2.0).max(0.0) as usize;
        let (mut least, mut most, mut sum, mut count) = (f32::MAX, 0.0f32, 0.0, 0);
        for (n, millis) in samples.last(columns).enumerate() {
            let at = x + 1.0 + n as f32;
            let tall = self.tall(millis).min(h);
            match self {
                Self::Frames { .. } => {
                    let color = rgb(frame_colour(millis));
                    ui.rect(at, h - tall, 1.0, tall, color, 0.0);
                }
                // Yellow at 250 ms and red at 500 ms (163 columns of oracle run 52145570307).
                Self::Pings => {
                    let color = rgb(frame_colour(millis / 500.0 * 56.0));
                    ui.rect(at, h - tall, 1.0, tall, color, 0.0);
                }
                Self::Bandwidth => {
                    ui.rect(at, h - tall, 1.0, tall, rgb(bandwidth_colour(millis)), 0.0);
                }
                Self::Ticks => {
                    let work = tall.min(HEIGHT);
                    ui.rect(at, top, 1.0, HEIGHT - work, rgb(TICK_IDLE), 0.0);
                    ui.rect(at, h - tall, 1.0, tall, rgb(TICK_WORK), 0.0);
                }
            }
            least = least.min(millis);
            most = most.max(millis);
            sum += millis;
            count += 1;
        }
        for (dx, dy, rw, rh) in [
            (0.0, 0.0, width, 1.0),
            (0.0, HEIGHT - 1.0, width, 1.0),
            (0.0, 0.0, 1.0, HEIGHT),
            (width - 1.0, 0.0, 1.0, HEIGHT),
        ] {
            ui.rect(x + dx, top + dy, rw, rh, rgb(0xffffff), 0.0);
        }
        match self {
            Self::Frames { limit } => {
                ui.rect(x, top + HEIGHT / 2.0, width, 1.0, rgb(0xffffff), 0.0);
                if let Some(limit) = limit.filter(|limit| *limit > 0) {
                    let up = self.tall(1000.0 / limit as f32);
                    if up < HEIGHT {
                        ui.rect(x, h - up - 1.0, width, 1.0, rgb(LIMIT), 0.0);
                    }
                }
                scale_label(ui, (x, top), "30 FPS");
                scale_label(ui, (x, top + HEIGHT / 2.0), "60 FPS");
            }
            Self::Ticks => scale_label(ui, (x, top), "20.0 TPS"),
            Self::Pings => scale_label(ui, (x, top), "500 ms"),
            Self::Bandwidth => {
                scale_label(ui, (x, top), "1.0 MiB/s");
                for bytes in [16384.0, 1024.0, 64.0] {
                    let y = h - self.tall(bytes);
                    ui.rect(x, y, width, 1.0, rgb(0xffffff), 0.0);
                    scale_label(ui, (x, y), &self.label(bytes));
                }
            }
        }
        if count == 0 {
            return;
        }
        let y = top - 9.0;
        let mean = sum / count as f32;
        for (millis, name, along) in [(least, "min", 0.0), (mean, "avg", 0.5), (most, "max", 1.0)] {
            let text = format!("{} {name}", self.label(millis));
            let room = width - 4.0 - ui.text_width(&text, TEXT_SIZE, Weight::Regular);
            let at = x + 2.0 + (room * along).floor();
            for (offset, color) in [(1.0, TEXT_SHADOW), (0.0, TEXT)] {
                ui.text(
                    at + offset,
                    y + offset,
                    &text,
                    TEXT_SIZE,
                    Weight::Regular,
                    rgb(color),
                );
            }
        }
    }
}

/// What a line of the chart stands for, in a box under it.
fn scale_label(ui: &mut Ui, (x, y): (f32, f32), text: &str) {
    let width = ui.text_width(text, TEXT_SIZE, Weight::Regular);
    let background = rgba(BACKGROUND, BACKGROUND_ALPHA);
    ui.rect(x + 1.0, y + 1.0, width + 1.0, 9.0, background, 0.0);
    ui.text(
        x + 2.0,
        y + 2.0,
        text,
        TEXT_SIZE,
        Weight::Regular,
        rgb(TEXT),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Columns of the real charts: their height in GUI pixels (1.8 per ms) and colour.
    #[test]
    fn frame_colours_match_the_real_chart() {
        for (height, colour) in [
            (25.0, 0x7dff00),
            (31.0, 0x91ff00),
            (41.0, 0xd0ff00),
            (47.0, 0xefff00),
            (51.0, 0xfffb00),
            (56.0, 0xffe400),
        ] {
            let ours = frame_colour(height / 1.8);
            for shift in [16, 8] {
                let part = |colour: u32| (colour >> shift & 0xff) as i32;
                let off = (part(ours) - part(colour)).abs();
                assert!(off <= 12, "{height}: {ours:06x} for {colour:06x}");
            }
        }
        assert_eq!(frame_colour(1000.0), 0xff0000);
        assert_eq!(frame_colour(0.0), 0x00ff00);
    }

    #[test]
    fn the_ring_keeps_the_newest_samples() {
        let mut samples = Samples::default();
        assert_eq!(samples.last(10).count(), 0);
        samples.push(7.0);
        assert_eq!(samples.last(10).collect::<Vec<_>>(), [7.0]);
        for n in 0..SAMPLES + 5 {
            samples.push(n as f32);
        }
        samples.push(f32::NAN);
        let last: Vec<f32> = samples.last(3).collect();
        assert_eq!(last, [243.0, 244.0, 0.0]);
        assert_eq!(samples.last(1000).count(), SAMPLES);
    }

    #[test]
    fn bandwidth_colours_match_the_real_chart() {
        for (bytes, colour) in [
            (200.0, 0x03fcff),
            (400.0, 0x07faff),
            (820_000.0, 0xa793eb),
            (1_640_000.0, 0xae87d7),
        ] {
            let ours = bandwidth_colour(bytes);
            for shift in [16, 8, 0] {
                let part = |colour: u32| (colour >> shift & 0xff) as i32;
                assert!(
                    (part(ours) - part(colour)).abs() <= 2,
                    "{ours:06x} {colour:06x}"
                );
            }
        }
    }

    /// The lines of the real chart: 60, 42, 30 and 18 pixels up.
    #[test]
    fn the_bandwidth_chart_is_logarithmic() {
        for (bytes, tall, label) in [
            (1048576.0, 60.0, "1.0 MiB/s"),
            (16384.0, 42.0, "16.0 KiB/s"),
            (1024.0, 30.0, "1.0 KiB/s"),
            (64.0, 18.0, "64 B/s"),
            (0.0, 0.0, "0 B/s"),
        ] {
            assert_eq!(Chart::Bandwidth.tall(bytes), tall);
            assert_eq!(Chart::Bandwidth.label(bytes), label);
        }
    }
}
