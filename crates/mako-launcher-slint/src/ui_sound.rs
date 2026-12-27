//! The interface sounds of a `.makotheme` (click, hover, launch). The audio device is opened only while a theme
//! with sounds is shown and the launcher is not in light mode, and closed again when that stops. A device that
//! is missing or broken only logs once: the launcher stays silent.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use mako_audio::{Player, Sample};

const HOVER_GAP: Duration = Duration::from_millis(80);

/// The decoded sounds of the shown theme. A theme may have any of the three.
#[derive(Clone, Default)]
pub struct ThemeSounds {
    pub click: Option<Arc<Sample>>,
    pub hover: Option<Arc<Sample>>,
    pub launch: Option<Arc<Sample>>,
}

impl ThemeSounds {
    pub fn is_empty(&self) -> bool {
        self.click.is_none() && self.hover.is_none() && self.launch.is_none()
    }
}

#[derive(Clone, Copy)]
pub enum Cue {
    Click,
    Hover,
    Launch,
}

/// Lets at most one hover sound through per `HOVER_GAP`.
#[derive(Default)]
struct HoverGate(Option<Instant>);

impl HoverGate {
    fn allow(&mut self, now: Instant) -> bool {
        if self
            .0
            .is_some_and(|last| now.duration_since(last) < HOVER_GAP)
        {
            return false;
        }
        self.0 = Some(now);
        true
    }
}

fn gain(volume: u8) -> f32 {
    f32::from(volume.min(100)) / 100.0
}

struct State {
    sounds: Option<ThemeSounds>,
    light: bool,
    volume: u8,
    player: Option<Arc<Player>>,
    opening: bool,
    failed: bool,
    hover: HoverGate,
}

impl State {
    fn wanted(&self) -> bool {
        !self.light && self.volume > 0 && self.sounds.is_some()
    }
}

pub struct UiSounds {
    state: Mutex<State>,
    warned: AtomicBool,
    /// The window is hidden for the game: the device stays closed, so no audio thread runs beside it.
    hidden: AtomicBool,
    /// Counts hides and shows, so a late close does nothing after the window came back.
    hides: AtomicU64,
}

static CURRENT: OnceLock<Arc<UiSounds>> = OnceLock::new();

/// Closes the audio device while the window is hidden, after the launch sound has played.
pub fn window_hidden(hidden: bool) {
    if let Some(sounds) = CURRENT.get() {
        sounds.set_hidden(hidden);
    }
}

/// How long the device stays open after a hide: the launch sound and a little more.
fn close_delay(launch: Option<&Sample>) -> Duration {
    let seconds = launch.map_or(0.0, |sample| {
        let per_second = f64::from(sample.rate) * f64::from(sample.channels);
        sample.data.len() as f64 / per_second.max(1.0)
    });
    Duration::from_secs_f64(seconds.min(10.0) + 0.5)
}

/// The launch sound, for the code that starts the game.
pub fn launch() {
    if let Some(sounds) = CURRENT.get() {
        sounds.play(Cue::Launch);
    }
}

impl UiSounds {
    pub fn new(light: bool, volume: u8) -> Arc<Self> {
        let sounds = Arc::new(Self {
            state: Mutex::new(State {
                sounds: None,
                light,
                volume,
                player: None,
                opening: false,
                failed: false,
                hover: HoverGate::default(),
            }),
            warned: AtomicBool::new(false),
            hidden: AtomicBool::new(false),
            hides: AtomicU64::new(0),
        });
        let _ = CURRENT.set(sounds.clone());
        sounds
    }

    pub fn set_sounds(self: &Arc<Self>, sounds: Option<ThemeSounds>) {
        self.update(|state| state.sounds = sounds.filter(|sounds| !sounds.is_empty()));
    }

    pub fn set_light(self: &Arc<Self>, light: bool) {
        self.update(|state| state.light = light);
    }

    pub fn set_volume(self: &Arc<Self>, volume: u8) {
        self.update(|state| state.volume = volume);
    }

    fn set_hidden(self: &Arc<Self>, hidden: bool) {
        let turn = self.hides.fetch_add(1, Ordering::SeqCst) + 1;
        if !hidden {
            self.hidden.store(false, Ordering::SeqCst);
            self.update(|_| {});
            return;
        }
        let delay = self.state.lock().map_or(Duration::ZERO, |state| {
            close_delay(state.sounds.as_ref().and_then(|s| s.launch.as_deref()))
        });
        let this = self.clone();
        std::thread::spawn(move || {
            std::thread::sleep(delay);
            if this.hides.load(Ordering::SeqCst) == turn {
                this.hidden.store(true, Ordering::SeqCst);
                this.update(|_| {});
            }
        });
    }

    fn update(self: &Arc<Self>, change: impl FnOnce(&mut State)) {
        let Ok(mut state) = self.state.lock() else {
            return;
        };
        change(&mut state);
        if !state.wanted() || self.hidden.load(Ordering::SeqCst) {
            state.player = None;
            state.failed = false;
            return;
        }
        if let Some(player) = &state.player {
            player.set_volume(gain(state.volume));
        } else if !state.opening && !state.failed {
            state.opening = true;
            let this = self.clone();
            let volume = gain(state.volume);
            std::thread::spawn(move || this.finish_open(Player::open(volume)));
        }
    }

    fn finish_open(&self, opened: Result<Player, String>) {
        let Ok(mut state) = self.state.lock() else {
            return;
        };
        state.opening = false;
        match opened {
            Ok(player) if state.wanted() && !self.hidden.load(Ordering::SeqCst) => {
                player.set_volume(gain(state.volume));
                state.player = Some(Arc::new(player));
            }
            Ok(_) => {}
            Err(error) => {
                state.failed = true;
                if !self.warned.swap(true, Ordering::Relaxed) {
                    log::warn!("launcher sounds are off: {error}");
                }
            }
        }
    }

    pub fn play(&self, cue: Cue) {
        let Ok(mut state) = self.state.lock() else {
            return;
        };
        if matches!(cue, Cue::Hover) && !state.hover.allow(Instant::now()) {
            return;
        }
        let (Some(player), Some(sounds)) = (&state.player, &state.sounds) else {
            return;
        };
        let sample = match cue {
            Cue::Click => &sounds.click,
            Cue::Hover => &sounds.hover,
            Cue::Launch => &sounds.launch,
        };
        if let Some(sample) = sample {
            player.play(sample.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sounds(click: bool) -> Option<ThemeSounds> {
        let sample = Arc::new(Sample {
            rate: 8_000,
            channels: 1,
            data: vec![0; 8],
        });
        Some(ThemeSounds {
            click: click.then_some(sample),
            ..ThemeSounds::default()
        })
    }

    fn state(light: bool, volume: u8, with: bool) -> State {
        State {
            sounds: if with { sounds(true) } else { None },
            light,
            volume,
            player: None,
            opening: false,
            failed: false,
            hover: HoverGate::default(),
        }
    }

    #[test]
    fn hover_sounds_are_rate_limited() {
        let start = Instant::now();
        let mut gate = HoverGate::default();
        assert!(gate.allow(start));
        assert!(!gate.allow(start + Duration::from_millis(79)));
        assert!(gate.allow(start + Duration::from_millis(80)));
        assert!(!gate.allow(start + Duration::from_millis(100)));
    }

    #[test]
    fn the_device_is_wanted_only_with_sounds_sound_on_and_no_light_mode() {
        assert!(state(false, 60, true).wanted());
        assert!(!state(true, 60, true).wanted());
        assert!(!state(false, 0, true).wanted());
        assert!(!state(false, 60, false).wanted());
    }

    #[test]
    fn a_theme_without_sound_files_counts_as_silent() {
        assert!(ThemeSounds::default().is_empty());
        assert!(!sounds(true).unwrap().is_empty());
        assert!(sounds(false).unwrap().is_empty());
    }

    #[test]
    fn volume_maps_to_a_gain_and_clamps() {
        assert_eq!(gain(0), 0.0);
        assert_eq!(gain(60), 0.6);
        assert_eq!(gain(250), 1.0);
    }

    #[test]
    fn playing_without_a_device_does_nothing() {
        let silent = Arc::new(UiSounds {
            state: Mutex::new(state(false, 60, true)),
            warned: AtomicBool::new(false),
            hidden: AtomicBool::new(false),
            hides: AtomicU64::new(0),
        });
        silent.play(Cue::Click);
        silent.play(Cue::Hover);
        silent.play(Cue::Launch);
        silent.finish_open(Err("no device".into()));
        silent.finish_open(Err("still no device".into()));
        let failed = silent.state.lock().is_ok_and(|state| state.failed);
        assert!(failed);
    }
}
