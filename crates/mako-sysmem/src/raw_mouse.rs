//! Raw mouse input on Windows, read in batches. A gaming mouse sends up to 8000 reports a second and each one is a
//! message of its own. Here the first message brings along all reports that wait behind it, and the game takes the
//! sum of the counts.

use std::cell::RefCell;
use std::time::{Duration, Instant};

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::hook;

/// `RIM_TYPEMOUSE`.
const MOUSE: u32 = 0;
/// `MOUSE_MOVE_ABSOLUTE`: the report holds a position. Tablets, remote desktops and virtual machines send these.
const ABSOLUTE: u16 = 1;
/// `MOUSE_VIRTUAL_DESKTOP`: the position is on all screens together instead of the main one.
const ALL_SCREENS: u16 = 2;
/// Positions go from 0 to this, whatever the size of the screen.
const POSITION_RANGE: i64 = 65_535;
/// A pen set down in another place is not a movement. No hand moves this part of the screen between two reports.
const JUMP: i64 = 4;
/// A hover can make the game want a frame sooner than it said, so no pause lasts longer than this.
const LONGEST_PAUSE: Duration = Duration::from_millis(4);

/// Reports as 64-bit Windows lays them out, in words of eight bytes: `RAWINPUTHEADER`, then `RAWMOUSE`.
const HEADER_WORDS: usize = 3;
const REPORT_WORDS: usize = 6;

/// What the mouse did since the game last asked. The message hook fills it and the game empties it, both on the
/// thread of the event loop.
#[derive(Debug, Default)]
pub struct RawMouse {
    state: RefCell<State>,
}

#[derive(Debug, Default)]
struct State {
    moved: (i64, i64),
    /// The last place of a device that reports positions, in pixels.
    place: Option<(i64, i64)>,
    next_frame: Option<Instant>,
    /// The game already knows of a movement for the next frame.
    told: bool,
}

impl RawMouse {
    /// The counts since the last call, `None` when the mouse stayed where it was.
    pub fn take(&self) -> Option<(f64, f64)> {
        let mut state = self.state.borrow_mut();
        let (x, y) = std::mem::take(&mut state.moved);
        if (x, y) == (0, 0) {
            return None;
        }
        state.told = true;
        Some((x as f64, y as f64))
    }

    /// When the game starts its next frame, `None` for at once. Until then the reports may pile up in the queue
    /// instead of waking the thread one by one.
    pub fn next_frame(&self, at: Option<Instant>) {
        let mut state = self.state.borrow_mut();
        if state.next_frame != at {
            state.next_frame = at;
            state.told = false;
        }
    }

    /// How long the reports may pile up now. The first movement for a frame goes to the game without a pause:
    /// the input delay is measured from there.
    fn pause(&self, now: Instant) -> Option<Duration> {
        let state = self.state.borrow();
        let left = state
            .next_frame
            .filter(|_| state.told)?
            .checked_duration_since(now)?;
        Some(left.min(LONGEST_PAUSE))
    }

    /// Adds the `count` reports at the start of `words` and returns how many words they take. `screen` gives the
    /// size of all screens together or of the main one.
    fn add(&self, words: &[u64], count: u32, screen: impl Fn(bool) -> (i32, i32)) -> usize {
        let mut state = self.state.borrow_mut();
        let mut used = 0;
        for _ in 0..count {
            let report = words.get(used..).unwrap_or_default();
            let Some(&head) = report.first() else {
                break;
            };
            let size = ((head >> 32) as usize).div_ceil(8);
            if size < HEADER_WORDS {
                break;
            }
            if is_mouse(head)
                && let Some(&[flags, x, y]) = report.get(HEADER_WORDS..REPORT_WORDS)
            {
                let (flags, x, y) = (flags as u16, (x >> 32) as i32, y as i32);
                if flags & ABSOLUTE == 0 {
                    state.moved.0 += i64::from(x);
                    state.moved.1 += i64::from(y);
                } else {
                    state.move_to((x, y), screen(flags & ALL_SCREENS != 0));
                }
            }
            used += size;
        }
        used
    }
}

impl State {
    fn move_to(&mut self, (x, y): (i32, i32), (width, height): (i32, i32)) {
        let (width, height) = (i64::from(width), i64::from(height));
        let to = (
            i64::from(x) * width / POSITION_RANGE,
            i64::from(y) * height / POSITION_RANGE,
        );
        let Some(from) = self.place.replace(to) else {
            return;
        };
        let (x, y) = (to.0 - from.0, to.1 - from.1);
        if x.abs() <= width / JUMP && y.abs() <= height / JUMP {
            self.moved.0 += x;
            self.moved.1 += y;
        }
    }
}

/// Whether the report that starts with this word comes from a mouse.
fn is_mouse(head: u64) -> bool {
    head as u32 == MOUSE
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEFT_DOWN: u16 = 1;

    /// A report by the byte offsets of `RAWINPUT` on 64-bit Windows.
    fn report(kind: u32, size: u32, fields: &[(usize, &[u8])]) -> Vec<u64> {
        let mut bytes = vec![0; (size as usize).next_multiple_of(8)];
        bytes[..4].copy_from_slice(&kind.to_le_bytes());
        bytes[4..8].copy_from_slice(&size.to_le_bytes());
        // The device handle and `wParam` are not looked at.
        bytes[8..24].fill(0xAB);
        for (offset, value) in fields {
            bytes[24 + offset..24 + offset + value.len()].copy_from_slice(value);
        }
        bytes
            .as_chunks::<8>()
            .0
            .iter()
            .map(|word| u64::from_le_bytes(*word))
            .collect()
    }

    fn mouse(flags: u16, buttons: u16, x: i32, y: i32) -> Vec<u64> {
        report(
            MOUSE,
            48,
            &[
                (0, &flags.to_le_bytes()),
                (4, &buttons.to_le_bytes()),
                (6, &120u16.to_le_bytes()),
                (8, &7u32.to_le_bytes()),
                (12, &x.to_le_bytes()),
                (16, &y.to_le_bytes()),
                (20, &9u32.to_le_bytes()),
            ],
        )
    }

    fn key() -> Vec<u64> {
        report(1, 40, &[(0, &[0xFF; 16])])
    }

    fn add(raw: &RawMouse, reports: &[Vec<u64>]) -> usize {
        let count = reports.len() as u32;
        raw.add(&reports.concat(), count, |all| {
            if all { (3840, 1080) } else { (1920, 1080) }
        })
    }

    #[test]
    fn a_batch_gives_the_sum_of_its_counts_once() {
        let raw = RawMouse::default();
        let batch = [
            mouse(0, 0, 3, -1),
            mouse(0, LEFT_DOWN, -10, 4),
            mouse(0, LEFT_DOWN, 0, 0),
            mouse(0, 0, 2, -9),
        ];
        assert_eq!(add(&raw, &batch), 24);
        assert_eq!(raw.take(), Some((-5.0, -6.0)));
        assert_eq!(raw.take(), None);
        assert_eq!(add(&raw, &[mouse(0, 0, 1, 0)]), 6);
        assert_eq!(add(&raw, &[mouse(0, 0, 1, 0)]), 6);
        assert_eq!(raw.take(), Some((2.0, 0.0)));
    }

    #[test]
    fn a_second_of_the_largest_counts_does_not_overflow() {
        let raw = RawMouse::default();
        let batch = vec![mouse(0, 0, i32::MAX, i32::MIN); 8000];
        assert_eq!(add(&raw, &batch), 48_000);
        let expected = (f64::from(i32::MAX) * 8000.0, f64::from(i32::MIN) * 8000.0);
        assert_eq!(raw.take(), Some(expected));
    }

    #[test]
    fn keys_and_other_devices_between_two_movements_are_skipped() {
        let raw = RawMouse::default();
        let other = report(2, 45, &[(0, &[0xFF; 21])]);
        let batch = [mouse(0, 0, 1, 2), key(), other, mouse(0, 0, 10, 20)];
        assert_eq!(add(&raw, &batch), 6 + 5 + 6 + 6);
        assert_eq!(raw.take(), Some((11.0, 22.0)));
        assert!(is_mouse(mouse(0, 0, 0, 0)[0]));
        assert!(!is_mouse(key()[0]));
    }

    #[test]
    fn reading_stops_at_the_end_of_the_buffer_and_at_a_broken_size() {
        let raw = RawMouse::default();
        let whole = mouse(0, 0, 5, 5);
        assert_eq!(raw.add(&whole, 3, |_| (1920, 1080)), 6);
        assert_eq!(raw.take(), Some((5.0, 5.0)));
        raw.add(&whole[..5], 1, |_| (1920, 1080));
        assert_eq!(raw.take(), None);
        assert_eq!(raw.add(&[0; 6], 1, |_| (1920, 1080)), 0);
        assert_eq!(raw.take(), None);
    }

    #[test]
    fn positions_turn_into_the_pixels_between_them() {
        let raw = RawMouse::default();
        let at = |x: i64, y: i64, width: i64| {
            // Rounded up, so that the division in `move_to` gives the pixel back.
            let units = |pixel: i64, size: i64| (pixel * POSITION_RANGE + size - 1) / size;
            (units(x, width) as i32, units(y, 1080) as i32)
        };
        let main = |x, y| {
            let (x, y) = at(x, y, 1920);
            mouse(ABSOLUTE, 0, x, y)
        };
        assert_eq!(add(&raw, &[main(960, 540)]), 6);
        assert_eq!(raw.take(), None, "the first position is no movement");
        add(&raw, &[main(963, 540), main(970, 530)]);
        assert_eq!(raw.take(), Some((10.0, -10.0)));
        add(&raw, &[main(970, 530)]);
        assert_eq!(raw.take(), None);
        add(&raw, &[main(100, 530)]);
        assert_eq!(raw.take(), None, "the pen was set down elsewhere");
        add(&raw, &[main(101, 531), mouse(0, 0, 1, 1)]);
        assert_eq!(raw.take(), Some((2.0, 2.0)));

        let wide = |x, y| {
            let (x, y) = at(x, y, 3840);
            mouse(ABSOLUTE | ALL_SCREENS, 0, x, y)
        };
        let raw = RawMouse::default();
        add(&raw, &[wide(3000, 10), wide(3005, 11)]);
        assert_eq!(raw.take(), Some((5.0, 1.0)));
    }

    #[test]
    fn reports_pile_up_until_the_next_frame_once_the_game_knows_of_a_movement() {
        let raw = RawMouse::default();
        let start = Instant::now();
        let ms = Duration::from_millis;
        assert_eq!(raw.pause(start), None);
        raw.next_frame(Some(start + ms(5)));
        add(&raw, &[mouse(0, 0, 1, 0)]);
        assert_eq!(raw.pause(start), None);
        assert!(raw.take().is_some());
        raw.next_frame(Some(start + ms(5)));
        assert_eq!(raw.pause(start), Some(LONGEST_PAUSE));
        assert_eq!(raw.pause(start + ms(3)), Some(ms(2)));
        assert_eq!(raw.pause(start + ms(6)), None);
        raw.next_frame(None);
        assert_eq!(raw.pause(start + ms(1)), None);
        raw.next_frame(Some(start + ms(10)));
        assert_eq!(raw.pause(start + ms(6)), None);
    }
}
