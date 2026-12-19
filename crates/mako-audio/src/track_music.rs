//! The background music rules of the modern game, run once per game tick:
//! which track applies, when the next one starts, and how the music volume
//! fades. It decides; the caller plays and stops the tracks.

const START_COUNTDOWN: i32 = 100;
const NOTHING_COUNTDOWN: i32 = 100;
const STOP_PENALTY: i32 = 100;
const FADE_IN_MIN: f32 = 0.0005;
const FADE_IN_MAX: f32 = 0.005;
const FADE_OUT_BLEND: f32 = 0.03;
const SNAP: f32 = 0.0001;
const CAP_DEFAULT: i32 = 24_000;
const CAP_FREQUENT: i32 = 12_000;
const CONSTANT_DELAY: i32 = 100;

/// A track a situation asks for: its sound event, the delay range in ticks
/// before the next one, and whether it cuts off a different track playing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Track {
    pub event: &'static str,
    pub min_delay: i32,
    pub max_delay: i32,
    pub replaces: bool,
}

impl Track {
    pub const fn new(event: &'static str, min_delay: i32, max_delay: i32, replaces: bool) -> Self {
        Self {
            event,
            min_delay,
            max_delay,
            replaces,
        }
    }

    pub const MENU: Self = Self::new("music.menu", 20, 600, true);
    pub const GAME: Self = Self::new("music.game", 12_000, 24_000, false);
    pub const CREATIVE: Self = Self::new("music.creative", 12_000, 24_000, false);
    pub const UNDERWATER: Self = Self::new("music.under_water", 12_000, 24_000, false);
    pub const END: Self = Self::new("music.end", 6_000, 24_000, true);
    pub const DRAGON: Self = Self::new("music.dragon", 0, 0, true);
    pub const CREDITS: Self = Self::new("music.credits", 0, 0, true);

    /// A track of a biome: the usual delays, never cuts off another.
    pub const fn biome(event: &'static str) -> Self {
        Self::new(event, 12_000, 24_000, false)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Frequency {
    #[default]
    Default,
    Frequent,
    Constant,
}

impl Frequency {
    pub fn from_index(index: i32) -> Self {
        match index {
            1 => Self::Frequent,
            2 => Self::Constant,
            _ => Self::Default,
        }
    }

    fn range(self, track: &Track) -> (i32, i32) {
        let cap = match self {
            Self::Default => CAP_DEFAULT,
            Self::Frequent => CAP_FREQUENT,
            Self::Constant => return (CONSTANT_DELAY, CONSTANT_DELAY),
        };
        (track.min_delay.min(cap), track.max_delay.min(cap))
    }

    fn cap(self) -> i32 {
        match self {
            Self::Default => CAP_DEFAULT,
            Self::Frequent => CAP_FREQUENT,
            Self::Constant => CONSTANT_DELAY,
        }
    }
}

/// What the caller does after a tick: stop the playing track, then start one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Outcome {
    pub stop: bool,
    pub start: Option<&'static str>,
}

impl Outcome {
    const STOP: Self = Self {
        stop: true,
        start: None,
    };
}

#[derive(Debug, Clone, Copy)]
pub struct TrackMusic {
    countdown: i32,
    playing: Option<&'static str>,
    gain: f32,
    frequency: Frequency,
}

impl Default for TrackMusic {
    fn default() -> Self {
        Self::new()
    }
}

impl TrackMusic {
    pub fn new() -> Self {
        Self {
            countdown: START_COUNTDOWN,
            playing: None,
            gain: 1.0,
            frequency: Frequency::Default,
        }
    }

    pub fn gain(&self) -> f32 {
        self.gain
    }

    /// Ticks left before the next track starts.
    pub fn wait(&self) -> i32 {
        self.countdown
    }

    pub fn playing(&self) -> Option<&'static str> {
        self.playing
    }

    /// Changes the frequency option: the wait is rolled again at once.
    pub fn set_frequency(
        &mut self,
        frequency: Frequency,
        wanted: Option<&Track>,
        roll: &mut impl FnMut(i32, i32) -> i32,
    ) {
        if frequency == self.frequency {
            return;
        }
        self.frequency = frequency;
        self.countdown = match wanted {
            Some(track) => {
                let (min, max) = frequency.range(track);
                roll(min, max)
            }
            None => frequency.cap(),
        };
    }

    /// The playing track was stopped from outside: leaving the world, a new
    /// world, the sound system stopping. A full wait starts again.
    pub fn stopped_outside(&mut self) {
        self.playing = None;
        self.countdown = i32::MAX;
    }

    /// A respawn into another dimension stops the track and delays the next.
    pub fn dimension_changed(&mut self) -> Outcome {
        let stop = self.playing.take().is_some();
        self.countdown = self.countdown.saturating_add(STOP_PENALTY);
        Outcome { stop, start: None }
    }

    fn fade(&mut self, target: f32) -> bool {
        if self.playing.is_none() || self.gain == target {
            return false;
        }
        if self.gain < target {
            self.gain = (self.gain + self.gain.clamp(FADE_IN_MIN, FADE_IN_MAX)).min(target);
        } else {
            self.gain = FADE_OUT_BLEND * target + (1.0 - FADE_OUT_BLEND) * self.gain;
            if (self.gain - target).abs() < SNAP || self.gain < target {
                self.gain = target;
            }
        }
        self.gain = self.gain.clamp(0.0, 1.0);
        if self.gain <= SNAP {
            self.playing = None;
            self.countdown = self.countdown.saturating_add(STOP_PENALTY);
            return true;
        }
        false
    }

    /// One game tick. `wanted` is what the situation asks for, `target_gain`
    /// the music volume of the place, `alive` whether the track started
    /// earlier still plays. `roll(min, max)` is a random integer in the range.
    pub fn tick(
        &mut self,
        wanted: Option<&Track>,
        target_gain: f32,
        alive: bool,
        roll: &mut impl FnMut(i32, i32) -> i32,
    ) -> Outcome {
        if self.playing.is_some() && !alive {
            self.playing = None;
        }
        if self.fade(target_gain) {
            return Outcome::STOP;
        }
        let Some(track) = wanted else {
            self.countdown = self.countdown.max(NOTHING_COUNTDOWN);
            return Outcome::default();
        };
        let mut outcome = Outcome::default();
        if let Some(event) = self.playing
            && track.replaces
            && track.event != event
        {
            self.playing = None;
            self.countdown = roll(0, track.min_delay / 2);
            outcome.stop = true;
        }
        let (min, max) = self.frequency.range(track);
        self.countdown = self.countdown.min(roll(min, max));
        if self.playing.is_none() {
            if self.countdown <= 0 {
                self.playing = Some(track.event);
                self.countdown = i32::MAX;
                outcome.start = Some(track.event);
                return outcome;
            }
            self.countdown -= 1;
        }
        outcome
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Lcg(u64);

    impl Lcg {
        fn roll(&mut self, min: i32, max: i32) -> i32 {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let span = (max - min + 1).max(1) as u64;
            min + ((self.0 >> 33) % span) as i32
        }
    }

    fn wait_until_start(track: &Track, seed: u64, frequency: Frequency) -> i32 {
        let mut rng = Lcg(seed);
        let mut music = TrackMusic::new();
        music.countdown = i32::MAX;
        music.set_frequency(frequency, Some(track), &mut |a, b| rng.roll(a, b));
        for tick in 1..200_000 {
            let action = music.tick(Some(track), 1.0, true, &mut |a, b| rng.roll(a, b));
            if action.start == Some(track.event) {
                return tick;
            }
        }
        panic!("never started");
    }

    #[test]
    fn the_first_game_track_waits_about_twelve_thousand_two_hundred_ticks() {
        let mut total = 0i64;
        let trials = 400;
        for seed in 0..trials {
            let wait = wait_until_start(&Track::GAME, seed + 1, Frequency::Default);
            assert!(wait >= 12_000 - 1, "{wait}");
            total += i64::from(wait);
        }
        let mean = total / trials as i64;
        assert!((12_100..=12_350).contains(&mean), "{mean}");
    }

    #[test]
    fn the_menu_track_starts_after_a_few_seconds() {
        let mut rng = Lcg(5);
        let mut music = TrackMusic::new();
        let mut started = None;
        for tick in 1..1000 {
            if music
                .tick(Some(&Track::MENU), 1.0, true, &mut |a, b| rng.roll(a, b))
                .start
                == Some("music.menu")
            {
                started = Some(tick);
                break;
            }
        }
        let tick = started.unwrap();
        assert!((20..=100).contains(&tick), "{tick}");
    }

    #[test]
    fn frequent_makes_ten_minutes_and_constant_five_seconds() {
        let wait = wait_until_start(&Track::GAME, 3, Frequency::Frequent);
        assert_eq!(wait, 12_000 + 1);
        let wait = wait_until_start(&Track::GAME, 3, Frequency::Constant);
        assert_eq!(wait, 100 + 1);
    }

    #[test]
    fn nothing_to_play_keeps_the_countdown_up() {
        let mut rng = Lcg(1);
        let mut music = TrackMusic::new();
        for _ in 0..500 {
            assert_eq!(
                music.tick(None, 1.0, true, &mut |a, b| rng.roll(a, b)),
                Outcome::default()
            );
        }
        assert!(music.countdown >= NOTHING_COUNTDOWN);
    }

    #[test]
    fn a_replacing_track_cuts_off_another_and_waits_up_to_half_its_minimum() {
        let mut rng = Lcg(2);
        let mut music = TrackMusic::new();
        music.playing = Some("music.game");
        music.countdown = i32::MAX;
        let action = music.tick(Some(&Track::DRAGON), 1.0, true, &mut |a, b| rng.roll(a, b));
        assert!(action.stop);
        assert_eq!(action.start, Some("music.dragon"));
        music.playing = Some("music.game");
        let action = music.tick(Some(&Track::END), 1.0, true, &mut |a, b| rng.roll(a, b));
        assert!(action.stop && action.start.is_none());
        assert!(music.playing().is_none());
        assert!(music.countdown <= 3000);
    }

    #[test]
    fn a_track_that_does_not_replace_leaves_the_playing_one_alone() {
        let mut rng = Lcg(2);
        let mut music = TrackMusic::new();
        music.playing = Some("music.game");
        music.countdown = i32::MAX;
        for _ in 0..50 {
            let action = music.tick(Some(&Track::CREATIVE), 1.0, true, &mut |a, b| {
                rng.roll(a, b)
            });
            assert_eq!(action, Outcome::default());
        }
        assert_eq!(music.playing(), Some("music.game"));
    }

    #[test]
    fn a_finished_track_is_forgotten_and_the_wait_rolls_again() {
        let mut rng = Lcg(2);
        let mut music = TrackMusic::new();
        music.playing = Some("music.game");
        music.countdown = i32::MAX;
        music.tick(Some(&Track::GAME), 1.0, false, &mut |a, b| rng.roll(a, b));
        assert!(music.playing().is_none());
        assert!((12_000..=24_000).contains(&music.countdown));
    }

    #[test]
    fn the_gain_fades_in_from_a_whisper_and_out_towards_zero() {
        let mut rng = Lcg(2);
        let mut music = TrackMusic::new();
        music.gain = 0.0;
        music.playing = Some("music.game");
        music.countdown = i32::MAX;
        music.tick(Some(&Track::GAME), 1.0, true, &mut |a, b| rng.roll(a, b));
        assert!((music.gain() - FADE_IN_MIN).abs() < 1e-9);
        let mut ticks = 1;
        while music.gain() < 1.0 {
            music.tick(Some(&Track::GAME), 1.0, true, &mut |a, b| rng.roll(a, b));
            ticks += 1;
            assert!(ticks < 2000);
        }
        assert!(ticks > 150, "{ticks}");
        let mut stops = 0;
        for _ in 0..400 {
            if music
                .tick(Some(&Track::GAME), 0.0, true, &mut |a, b| rng.roll(a, b))
                .stop
            {
                stops += 1;
            }
        }
        assert_eq!(stops, 1);
        assert!(music.playing().is_none());
        assert!(music.gain() <= SNAP);
    }

    #[test]
    fn leaving_the_world_starts_a_full_wait_again() {
        let mut rng = Lcg(2);
        let mut music = TrackMusic::new();
        music.playing = Some("music.menu");
        music.countdown = i32::MAX;
        music.stopped_outside();
        music.tick(Some(&Track::GAME), 1.0, true, &mut |a, b| rng.roll(a, b));
        assert!((11_990..=24_000).contains(&music.countdown));
    }

    #[test]
    fn the_frequency_option_maps_from_its_saved_index() {
        assert_eq!(Frequency::from_index(0), Frequency::Default);
        assert_eq!(Frequency::from_index(1), Frequency::Frequent);
        assert_eq!(Frequency::from_index(2), Frequency::Constant);
        assert_eq!(Frequency::from_index(9), Frequency::Default);
    }
}
