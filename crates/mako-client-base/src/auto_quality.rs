//! Holds a frame rate by turning settings down a step at a time, and back up when there is room
//! again. It only changes what is drawn: the player's options are not written, and nothing sent
//! to a server depends on it.

use std::time::Duration;

use crate::game_options::{Clouds, FAR_DISTANCES, GameOptions, Particles};

const WINDOW: Duration = Duration::from_secs(2);
/// Longer frames are loading, a dragged window or a suspended process, not the settings.
const HITCH: Duration = Duration::from_millis(500);
const BAD_WINDOWS: u32 = 2;
const UP_AFTER: u32 = 10;
const UP_AFTER_MAX: u32 = 80;
/// A step down this soon after a step up means the step up did not fit.
const FAILED_WITHIN: u32 = 3;
const STEPS: usize = 14;
const MIN_DISTANCE: u8 = 4;
const BATTERY_FPS: u32 = 60;

/// The settings the automatic mode may lower.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Quality {
    pub render_scale: u8,
    pub render_distance: u8,
    pub far_distance: u16,
    pub clouds: Clouds,
    pub particles: Particles,
}

impl Quality {
    /// The player's settings; `view_chunks` is the distance the world is drawn to now.
    pub fn of(options: &GameOptions, view_chunks: u8) -> Self {
        Self {
            render_scale: options.render_scale,
            render_distance: view_chunks,
            far_distance: options.far_distance,
            clouds: options.clouds,
            particles: options.particles,
        }
    }

    /// These settings with the first `level` steps applied, cheapest loss of picture first.
    /// No step raises anything.
    fn reduced(self, level: usize) -> Self {
        let mut q = self;
        let floor = self.render_distance.min(MIN_DISTANCE);
        let distance = |chunks: u8| chunks.max(floor);
        for step in 0..level.min(STEPS) {
            match step {
                0 if q.particles == Particles::All => q.particles = Particles::Decreased,
                1 if q.clouds == Clouds::Fancy => q.clouds = Clouds::Fast,
                2 => {
                    q.far_distance = FAR_DISTANCES
                        .iter()
                        .copied()
                        .rev()
                        .find(|&chunks| chunks <= self.far_distance / 2)
                        .unwrap_or(0);
                }
                3 => q.render_scale = q.render_scale.min(90),
                4 => q.clouds = Clouds::Off,
                5 => q.far_distance = 0,
                6 => q.render_distance = distance(self.render_distance.saturating_sub(2)),
                7 => q.render_scale = q.render_scale.min(80),
                8 => q.render_distance = distance(self.render_distance.saturating_sub(4)),
                9 => q.particles = Particles::Minimal,
                10 => q.render_scale = q.render_scale.min(70),
                11 => q.render_distance = q.render_distance.min(distance(self.render_distance / 2)),
                12 => q.render_scale = q.render_scale.min(60),
                13 => q.render_scale = q.render_scale.min(50),
                _ => {}
            }
        }
        q
    }
}

/// The frame time to hold, or `None` when the mode is off. A frame limit or VSync below the
/// target lowers it, so that a limit is not mistaken for a slow machine.
pub fn target_frame_time(
    setting_fps: u8,
    fps_limit: Option<u32>,
    vsync_refresh_hz: Option<u32>,
    on_battery: bool,
) -> Option<Duration> {
    if setting_fps == 0 {
        return None;
    }
    let battery = on_battery.then_some(BATTERY_FPS);
    let fps = [fps_limit, vsync_refresh_hz, battery]
        .into_iter()
        .flatten()
        .fold(u32::from(setting_fps), u32::min)
        .max(1);
    Some(Duration::from_secs(1) / fps)
}

#[derive(Debug, Clone, Copy, Default)]
struct Window {
    time: Duration,
    frames: u32,
    slow: u32,
    busy: Duration,
    busy_frames: u32,
}

#[derive(Debug)]
pub struct AutoQuality {
    enabled: bool,
    level: usize,
    window: Window,
    bad: u32,
    good: u32,
    up_after: u32,
    since_up: Option<u32>,
    settling: bool,
}

impl Default for AutoQuality {
    fn default() -> Self {
        Self::new()
    }
}

impl AutoQuality {
    /// `MAKO_AUTO_QUALITY=0` turns the mode off whatever the options say.
    pub fn new() -> Self {
        Self::enabled(std::env::var_os("MAKO_AUTO_QUALITY").is_none_or(|v| v != "0"))
    }

    fn enabled(enabled: bool) -> Self {
        Self {
            enabled,
            level: 0,
            window: Window::default(),
            bad: 0,
            good: 0,
            up_after: UP_AFTER,
            since_up: None,
            settling: false,
        }
    }

    /// Call when frames stop saying anything about the settings: a menu, a lost focus, a world
    /// being loaded. The level stays.
    pub fn interrupt(&mut self) {
        self.window = Window::default();
        self.bad = 0;
        self.good = 0;
        self.settling = true;
    }

    /// These settings as the mode has lowered them now.
    pub fn current(&self, base: Quality) -> Quality {
        base.reduced(self.level)
    }

    /// Takes one drawn frame and returns what to draw the next one with. `interval` is the time
    /// since the previous frame; `busy` is the part of it spent working, if it is known.
    pub fn frame(
        &mut self,
        base: Quality,
        target: Option<Duration>,
        interval: Duration,
        busy: Option<Duration>,
    ) -> Quality {
        let Some(target) = target.filter(|_| self.enabled) else {
            if self.level != 0 {
                *self = Self::enabled(self.enabled);
            }
            return base;
        };
        if interval <= HITCH {
            let window = &mut self.window;
            window.time += interval;
            window.frames += 1;
            window.slow += u32::from(interval > target * 6 / 5);
            if let Some(busy) = busy {
                window.busy += busy;
                window.busy_frames += 1;
            }
            if window.time >= WINDOW {
                let window = std::mem::take(window);
                self.judge(base, target, window);
            }
        }
        self.current(base)
    }

    fn judge(&mut self, base: Quality, target: Duration, window: Window) {
        // The first window after a change holds the rebuilds that the change caused.
        if std::mem::take(&mut self.settling) {
            return;
        }
        if let Some(since) = &mut self.since_up {
            *since += 1;
        }
        let average = window.time / window.frames.max(1);
        let has_room =
            window.busy_frames == 0 || window.busy / window.busy_frames < target * 7 / 10;
        if average > target * 11 / 10 || window.slow * 4 > window.frames {
            self.good = 0;
            self.bad += 1;
            if self.bad >= BAD_WINDOWS {
                self.bad = 0;
                self.step_down(base);
            }
        } else if average <= target * 26 / 25 && window.slow * 20 <= window.frames && has_room {
            self.bad = 0;
            self.good += 1;
            if self.good >= self.up_after {
                self.good = 0;
                self.step_up(base);
            }
        } else {
            self.bad = 0;
            self.good = 0;
        }
    }

    /// Goes to the next level that changes something for these settings.
    fn step_down(&mut self, base: Quality) {
        let current = base.reduced(self.level);
        let Some(level) = (self.level + 1..=STEPS).find(|&l| base.reduced(l) != current) else {
            return;
        };
        self.level = level;
        if self.since_up.take().is_some_and(|n| n <= FAILED_WITHIN) {
            self.up_after = (self.up_after * 2).min(UP_AFTER_MAX);
        }
        self.settling = true;
    }

    fn step_up(&mut self, base: Quality) {
        if self.level == 0 {
            return;
        }
        let current = base.reduced(self.level);
        self.level = (0..self.level)
            .rev()
            .find(|&l| base.reduced(l) != current)
            .unwrap_or(0);
        self.since_up = Some(0);
        self.settling = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TARGET: Duration = Duration::from_millis(20);

    fn base() -> Quality {
        let mut quality = Quality::of(&GameOptions::default(), 12);
        quality.far_distance = 256;
        quality
    }

    fn run(auto: &mut AutoQuality, millis: u64, seconds: u64) -> Quality {
        let mut quality = base();
        for _ in 0..seconds * 1000 / millis {
            let interval = Duration::from_millis(millis);
            quality = auto.frame(base(), Some(TARGET), interval, None);
        }
        quality
    }

    #[test]
    fn every_step_only_lowers() {
        let mut low = base();
        low.render_scale = 50;
        low.render_distance = 3;
        low.particles = Particles::Minimal;
        low.clouds = Clouds::Off;
        low.far_distance = 0;
        assert_eq!(low.reduced(STEPS), low);
        let mut last = base();
        for level in 0..=STEPS {
            let q = base().reduced(level);
            assert!(q.render_scale <= last.render_scale);
            assert!(q.render_distance <= last.render_distance);
            assert!(q.far_distance <= last.far_distance);
            last = q;
        }
        assert_eq!((last.render_scale, last.render_distance), (50, 6));
    }

    #[test]
    fn slow_frames_step_down_and_fast_ones_step_back_slowly() {
        let mut auto = AutoQuality::enabled(true);
        assert_eq!(run(&mut auto, 40, 3), base());
        assert_ne!(run(&mut auto, 40, 3), base());
        let level = auto.level;
        run(&mut auto, 10, 10);
        assert_eq!(auto.level, level);
        assert_eq!(run(&mut auto, 10, 30), base());
    }

    #[test]
    fn a_failed_step_up_waits_longer_next_time() {
        let mut auto = AutoQuality::enabled(true);
        run(&mut auto, 40, 6);
        while auto.since_up.is_none() {
            run(&mut auto, 10, 2);
        }
        run(&mut auto, 40, 10);
        assert_eq!(auto.up_after, UP_AFTER * 2);
    }

    #[test]
    fn a_busy_frame_has_no_room_to_step_up() {
        let mut auto = AutoQuality::enabled(true);
        run(&mut auto, 40, 6);
        let level = auto.level;
        for _ in 0..3000 {
            auto.frame(base(), Some(TARGET), TARGET, Some(TARGET * 9 / 10));
        }
        assert_eq!(auto.level, level);
    }

    #[test]
    fn off_and_hitches_change_nothing() {
        let mut auto = AutoQuality::enabled(true);
        run(&mut auto, 600, 60);
        assert_eq!(auto.level, 0);
        run(&mut auto, 40, 6);
        assert_eq!(auto.frame(base(), None, TARGET, None), base());
        assert_eq!(auto.level, 0);
    }

    #[test]
    fn limits_below_the_target_lower_it() {
        let ms = |fps: u32| Some(Duration::from_secs(1) / fps);
        assert_eq!(target_frame_time(0, None, None, false), None);
        assert_eq!(target_frame_time(120, None, None, false), ms(120));
        assert_eq!(target_frame_time(120, Some(30), Some(60), false), ms(30));
        assert_eq!(target_frame_time(120, None, Some(75), false), ms(75));
        assert_eq!(target_frame_time(120, None, None, true), ms(60));
        assert_eq!(target_frame_time(30, None, None, true), ms(30));
    }
}
