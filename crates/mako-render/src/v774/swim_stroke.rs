use std::f32::consts::{FRAC_PI_2, FRAC_PI_8, PI, TAU};

use glam::Vec3;

pub(super) const STROKE_PERIOD: f32 = 20.0;
pub(super) const KICK_RATE: f32 = 1.0 / 3.0;
pub(super) const KICK_SWING: f32 = 0.3;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Stroke {
    pub right_arm: Vec3,
    pub left_arm: Vec3,
    pub right_leg: f32,
    pub left_leg: f32,
}

pub(super) fn stroke(limb_swing: f32) -> Stroke {
    let phase = limb_swing.rem_euclid(STROKE_PERIOD) / STROKE_PERIOD;
    let right_arm = arm(phase);
    Stroke {
        right_arm,
        left_arm: Vec3::new(right_arm.x, right_arm.y, -right_arm.z),
        right_leg: (limb_swing * KICK_RATE).cos() * KICK_SWING,
        left_leg: (limb_swing * KICK_RATE + PI).cos() * KICK_SWING,
    }
}

fn arm(phase: f32) -> Vec3 {
    let turn = phase.rem_euclid(1.0) * TAU;
    let half = (1.0 - turn.cos()) * 0.5;
    let pull = half * half;
    Vec3::new(
        -FRAC_PI_2 * pull,
        0.0,
        FRAC_PI_2 - (FRAC_PI_2 - FRAC_PI_8) * pull,
    )
}

pub(super) fn head_pitch(pitch_degrees: f32, amount: f32) -> f32 {
    (pitch_degrees - amount * (90.0 + pitch_degrees)).to_radians()
}

pub(super) fn blend(from: Vec3, to: Vec3, amount: f32) -> Vec3 {
    from + (to - from) * amount
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stroke_repeats_every_period() {
        for step in 0..40 {
            let at = step as f32 * 0.7;
            let a = stroke(at);
            let b = stroke(at + STROKE_PERIOD);
            assert!((a.right_arm - b.right_arm).abs().max_element() < 1e-4);
            assert!((a.left_arm - b.left_arm).abs().max_element() < 1e-4);
        }
    }

    #[test]
    fn the_stroke_has_no_jump_over_a_full_cycle() {
        let step = 0.05;
        let mut last = stroke(0.0);
        let mut at = step;
        while at <= STROKE_PERIOD * 2.0 {
            let now = stroke(at);
            assert!((now.right_arm - last.right_arm).abs().max_element() < 0.1);
            assert!((now.left_arm - last.left_arm).abs().max_element() < 0.1);
            assert!((now.right_leg - last.right_leg).abs() < 0.02);
            assert!((now.left_leg - last.left_leg).abs() < 0.02);
            last = now;
            at += step;
        }
    }

    #[test]
    fn the_arms_mirror_each_other() {
        let s = stroke(3.0);
        assert_eq!(s.right_arm.x, s.left_arm.x);
        assert_eq!(s.right_arm.z, -s.left_arm.z);
    }

    #[test]
    fn the_head_keeps_its_pitch_at_zero_and_looks_along_the_swim_at_one() {
        assert!((head_pitch(30.0, 0.0) - 30f32.to_radians()).abs() < 1e-6);
        assert!((head_pitch(30.0, 1.0) + 90f32.to_radians()).abs() < 1e-6);
        assert!(head_pitch(30.0, 0.5) < head_pitch(30.0, 0.0));
    }

    #[test]
    fn blend_returns_the_walk_at_zero_and_the_stroke_at_one() {
        let walk = Vec3::new(0.3, 0.1, -0.2);
        let swim = Vec3::new(1.0, 2.0, 3.0);
        assert_eq!(blend(walk, swim, 0.0), walk);
        assert_eq!(blend(walk, swim, 1.0), swim);
    }
}
