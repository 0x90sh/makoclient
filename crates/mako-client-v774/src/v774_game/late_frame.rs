//! The wait between the ticks of a frame and its picture.
//!
//! The ticks run as soon as the loop is free, so what they send goes out when it did without this
//! wait. Only the picture waits: with VSync until shortly before the screen is ready for it
//! ([`LateInput`]), and without VSync while it would come too early to be shown. Then the view
//! turns by what the mouse did meanwhile and the picture is drawn. Everything else that arrives
//! during the wait stays in a queue until the picture is drawn, as it stayed in the queue of the
//! system while the frame waited for the screen.

use std::time::{Duration, Instant};

use mako_client_base::late_input::LateInput;
use winit::event::WindowEvent;
use winit::event_loop::ControlFlow;

/// `T` is what the ticks of a frame leave for its picture.
pub struct LateFrame<T> {
    input: LateInput,
    waiting: Option<Waiting<T>>,
    events: Vec<WindowEvent>,
}

struct Waiting<T> {
    ticked: T,
    since: Instant,
    next_tick: Option<Instant>,
}

impl<T> LateFrame<T> {
    pub fn new(input: LateInput) -> Self {
        Self {
            input,
            waiting: None,
            events: Vec::new(),
        }
    }

    /// The loop is free for the next frame, and its ticks run now.
    pub fn begin(&mut self, now: Instant) {
        self.input.wait_until(now);
    }

    /// Takes what the ticks left and gives it back when the picture can be drawn at once.
    /// `too_early` says that the picture would not be shown. A tick that is due by then goes first:
    /// that wait is not one for the screen, so it would only make the tick late.
    pub fn hold(
        &mut self,
        now: Instant,
        ticked: T,
        next_tick: Option<Instant>,
        too_early: impl FnOnce(Instant) -> bool,
    ) -> Option<T> {
        if self.pause(now, next_tick, too_early).is_none() {
            self.input.begin(now);
            return Some(ticked);
        }
        self.waiting = Some(Waiting {
            ticked,
            since: now,
            next_tick,
        });
        None
    }

    /// Whether the ticks of a frame ran and its picture is still to come.
    pub fn waits(&self) -> bool {
        self.waiting.is_some()
    }

    /// What the event loop should do until the picture, or `None` to draw it now.
    pub fn wait(
        &mut self,
        now: Instant,
        too_early: impl FnOnce(Instant) -> bool,
    ) -> Option<ControlFlow> {
        let next_tick = self.waiting.as_ref()?.next_tick;
        self.pause(now, next_tick, too_early)
    }

    fn pause(
        &mut self,
        now: Instant,
        next_tick: Option<Instant>,
        too_early: impl FnOnce(Instant) -> bool,
    ) -> Option<ControlFlow> {
        if let Some(start) = self.input.wait_until(now) {
            return Some(ControlFlow::WaitUntil(start));
        }
        let ticks_wait = next_tick.is_none_or(|tick| now < tick);
        (ticks_wait && too_early(now)).then_some(ControlFlow::Poll)
    }

    /// Ends the wait: what the ticks left, and how long it lay here.
    pub fn resume(&mut self, now: Instant) -> Option<(T, Duration)> {
        let waiting = self.waiting.take()?;
        self.input.begin(now);
        Some((waiting.ticked, now.saturating_duration_since(waiting.since)))
    }

    /// See [`LateInput::drawn`].
    pub fn drawn(&mut self, waited: Duration) {
        self.input.drawn(waited);
    }

    /// Keeps an event while a picture waits and gives it back otherwise. Closing the window never
    /// waits: the system may give a window that is not seen no picture to draw.
    pub fn queue(&mut self, event: WindowEvent) -> Option<WindowEvent> {
        let at_once = matches!(
            event,
            WindowEvent::RedrawRequested | WindowEvent::CloseRequested
        );
        if at_once || !self.waits() {
            return Some(event);
        }
        self.events.push(event);
        None
    }

    /// The events that came during the wait, in their order.
    pub fn queued(&mut self) -> Vec<WindowEvent> {
        std::mem::take(&mut self.events)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mako_render::pacing::PresentPacer;

    const TICK: Duration = Duration::from_millis(50);
    const TICKS: Duration = us(300);

    const fn us(micros: u64) -> Duration {
        Duration::from_micros(micros)
    }

    /// What a run of the loop did, in time since its start.
    #[derive(Default)]
    struct Run {
        ticks: Vec<Duration>,
        /// From reading the mouse to the picture on the screen.
        ages: Vec<Duration>,
        drawn: u32,
        shown: u32,
    }

    /// The loop of the game: ticks, the wait, the mouse, the picture. `wait` is false for the loop
    /// as it was without the wait.
    struct Loop {
        start: Instant,
        now: Instant,
        end: Instant,
        next_tick: Instant,
        frame: LateFrame<()>,
        run: Run,
    }

    impl Loop {
        fn new(wait: bool, length: Duration) -> Self {
            let start = Instant::now();
            Self {
                start,
                now: start,
                end: start + length,
                next_tick: start + TICK,
                frame: LateFrame::new(LateInput::new(wait)),
                run: Run::default(),
            }
        }

        fn ticks(&mut self) {
            self.frame.begin(self.now);
            while self.next_tick <= self.now {
                self.run.ticks.push(self.now - self.start);
                self.next_tick += TICK;
            }
            self.now += TICKS;
        }
    }

    /// With VSync: the screen takes one picture every `refresh`, and the loop waits for it.
    fn with_vsync(wait: bool, refresh: Duration, work: impl Fn(u32) -> Duration) -> Run {
        let mut game = Loop::new(wait, Duration::from_secs(8));
        let mut frame = 0;
        while game.now < game.end {
            game.ticks();
            if game.frame.hold(game.now, (), None, |_| false).is_none() {
                while let Some(ControlFlow::WaitUntil(at)) = game.frame.wait(game.now, |_| false) {
                    game.now = at;
                }
                assert!(game.frame.resume(game.now).is_some());
            }
            let read = game.now;
            game.now += work(frame);
            let past = game.now.duration_since(game.start).as_nanos() / refresh.as_nanos();
            let shown = game.start + refresh * (u32::try_from(past).unwrap() + 1);
            game.frame.drawn(shown - game.now);
            game.now = shown;
            game.run.ages.push(shown - read);
            frame += 1;
        }
        game.run
    }

    /// Without VSync: the renderer shows a picture only when the last one is long enough ago.
    fn without_vsync(wait: bool, work: Duration) -> Run {
        let mut pacer = PresentPacer::new(Some(60_000), true);
        let mut game = Loop::new(wait, Duration::from_secs(2));
        while game.now < game.end {
            game.ticks();
            let next = Some(game.next_tick);
            let early = |pacer: &mut PresentPacer, now| wait && pacer.hold(now).is_some();
            let held = game
                .frame
                .hold(game.now, (), next, |now| early(&mut pacer, now));
            if held.is_none() {
                while let Some(flow) = game.frame.wait(game.now, |now| early(&mut pacer, now)) {
                    assert_eq!(flow, ControlFlow::Poll);
                    game.now += us(1);
                }
                assert!(game.frame.resume(game.now).is_some());
            }
            pacer.reached(game.now);
            if pacer.due(game.now) {
                pacer.presented(game.now);
                game.run.shown += 1;
            }
            game.now += work;
            game.frame.drawn(Duration::ZERO);
            game.run.drawn += 1;
        }
        game.run
    }

    fn average(times: &[Duration]) -> Duration {
        times.iter().sum::<Duration>() / u32::try_from(times.len()).unwrap()
    }

    #[test]
    fn with_vsync_the_mouse_is_read_later_and_every_tick_runs_when_it_did() {
        for (refresh, work) in [(16_667, 3_000), (16_667, 9_000), (6_944, 2_000)] {
            let (refresh, work) = (us(refresh), us(work));
            let before = with_vsync(false, refresh, |_| work);
            let after = with_vsync(true, refresh, |_| work);
            assert_eq!(before.ticks, after.ticks);
            assert_eq!(before.ages.len(), after.ages.len());
            let settled = after.ages.len() / 2;
            assert_eq!(average(&before.ages[settled..]), refresh - TICKS);
            assert!(average(&after.ages[settled..]) <= work + us(2_010));
        }
    }

    #[test]
    fn frames_of_uneven_work_do_not_miss_the_screen_more_often() {
        let refresh = us(16_667);
        let work = |frame: u32| us(3_000 + u64::from(frame * 7 % 11) * 150);
        let before = with_vsync(false, refresh, work);
        let after = with_vsync(true, refresh, work);
        assert_eq!(before.ticks, after.ticks);
        assert_eq!(before.ages.len(), after.ages.len());
    }

    #[test]
    fn without_vsync_more_pictures_are_shown_and_no_tick_waits_for_one() {
        let work = us(80);
        let before = without_vsync(false, work);
        let after = without_vsync(true, work);
        assert!(before.drawn > before.shown);
        assert!(after.drawn < before.drawn);
        assert!(after.shown > before.shown);
        assert_eq!(before.ticks.len(), after.ticks.len());
        let late = |run: &Run| {
            let ticks = run.ticks.iter().zip(1..);
            ticks.map(|(&at, n)| at - TICK * n).max().unwrap()
        };
        let frame = work + TICKS;
        assert!(late(&before) <= frame);
        assert!(late(&after) <= frame + us(1), "{:?}", late(&after));
    }

    #[test]
    fn a_tick_that_is_due_ends_the_wait_for_a_present_only() {
        let start = Instant::now();
        let mut frame = LateFrame::new(LateInput::new(true));
        frame.begin(start);
        let tick = Some(start + us(100));
        assert_eq!(frame.hold(start, 1, tick, |_| true), None);
        let poll = Some(ControlFlow::Poll);
        assert_eq!(frame.wait(start + us(99), |_| true), poll);
        assert_eq!(frame.wait(start + us(100), |_| true), None);
        assert_eq!(frame.resume(start + us(100)), Some((1, us(100))));
        assert!(!frame.waits());
        assert_eq!(frame.resume(start + us(100)), None);
        frame.begin(start + us(200));
        assert_eq!(frame.hold(start + us(200), 2, tick, |_| true), Some(2));
    }

    #[test]
    fn events_wait_for_the_picture_in_their_order() {
        let start = Instant::now();
        let mut frame = LateFrame::new(LateInput::new(true));
        let events = [WindowEvent::Focused(false), WindowEvent::Focused(true)];
        assert_eq!(frame.queue(events[0].clone()), Some(events[0].clone()));
        frame.begin(start);
        assert_eq!(frame.hold(start, (), None, |_| true), None);
        for event in &events {
            assert_eq!(frame.queue(event.clone()), None);
        }
        for event in [WindowEvent::RedrawRequested, WindowEvent::CloseRequested] {
            assert_eq!(frame.queue(event.clone()), Some(event));
        }
        assert!(frame.resume(start).is_some());
        assert_eq!(frame.queued(), events);
        assert_eq!(frame.queued(), []);
    }
}
