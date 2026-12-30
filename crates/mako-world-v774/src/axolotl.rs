//! What an axolotl does: it plays dead, is in the water, stands on the ground, moves. Each comes and goes
//! within ten ticks, and its pose is mixed out of them. Read off the recorded render states of
//! `1.21.11-model-mobs` (oracle runs 52115108719 and 52117287179, 1,848 frames).

use std::f32::consts::PI;

/// How many ticks each of them takes to come or go.
const TICKS: u8 = 10;

/// The walk speed up to which it stands still. After its last step the recorded speed fell to 0.6 of itself a
/// tick; at 0.0000155 it still moved and at 0.0000093 no longer (`1.21.11-shots-axolotl/ax_stop`, oracle run
/// 52328175524).
pub(crate) const STILL_LEGS: f32 = 0.00001;

/// How far each has come, 0 to 1.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct AxolotlMood {
    pub dead: f32,
    pub water: f32,
    pub ground: f32,
    pub moving: f32,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Axolotl {
    now: [u8; 4],
    before: [u8; 4],
    /// Whether it walked in the last tick: moving begins one tick after the steps.
    walked: bool,
}

impl Axolotl {
    pub(crate) fn tick(&mut self, plays_dead: bool, wet: bool, on_ground: bool, walks: bool) {
        self.before = self.now;
        let moved = std::mem::replace(&mut self.walked, walks);
        let on = [
            plays_dead,
            wet && !plays_dead,
            on_ground && !wet && !plays_dead,
            moved,
        ];
        for (ticks, on) in self.now.iter_mut().zip(on) {
            *ticks = if on {
                (*ticks + 1).min(TICKS)
            } else {
                ticks.saturating_sub(1)
            };
        }
    }

    pub(crate) fn at(&self, t: f32) -> AxolotlMood {
        let [dead, water, ground, moving] = std::array::from_fn(|i| {
            let [before, now] = [self.before[i], self.now[i]].map(f32::from);
            let share = (before + (now - before) * t) / f32::from(TICKS);
            (1.0 - (share * PI).cos()) / 2.0
        });
        AxolotlMood {
            dead,
            water,
            ground,
            moving,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `ax_stop` of oracle run 52328175524: its walk speed is 0.055 after tick 47 and falls.
    #[test]
    fn moving_ends_when_the_recorded_one_does() {
        let mut axolotl = Axolotl::default();
        for tick in 20..80 {
            let speed = 0.055 * 0.6f32.powi((tick - 47).max(0));
            axolotl.tick(false, false, true, speed > STILL_LEGS);
            for (at, part, moving) in [
                (64, 0.98, 1.0),
                (65, 0.26, 0.9983),
                (66, 0.14, 0.9683),
                (66, 0.88, 0.9153),
                (75, 0.12, 0.0),
            ] {
                if at == tick {
                    let mood = axolotl.at(part);
                    assert!((mood.moving - moving).abs() < 0.001, "{tick} {mood:?}");
                }
            }
        }
    }

    /// `b1_walk_small` of oracle run 52117287179: it is on the ground from tick 13 and its first step is
    /// in the same tick. Tick and part of it, then the recorded ground and moving.
    #[test]
    fn ground_and_moving_come_like_the_recorded_ones() {
        let recorded = [
            (13, 0.7, 0.012, 0.0),
            (14, 0.18, 0.034, 0.001),
            (14, 0.9, 0.086, 0.02),
            (15, 0.88, 0.191, 0.085),
            (17, 0.34, 0.397, 0.251),
            (18, 0.02, 0.503, 0.348),
            (19, 0.58, 0.738, 0.591),
            (21, 0.14, 0.917, 0.811),
            (22, 0.76, 0.999, 0.963),
            (24, 0.08, 1.0, 1.0),
        ];
        let mut axolotl = Axolotl::default();
        for tick in 0..30 {
            axolotl.tick(false, false, tick >= 13, tick >= 13);
            for (_, part, ground, moving) in recorded.iter().filter(|(at, ..)| *at == tick) {
                let mood = axolotl.at(*part);
                assert!((mood.ground - ground).abs() < 0.001, "{tick} {mood:?}");
                assert!((mood.moving - moving).abs() < 0.001, "{tick} {mood:?}");
                assert_eq!((mood.dead, mood.water), (0.0, 0.0));
            }
        }
    }
}
