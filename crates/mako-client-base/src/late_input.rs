//! With VSync the frame waits for the screen after it has read the mouse, so the picture shows a
//! turn that is up to one screen refresh old. This starts the frame later by the time it would
//! have waited, less a reserve, so the wait comes before the input and not after it. On Metal the
//! renderer does this itself by asking for the drawable early, and this holds nothing unless
//! `MAKO_EARLY_DRAWABLE=0` turns that off.

use std::time::{Duration, Instant};

/// Wait that stays behind the input, for a late timer and a frame with more work than the last.
const RESERVE: Duration = Duration::from_millis(2);
/// A shorter wait than this means the frame came too late to know how much time was left.
const LEAST_WAIT: Duration = Duration::from_micros(300);
/// The hold grows slowly, so the step between two frames stays even to the eye.
const GROWTH: Duration = Duration::from_micros(200);
const LONGEST: Duration = Duration::from_millis(50);
const WINDOW: usize = 32;

#[derive(Debug)]
pub struct LateInput {
    enabled: bool,
    /// When the loop was first free to start the next frame.
    free: Option<Instant>,
    held: Duration,
    hold: Duration,
    spare: [Duration; WINDOW],
    next: usize,
}

impl LateInput {
    /// `MAKO_LATE_INPUT=0` turns it off.
    pub fn from_env() -> Self {
        Self::new(std::env::var_os("MAKO_LATE_INPUT").is_none_or(|value| value != "0"))
    }

    pub fn new(enabled: bool) -> Self {
        Self {
            enabled,
            free: None,
            held: Duration::ZERO,
            hold: Duration::ZERO,
            spare: [Duration::ZERO; WINDOW],
            next: 0,
        }
    }

    /// When to start the next frame, or `None` for now.
    pub fn wait_until(&mut self, now: Instant) -> Option<Instant> {
        let start = *self.free.get_or_insert(now) + self.hold;
        (now < start).then_some(start)
    }

    pub fn begin(&mut self, now: Instant) {
        self.held = self
            .free
            .take()
            .map_or(Duration::ZERO, |free| now.saturating_duration_since(free));
    }

    /// The frame that began last waited `waited` for the screen; zero when there is no VSync or
    /// the renderer moves that wait itself.
    pub fn drawn(&mut self, waited: Duration) {
        let spare = if self.enabled && waited >= LEAST_WAIT {
            (self.held + waited).min(LONGEST)
        } else {
            Duration::ZERO
        };
        self.spare[self.next] = spare;
        self.next = (self.next + 1) % WINDOW;
        let least = self.spare.iter().min().copied().unwrap_or_default();
        self.hold = least.saturating_sub(RESERVE).min(self.hold + GROWTH);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const REFRESH: Duration = Duration::from_micros(16_667);

    /// Runs frames of `work` against a screen that frees an image every refresh, and returns the
    /// last wait behind the input.
    fn run(
        late: &mut LateInput,
        now: &mut Instant,
        screen: Instant,
        work: Duration,
        frames: u32,
    ) -> Duration {
        let mut waited = Duration::ZERO;
        for _ in 0..frames {
            if let Some(start) = late.wait_until(*now) {
                *now = start;
            }
            late.begin(*now);
            *now += work;
            let refreshes = now.duration_since(screen).as_nanos() / REFRESH.as_nanos() + 1;
            let shown = screen + REFRESH * u32::try_from(refreshes).unwrap();
            waited = shown - *now;
            *now = shown;
            late.drawn(waited);
        }
        waited
    }

    #[test]
    fn the_wait_moves_in_front_of_the_input_and_leaves_the_reserve() {
        let start = Instant::now();
        let (mut late, mut now) = (LateInput::new(true), start);
        let work = Duration::from_millis(3);
        assert!(run(&mut late, &mut now, start, work, 1) > Duration::from_millis(13));
        let waited = run(&mut late, &mut now, start, work, 200);
        assert!(
            waited.abs_diff(RESERVE) < Duration::from_micros(10),
            "{waited:?}"
        );
    }

    #[test]
    fn it_holds_nothing_until_a_whole_window_had_time_left() {
        let start = Instant::now();
        let (mut late, mut now) = (LateInput::new(true), start);
        run(
            &mut late,
            &mut now,
            start,
            Duration::from_millis(3),
            WINDOW as u32 - 1,
        );
        assert_eq!(late.hold, Duration::ZERO);
        run(&mut late, &mut now, start, Duration::from_millis(3), 2);
        assert!(late.hold > Duration::ZERO && late.hold <= GROWTH * 2);
    }

    #[test]
    fn a_frame_that_came_too_late_ends_the_hold_at_once() {
        let start = Instant::now();
        let (mut late, mut now) = (LateInput::new(true), start);
        run(&mut late, &mut now, start, Duration::from_millis(3), 200);
        assert!(late.hold > Duration::from_millis(10));
        late.wait_until(now);
        late.begin(now + late.hold);
        late.drawn(Duration::ZERO);
        assert_eq!(late.wait_until(now), None);
    }

    #[test]
    fn a_heavier_frame_shortens_the_hold_by_what_it_needs() {
        let start = Instant::now();
        let (mut late, mut now) = (LateInput::new(true), start);
        run(&mut late, &mut now, start, Duration::from_millis(3), 200);
        let before = late.hold;
        run(&mut late, &mut now, start, Duration::from_millis(4), 1);
        let shorter = before - late.hold;
        assert!(shorter.abs_diff(Duration::from_millis(1)) < Duration::from_micros(10));
    }

    #[test]
    fn switched_off_or_without_vsync_it_never_waits() {
        let start = Instant::now();
        let (mut off, mut now) = (LateInput::new(false), start);
        run(&mut off, &mut now, start, Duration::from_millis(3), 200);
        assert_eq!(off.hold, Duration::ZERO);
        let mut free = LateInput::new(true);
        for _ in 0..200 {
            assert_eq!(free.wait_until(now), None);
            free.begin(now);
            free.drawn(Duration::ZERO);
        }
    }
}
