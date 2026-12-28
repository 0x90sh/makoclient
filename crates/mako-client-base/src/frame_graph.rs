//! Frame-time graph for the debug screen: hold Alt while pressing F3, as in 1.8.9.
//! One bar per frame for the last `FRAMES` frames, taller and redder the longer the frame took.

use mako_render::{Color, Ui, rgba};

use crate::text::StackText;

pub const MAX_HEIGHT_PX: f32 = MAX_HEIGHT;

pub const FRAMES: usize = 240;
/// GUI pixels per millisecond.
const SCALE: f32 = 2.0;
const MAX_HEIGHT: f32 = 100.0;
const GOOD_MS: f32 = 1000.0 / 60.0;
const BAD_MS: f32 = 1000.0 / 30.0;

#[derive(Debug, Clone)]
pub struct FrameGraph {
    ms: [f32; FRAMES],
    next: usize,
    len: usize,
}

impl Default for FrameGraph {
    fn default() -> Self {
        Self {
            ms: [0.0; FRAMES],
            next: 0,
            len: 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Summary {
    pub average_ms: f32,
    pub worst_ms: f32,
}

impl FrameGraph {
    pub fn push(&mut self, seconds: f32) {
        if !seconds.is_finite() || seconds < 0.0 {
            return;
        }
        self.ms[self.next] = seconds * 1000.0;
        self.next = (self.next + 1) % FRAMES;
        self.len = (self.len + 1).min(FRAMES);
    }

    /// Oldest first.
    pub fn frames(&self) -> impl Iterator<Item = f32> + '_ {
        let start = (self.next + FRAMES - self.len) % FRAMES;
        (0..self.len).map(move |i| self.ms[(start + i) % FRAMES])
    }

    pub fn summary(&self) -> Option<Summary> {
        if self.len == 0 {
            return None;
        }
        let (sum, worst) = self
            .frames()
            .fold((0.0, 0.0f32), |(sum, worst), ms| (sum + ms, worst.max(ms)));
        Some(Summary {
            average_ms: sum / self.len as f32,
            worst_ms: worst,
        })
    }

    pub fn summary_line(&self) -> Option<StackText<128>> {
        self.summary().map(|s| {
            StackText::of(format_args!(
                "Frame time: {:.1} ms average, {:.1} ms worst",
                s.average_ms, s.worst_ms
            ))
        })
    }

    /// Draws the newest frames that fit in `max_width` GUI pixels (one per pixel, at most `FRAMES`) with
    /// the bottom-left corner at `(x, bottom)`; returns the width used.
    pub fn draw(&self, ui: &mut Ui, x: f32, bottom: f32, max_width: f32) -> f32 {
        let width = (max_width.floor().max(0.0) as usize).min(FRAMES);
        if width == 0 {
            return 0.0;
        }
        let top = bottom - MAX_HEIGHT;
        ui.rect(x, top, width as f32, MAX_HEIGHT, rgba(0x000000, 0.45), 0.0);
        let shown = self.len.min(width);
        let skip = self.len - shown;
        for (i, ms) in self.frames().skip(skip).enumerate() {
            let h = bar_height(ms);
            ui.rect(
                x + (width - shown + i) as f32,
                bottom - h,
                1.0,
                h,
                bar_color(ms),
                0.0,
            );
        }
        for (offset, _) in guide_lines() {
            ui.rect(
                x,
                bottom - offset,
                width as f32,
                1.0,
                rgba(0xffffff, 0.35),
                0.0,
            );
        }
        width as f32
    }
}

/// The y offsets (from the graph's bottom) of the 60 FPS and 30 FPS lines.
pub fn guide_lines() -> [(f32, &'static str); 2] {
    [
        (bar_height(GOOD_MS), "60 FPS"),
        (bar_height(BAD_MS), "30 FPS"),
    ]
}

fn bar_height(ms: f32) -> f32 {
    (ms * SCALE).clamp(1.0, MAX_HEIGHT)
}

fn bar_color(ms: f32) -> Color {
    // Green up to a 60 FPS frame, yellow halfway to a 30 FPS frame, red from there on.
    let t = ((ms - GOOD_MS) / (BAD_MS - GOOD_MS)).clamp(0.0, 1.0);
    let (r, g) = if t < 0.5 {
        (t * 2.0, 1.0)
    } else {
        (1.0, 1.0 - (t - 0.5) * 2.0)
    };
    let to = |v: f32| (v * 255.0).round() as u32;
    rgba((to(r) << 16) | (to(g) << 8) | 0x20, 0.9)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_last_frames_oldest_first() {
        let mut graph = FrameGraph::default();
        assert_eq!(graph.summary(), None);
        for i in 0..FRAMES + 3 {
            graph.push(i as f32 / 1000.0);
        }
        let frames: Vec<f32> = graph.frames().collect();
        assert_eq!(frames.len(), FRAMES);
        assert_eq!(frames[0], 3.0);
        assert_eq!(*frames.last().unwrap(), (FRAMES + 2) as f32);
        graph.push(f32::NAN);
        graph.push(-1.0);
        assert_eq!(graph.frames().count(), FRAMES);
    }

    #[test]
    fn summary_reports_average_and_worst() {
        let mut graph = FrameGraph::default();
        for s in [0.004, 0.006, 0.020] {
            graph.push(s);
        }
        let s = graph.summary().unwrap();
        assert!((s.average_ms - 10.0).abs() < 1e-3);
        assert!((s.worst_ms - 20.0).abs() < 1e-3);
    }

    #[test]
    fn bars_turn_red_and_stop_at_the_top() {
        assert_eq!(bar_height(0.0), 1.0);
        assert_eq!(bar_height(10.0), 20.0);
        assert_eq!(bar_height(500.0), MAX_HEIGHT);
        assert_eq!(bar_color(5.0), rgba(0x00ff20, 0.9));
        assert_eq!(bar_color(100.0), rgba(0xff0020, 0.9));
    }
}
