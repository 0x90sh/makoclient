//! A mouse that reports 8000 times a second sends Windows 8000 `WM_INPUT` messages a second. The
//! event loop made here takes the reports that are waiting out of the queue in one call, and the
//! game reads them with [`Motion::drain`]. Other systems deliver motion through winit as before.

use std::cell::RefCell;
use std::rc::Rc;

use winit::error::EventLoopError;
use winit::event_loop::EventLoop;

#[cfg(windows)]
mod windows;

/// Above this many reports between two drains the newest are added together.
#[cfg(any(windows, test))]
const LIMIT: usize = 4096;

#[derive(Debug, Default)]
struct Queue {
    waiting: Vec<(f64, f64)>,
    spare: Vec<(f64, f64)>,
}

impl Queue {
    #[cfg(any(windows, test))]
    fn push(&mut self, x: i32, y: i32) {
        if x == 0 && y == 0 {
            return;
        }
        let (x, y) = (f64::from(x), f64::from(y));
        let full = self.waiting.len() >= LIMIT;
        match self.waiting.last_mut() {
            Some(last) if full => {
                last.0 += x;
                last.1 += y;
            }
            _ => self.waiting.push((x, y)),
        }
    }
}

/// The motion taken out of the message queue and not yet read.
#[derive(Debug, Clone, Default)]
pub struct Motion(Rc<RefCell<Queue>>);

impl Motion {
    /// Calls `each` once per report, oldest first, with the delta winit would have given.
    pub fn drain(&self, mut each: impl FnMut((f64, f64))) {
        let mut reports = {
            let mut queue = self.0.borrow_mut();
            if queue.waiting.is_empty() {
                return;
            }
            let spare = std::mem::take(&mut queue.spare);
            std::mem::replace(&mut queue.waiting, spare)
        };
        for &delta in &reports {
            each(delta);
        }
        reports.clear();
        self.0.borrow_mut().spare = reports;
    }
}

/// The game's event loop and the motion it collects.
pub fn event_loop() -> Result<(EventLoop<()>, Motion), EventLoopError> {
    let motion = Motion::default();
    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut builder = EventLoop::builder();
    #[cfg(windows)]
    windows::hook(&mut builder, motion.clone());
    Ok((builder.build()?, motion))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(motion: &Motion) -> Vec<(f64, f64)> {
        let mut seen = Vec::new();
        motion.drain(|delta| seen.push(delta));
        seen
    }

    #[test]
    fn a_second_of_an_8000_hz_mouse_arrives_report_by_report_in_order() {
        let motion = Motion::default();
        let mut seen = Vec::new();
        for frame in 0..2000 {
            for report in 0..4 {
                motion.0.borrow_mut().push(frame * 4 + report + 1, -1);
            }
            seen.extend(read(&motion));
        }
        let sent: Vec<(f64, f64)> = (1..=8000).map(|x| (f64::from(x), -1.0)).collect();
        assert_eq!(seen, sent);
    }

    #[test]
    fn a_report_without_motion_is_dropped_as_winit_drops_it() {
        let motion = Motion::default();
        motion.0.borrow_mut().push(0, 0);
        assert!(read(&motion).is_empty());
    }

    #[test]
    fn a_long_stall_keeps_the_memory_bounded_and_the_total_exact() {
        let motion = Motion::default();
        for _ in 0..LIMIT + 100 {
            motion.0.borrow_mut().push(1, 2);
        }
        let seen = read(&motion);
        assert_eq!(seen.len(), LIMIT);
        let total = seen.iter().fold((0.0, 0.0), |a, d| (a.0 + d.0, a.1 + d.1));
        assert_eq!(total, ((LIMIT + 100) as f64, 2.0 * (LIMIT + 100) as f64));
    }
}
