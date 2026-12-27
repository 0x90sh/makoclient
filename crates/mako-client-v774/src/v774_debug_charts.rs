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

/// The last samples of something measured in milliseconds.
#[derive(Debug, Clone, Default)]
pub struct Samples {
    ring: Vec<f32>,
    next: usize,
}

impl Samples {
    pub fn push(&mut self, millis: f32) {
        let millis = if millis.is_finite() {
            millis.max(0.0)
        } else {
            0.0
        };
        if self.ring.len() < SAMPLES {
            self.ring.push(millis);
        } else {
            self.ring[self.next] = millis;
        }
        self.next = (self.next + 1) % SAMPLES;
    }

    /// The last `count` samples, newest first.
    fn newest(&self, count: usize) -> impl Iterator<Item = f32> {
        let len = self.ring.len();
        (0..count.min(len)).map(move |back| self.ring[(self.next + SAMPLES - 1 - back) % SAMPLES])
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
}

/// From green at 0 ms over yellow at 28 ms to red at 56 ms (fitted to the columns of four charts,
/// 11 to 33 ms).
fn frame_colour(millis: f32) -> u32 {
    let along = (millis / 28.0).clamp(0.0, 2.0);
    let red = (along.min(1.0) * 255.0).round() as u32;
    let green = ((2.0 - along).min(1.0) * 255.0).round() as u32;
    red << 16 | green << 8
}

impl Chart {
    fn full(self) -> f32 {
        match self {
            Self::Frames { .. } => 1000.0 / 30.0,
            Self::Ticks => TICK,
            Self::Pings => 500.0,
        }
    }

    pub fn draw(self, ui: &mut Ui, samples: &Samples) {
        let (w, h) = ui.size();
        let half = (w / 2.0).floor();
        let (x, width) = match self {
            Self::Frames { .. } => (0.0, half),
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
        for (back, millis) in samples.newest(columns).enumerate() {
            let at = x + width - 2.0 - back as f32;
            let tall = (millis * HEIGHT / self.full()).round().min(h);
            match self {
                Self::Frames { .. } => {
                    let color = rgb(frame_colour(millis));
                    ui.rect(at, h - tall, 1.0, tall, color, 0.0);
                }
                // Only pings of a millisecond were recorded: the colours of longer ones are the
                // frame chart's, stretched over the chart.
                Self::Pings => {
                    let color = rgb(frame_colour(millis / 500.0 * 56.0));
                    ui.rect(at, h - tall, 1.0, tall, color, 0.0);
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
                    let up = (1000.0 / limit as f32 * HEIGHT / self.full()).round();
                    if up < HEIGHT {
                        ui.rect(x, h - up - 1.0, width, 1.0, rgb(LIMIT), 0.0);
                    }
                }
                scale_label(ui, (x, top), "30 FPS");
                scale_label(ui, (x, top + HEIGHT / 2.0), "60 FPS");
            }
            Self::Ticks => scale_label(ui, (x, top), "20.0 TPS"),
            Self::Pings => scale_label(ui, (x, top), "500 ms"),
        }
        if count == 0 {
            return;
        }
        let y = top - 9.0;
        let mean = sum / count as f32;
        for (millis, name, along) in [(least, "min", 0.0), (mean, "avg", 0.5), (most, "max", 1.0)] {
            let text = format!("{} ms {name}", millis.round());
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
        assert_eq!(samples.newest(10).count(), 0);
        for n in 0..SAMPLES + 5 {
            samples.push(n as f32);
        }
        samples.push(f32::NAN);
        let newest: Vec<f32> = samples.newest(3).collect();
        assert_eq!(newest, [0.0, 244.0, 243.0]);
        assert_eq!(samples.newest(1000).count(), SAMPLES);
    }
}
