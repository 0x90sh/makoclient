//! The camera tilt after the player takes damage in the 1.21.11 client: the view rolls about
//! the look axis for 10 ticks, turned towards the side the hit came from, scaled by the
//! Damage Tilt option. The timing and direction come from `mako_physics_v774::hurt`.

use glam::Mat4;
use mako_physics_v774::hurt::{HurtTimer, source_direction};

const TICK_SECONDS: f32 = 0.05;

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct HurtView {
    timer: HurtTimer,
    clock: f32,
}

impl HurtView {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// The server says the player was hurt; `dir` is the direction of the hit in degrees,
    /// relative to where the player looks.
    pub fn hit(&mut self, dir: f32) {
        self.timer.hit(dir);
        self.clock = 0.0;
    }

    /// Same, when the damage packet only names the place the hit came from.
    pub fn hit_from(&mut self, source: [f64; 3], position: [f64; 3], yaw: f32) {
        self.hit(source_direction(source, position, yaw));
    }

    #[cfg(test)]
    pub fn active(&self) -> bool {
        self.timer.active()
    }

    pub fn advance(&mut self, dt: f32) {
        if !self.timer.active() {
            return;
        }
        self.clock += dt.max(0.0);
        while self.clock >= TICK_SECONDS && self.timer.active() {
            self.clock -= TICK_SECONDS;
            self.timer.tick();
        }
        if !self.timer.active() {
            self.clock = 0.0;
        }
    }

    /// The eye transform of the tilt for the Damage Tilt `strength` (0 to 1).
    pub fn eye(&self, strength: f32) -> Mat4 {
        if !self.timer.active() || strength <= 0.0 {
            return Mat4::IDENTITY;
        }
        let partial = (self.clock / TICK_SECONDS).clamp(0.0, 1.0);
        tilt_matrix(self.timer.roll(partial) * strength, self.timer.dir())
    }
}

/// Roll about the view axis, framed by a turn about the vertical to the hit direction.
pub fn tilt_matrix(roll: f32, dir: f32) -> Mat4 {
    Mat4::from_rotation_y((-dir).to_radians())
        * Mat4::from_rotation_z(roll.to_radians())
        * Mat4::from_rotation_y(dir.to_radians())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_view_does_not_tilt() {
        assert_eq!(HurtView::default().eye(1.0), Mat4::IDENTITY);
    }

    #[test]
    fn the_tilt_lasts_ten_ticks() {
        let mut view = HurtView::default();
        view.hit(0.0);
        for _ in 0..9 {
            view.advance(TICK_SECONDS);
        }
        assert!(view.active());
        view.advance(TICK_SECONDS);
        assert!(!view.active());
        assert_eq!(view.eye(1.0), Mat4::IDENTITY);
    }

    #[test]
    fn strength_scales_the_roll_and_zero_turns_it_off() {
        let mut view = HurtView::default();
        view.hit(0.0);
        for _ in 0..5 {
            view.advance(TICK_SECONDS);
        }
        assert_eq!(view.eye(0.0), Mat4::IDENTITY);
        let full = view.timer.roll(0.0);
        let (axis, angle) = glam::Quat::from_mat4(&view.eye(0.5)).to_axis_angle();
        assert!((angle.to_degrees() - (full * 0.5).abs()).abs() < 1e-3);
        assert!(axis.z.abs() > 0.99);
    }

    #[test]
    fn a_hit_from_the_side_rolls_about_a_turned_axis() {
        let straight = tilt_matrix(10.0, 0.0);
        let turned = tilt_matrix(10.0, 90.0);
        assert_ne!(straight, turned);
        // The turn frames the roll, so it keeps its size.
        let (_, a) = glam::Quat::from_mat4(&straight).to_axis_angle();
        let (_, b) = glam::Quat::from_mat4(&turned).to_axis_angle();
        assert!((a - b).abs() < 1e-5);
    }

    #[test]
    fn a_new_hit_restarts_the_tilt() {
        let mut view = HurtView::default();
        view.hit(0.0);
        for _ in 0..6 {
            view.advance(TICK_SECONDS);
        }
        view.hit(45.0);
        assert!(view.eye(1.0).abs_diff_eq(Mat4::IDENTITY, 1e-4));
        assert!(view.active());
    }
}
