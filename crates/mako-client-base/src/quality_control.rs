//! Runs the automatic quality mode from a game's frame loop: which frames count, and what frame
//! rate the limiter, the screen and the battery leave room for.

use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

use crate::auto_quality::{AutoQuality, Quality, target_frame_time};

/// A machine that is still building the first chunks of a world by then is slow, not loading.
const LOADING_AT_MOST: Duration = Duration::from_secs(15);
const SCREEN_EVERY: Duration = Duration::from_secs(10);
const POWER_EVERY: Duration = Duration::from_secs(30);

/// The frame that begins now.
#[derive(Debug, Clone, Copy)]
pub struct GameFrame {
    pub now: Instant,
    /// The time since the previous frame began.
    pub interval: Duration,
    /// The frame rate the player asked for, 0 for off.
    pub setting_fps: u8,
    pub fps_limit: Option<u32>,
    pub vsync: bool,
    pub in_world: bool,
    /// The player is playing: no menu is open and nothing slows the frames down on purpose.
    pub playing: bool,
    pub meshes_done: bool,
}

#[derive(Debug)]
pub struct QualityControl {
    auto: AutoQuality,
    measured: bool,
    /// When the world on the screen was entered.
    entered: Option<Instant>,
    loaded: bool,
    worked: Option<Duration>,
    screen: Option<(Instant, Option<u32>)>,
    power: Power,
}

impl QualityControl {
    /// `measured` is a run that measures the game or takes pictures of it: nothing is ever lowered.
    pub fn new(measured: bool) -> Self {
        Self {
            auto: AutoQuality::new(),
            measured,
            entered: None,
            loaded: false,
            worked: None,
            screen: None,
            power: Power::default(),
        }
    }

    pub fn is_measured(&self) -> bool {
        self.measured
    }

    /// Takes in the frame that begins now. `refresh_millihertz` asks the window for its monitor's
    /// refresh rate, and is called rarely.
    pub fn frame(
        &mut self,
        base: Quality,
        frame: GameFrame,
        refresh_millihertz: impl FnOnce() -> Option<u32>,
    ) {
        let worked = self.worked.take();
        if !frame.in_world {
            self.entered = None;
            self.loaded = false;
        }
        if self.measured || frame.setting_fps == 0 {
            self.auto.frame(base, None, frame.interval, None);
            return;
        }
        if frame.in_world {
            let entered = *self.entered.get_or_insert(frame.now);
            self.loaded |= frame.meshes_done
                || frame.now.saturating_duration_since(entered) >= LOADING_AT_MOST;
        }
        if !self.loaded || !frame.playing {
            self.auto.interrupt();
            return;
        }
        let refresh = if frame.vsync {
            self.refresh_hz(frame.now, refresh_millihertz)
        } else {
            None
        };
        let on_battery = self.power.on_battery(frame.now);
        let target = target_frame_time(frame.setting_fps, frame.fps_limit, refresh, on_battery);
        self.auto.frame(base, target, frame.interval, worked);
    }

    /// How long the frame that began last kept the game busy, without its waits.
    pub fn worked(&mut self, time: Duration) {
        self.worked = Some(time);
    }

    /// The frames around this moment say nothing about the settings: a resized window.
    pub fn interrupt(&mut self) {
        self.auto.interrupt();
    }

    /// What to draw with, given the player's settings. Outside a world those are drawn as they are.
    pub fn drawn(&self, base: Quality) -> Quality {
        if self.entered.is_some() {
            self.auto.current(base)
        } else {
            base
        }
    }

    fn refresh_hz(&mut self, now: Instant, ask: impl FnOnce() -> Option<u32>) -> Option<u32> {
        if let Some((at, hz)) = self.screen
            && now.saturating_duration_since(at) < SCREEN_EVERY
        {
            return hz;
        }
        // Rounded down, so that a 59.94 Hz screen is not asked for 60 frames.
        let hz = ask().map(|millihertz| (millihertz / 1000).max(1));
        self.screen = Some((now, hz));
        hz
    }
}

/// Whether the machine runs on its battery, asked now and then on a thread of its own.
#[derive(Debug, Default)]
struct Power {
    on_battery: bool,
    asked: Option<Instant>,
    answer: Option<Receiver<bool>>,
}

impl Power {
    fn on_battery(&mut self, now: Instant) -> bool {
        if let Some(answer) = &self.answer {
            match answer.try_recv() {
                Ok(on_battery) => {
                    self.on_battery = on_battery;
                    self.answer = None;
                }
                Err(TryRecvError::Disconnected) => self.answer = None,
                Err(TryRecvError::Empty) => {}
            }
        } else if self
            .asked
            .is_none_or(|at| now.saturating_duration_since(at) >= POWER_EVERY)
        {
            self.asked = Some(now);
            let (sender, receiver) = channel();
            let asking = std::thread::Builder::new()
                .name("mako-power".into())
                .spawn(move || {
                    let _ = sender.send(mako_sysmem::power::on_battery());
                });
            self.answer = asking.is_ok().then_some(receiver);
        }
        self.on_battery
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_options::GameOptions;

    const SLOW: Duration = Duration::from_millis(40);

    fn base() -> Quality {
        Quality::of(&GameOptions::default(), 12)
    }

    /// Draws slow frames for some seconds and returns what the last one is drawn with.
    fn run(
        control: &mut QualityControl,
        now: &mut Instant,
        seconds: u64,
        change: impl Fn(&mut GameFrame),
    ) -> Quality {
        for _ in 0..seconds * 25 {
            *now += SLOW;
            let mut frame = GameFrame {
                now: *now,
                interval: SLOW,
                setting_fps: 60,
                fps_limit: None,
                vsync: false,
                in_world: true,
                playing: true,
                meshes_done: true,
            };
            change(&mut frame);
            control.frame(base(), frame, || None);
        }
        control.drawn(base())
    }

    #[test]
    fn slow_play_lowers_the_picture_and_a_measured_run_never_does() {
        let mut now = Instant::now();
        let mut played = QualityControl::new(false);
        assert_ne!(run(&mut played, &mut now, 10, |_| {}), base());
        let mut measured = QualityControl::new(true);
        assert_eq!(run(&mut measured, &mut now, 60, |_| {}), base());
    }

    #[test]
    fn menus_and_loading_do_not_count() {
        let mut now = Instant::now();
        let mut control = QualityControl::new(false);
        let menu = |frame: &mut GameFrame| frame.playing = false;
        assert_eq!(run(&mut control, &mut now, 60, menu), base());
        let mut control = QualityControl::new(false);
        let loading = |frame: &mut GameFrame| frame.meshes_done = false;
        assert_eq!(run(&mut control, &mut now, 14, loading), base());
        assert_ne!(run(&mut control, &mut now, 20, loading), base());
    }

    #[test]
    fn a_slow_limit_or_screen_is_not_a_slow_machine() {
        let mut now = Instant::now();
        let mut control = QualityControl::new(false);
        let limited = |frame: &mut GameFrame| frame.fps_limit = Some(25);
        assert_eq!(run(&mut control, &mut now, 60, limited), base());
        let mut control = QualityControl::new(false);
        for _ in 0..1500 {
            now += SLOW;
            let frame = GameFrame {
                now,
                interval: SLOW,
                setting_fps: 60,
                fps_limit: None,
                vsync: true,
                in_world: true,
                playing: true,
                meshes_done: true,
            };
            control.frame(base(), frame, || Some(25_000));
        }
        assert_eq!(control.drawn(base()), base());
    }

    #[test]
    fn the_title_screen_and_a_mode_turned_off_draw_the_players_settings() {
        let mut now = Instant::now();
        let mut control = QualityControl::new(false);
        let low = run(&mut control, &mut now, 10, |_| {});
        assert_ne!(low, base());
        let title = |frame: &mut GameFrame| frame.in_world = false;
        assert_eq!(run(&mut control, &mut now, 1, title), base());
        assert_eq!(run(&mut control, &mut now, 1, |_| {}), low);
        let off = |frame: &mut GameFrame| frame.setting_fps = 0;
        assert_eq!(run(&mut control, &mut now, 1, off), base());
        assert_eq!(run(&mut control, &mut now, 1, |_| {}), base());
    }
}
