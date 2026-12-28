//! The hurt state of a living entity in 1.21.11: a countdown of 10 ticks after damage, the
//! direction the hit came from, and the camera roll the countdown drives. Checked against the
//! recorded `hurt_time` and `hurt_dir` of the real client (`scenarios/1.21.11-hurt`).

use std::f32::consts::PI;

/// Ticks the hurt state lasts (the entity's hurt duration).
pub const HURT_TICKS: i32 = 10;
/// Peak camera roll in degrees at full Damage Tilt.
pub const TILT_DEGREES: f32 = 14.0;

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct HurtTimer {
    time: i32,
    dir: f32,
}

impl HurtTimer {
    /// Damage arrived: the countdown restarts and the hit direction is remembered.
    pub fn hit(&mut self, dir: f32) {
        self.time = HURT_TICKS;
        self.dir = dir;
    }

    /// One client tick: the countdown runs down.
    pub fn tick(&mut self) {
        if self.time > 0 {
            self.time -= 1;
        }
    }

    pub fn time(&self) -> i32 {
        self.time
    }

    pub fn dir(&self) -> f32 {
        self.dir
    }

    pub fn active(&self) -> bool {
        self.time > 0
    }

    /// Roll in degrees at full strength, `partial` of the way into the current tick.
    pub fn roll(&self, partial: f32) -> f32 {
        roll_degrees(self.time, partial)
    }
}

/// The camera roll: -sin(f^4 * pi) * 14 with f the share of the duration left.
pub fn roll_degrees(time: i32, partial: f32) -> f32 {
    let f = (time as f32 - partial) / HURT_TICKS as f32;
    if f < 0.0 {
        return 0.0;
    }
    -libm::sinf(f.powi(4) * PI) * TILT_DEGREES
}

/// Direction of a hit from `source` on an entity at `position` looking along `yaw`, in
/// degrees, as the client keeps it.
pub fn source_direction(source: [f64; 3], position: [f64; 3], yaw: f32) -> f32 {
    let dx = source[0] - position[0];
    let dz = source[2] - position[2];
    (libm::atan2(dz, dx) * 180.0 / std::f64::consts::PI - f64::from(yaw)) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_countdown_runs_ten_ticks() {
        let mut timer = HurtTimer::default();
        assert!(!timer.active());
        timer.hit(0.0);
        for expected in (0..HURT_TICKS).rev() {
            timer.tick();
            assert_eq!(timer.time(), expected);
        }
        assert!(!timer.active());
        timer.tick();
        assert_eq!(timer.time(), 0);
    }

    #[test]
    fn the_roll_starts_at_zero_peaks_late_and_fades_out() {
        assert!(roll_degrees(10, 0.0).abs() < 1e-4);
        assert_eq!(roll_degrees(0, 0.5), 0.0);
        // sin(f^4 * pi) peaks where f^4 = 1/2, about 84 % of the way through the countdown.
        let peak = (0..100)
            .map(|i| roll_degrees(10, i as f32 / 10.0).abs())
            .fold(0.0_f32, f32::max);
        assert!((peak - TILT_DEGREES).abs() < 0.05, "{peak}");
        assert!(roll_degrees(8, 0.0) < 0.0);
        assert!(roll_degrees(1, 0.9).abs() < 3.0);
    }

    #[test]
    fn the_roll_is_negative_all_the_way() {
        assert!((1..=10).all(|time| roll_degrees(time, 0.0) <= 1e-4));
    }

    #[test]
    fn the_source_direction_is_relative_to_the_view() {
        assert!(source_direction([1.0, 0.0, 0.0], [0.0; 3], 0.0).abs() < 1e-4);
        assert!((source_direction([0.0, 0.0, 1.0], [0.0; 3], 0.0) - 90.0).abs() < 1e-4);
        assert!((source_direction([1.0, 0.0, 0.0], [0.0; 3], 90.0) + 90.0).abs() < 1e-4);
    }
}
