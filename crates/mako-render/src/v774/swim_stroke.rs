use std::f32::consts::{FRAC_PI_2, PI};

use glam::Vec3;

pub(super) const STROKE_PERIOD: f32 = 26.0;
/// The walk position at which the descent of the arms (the 0.06 knot) starts, read from the real
/// front frames of a player who starts swimming from rest (see the checklist). The back recording,
/// whose player started to swim 22 ticks later, needs an offset about 9 units larger; the cause is
/// unknown.
pub(super) const PHASE_ORIGIN: f32 = 3.5;
pub(super) const KICK_RATE: f32 = 1.0 / 3.0;
pub(super) const KICK_SWING: f32 = 0.3;

/// Arm pitch and outward splay (radians) at points of the cycle (fraction of
/// `STROKE_PERIOD`), read off real 1.21.11 frames two ticks apart, see the checklist.
pub(super) const ARM_KNOTS: [(f32, f32, f32); 14] = [
    (0.0, 0.0, FRAC_PI_2),
    (0.06, -0.35, FRAC_PI_2),
    (0.12, -0.70, FRAC_PI_2),
    (0.18, -0.96, FRAC_PI_2),
    (0.24, -1.22, FRAC_PI_2),
    (0.295, -1.48, 0.8),
    (0.354, -FRAC_PI_2, 0.4),
    (0.413, -0.8, 0.2),
    (0.472, -0.15, 0.2),
    (0.53, -0.05, 0.7),
    (0.59, 0.0, 1.2),
    (0.647, 0.0, FRAC_PI_2),
    (0.9, 0.0, FRAC_PI_2),
    (1.0, 0.0, FRAC_PI_2),
];

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Stroke {
    pub right_arm: Vec3,
    pub left_arm: Vec3,
    pub right_leg: f32,
    pub left_leg: f32,
}

pub(super) fn stroke(limb_swing: f32) -> Stroke {
    let phase = (limb_swing - PHASE_ORIGIN).rem_euclid(STROKE_PERIOD) / STROKE_PERIOD;
    let right_arm = arm(phase);
    Stroke {
        right_arm,
        left_arm: Vec3::new(right_arm.x, right_arm.y, -right_arm.z),
        right_leg: (limb_swing * KICK_RATE).cos() * KICK_SWING,
        left_leg: (limb_swing * KICK_RATE + PI).cos() * KICK_SWING,
    }
}

fn arm(phase: f32) -> Vec3 {
    let phase = phase.rem_euclid(1.0);
    let next = ARM_KNOTS
        .iter()
        .position(|knot| knot.0 > phase)
        .unwrap_or(ARM_KNOTS.len() - 1);
    let (from, to) = (ARM_KNOTS[next - 1], ARM_KNOTS[next]);
    let t = ((phase - from.0) / (to.0 - from.0)).clamp(0.0, 1.0);
    let eased = t * t * (3.0 - 2.0 * t);
    Vec3::new(
        from.1 + (to.1 - from.1) * eased,
        0.0,
        from.2 + (to.2 - from.2) * eased,
    )
}

pub(super) const SWIM_HEAD_PITCH: f32 = -45.0;

pub(super) fn head_pitch(pitch_degrees: f32, amount: f32) -> f32 {
    (pitch_degrees + amount * (SWIM_HEAD_PITCH - pitch_degrees)).to_radians()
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
    fn the_arms_hit_the_measured_angles_at_the_measured_phases() {
        for (fraction, pitch, splay) in ARM_KNOTS {
            let at = stroke(fraction * STROKE_PERIOD + PHASE_ORIGIN).right_arm;
            assert!((at.x - pitch).abs() < 2e-3, "{fraction}: {at:?}");
            assert!((at.z - splay).abs() < 2e-3, "{fraction}: {at:?}");
        }
        let sideways = stroke(0.8 * STROKE_PERIOD + PHASE_ORIGIN).right_arm;
        assert!((sideways.z - FRAC_PI_2).abs() < 1e-6 && sideways.x == 0.0);
        let forward = stroke(0.354 * STROKE_PERIOD + PHASE_ORIGIN).right_arm;
        assert!((forward.x + FRAC_PI_2).abs() < 2e-3);
    }

    #[test]
    fn the_arms_mirror_each_other() {
        let s = stroke(3.0);
        assert_eq!(s.right_arm.x, s.left_arm.x);
        assert_eq!(s.right_arm.z, -s.left_arm.z);
    }

    #[test]
    fn the_head_keeps_its_pitch_at_zero_and_turns_to_the_measured_angle_at_one() {
        assert!((head_pitch(30.0, 0.0) - 30f32.to_radians()).abs() < 1e-6);
        assert!((head_pitch(30.0, 1.0) + 45f32.to_radians()).abs() < 1e-6);
        assert!((head_pitch(30.0, 0.5) + 7.5f32.to_radians()).abs() < 1e-6);
    }

    #[test]
    fn blend_returns_the_walk_at_zero_and_the_stroke_at_one() {
        let walk = Vec3::new(0.3, 0.1, -0.2);
        let swim = Vec3::new(1.0, 2.0, 3.0);
        assert_eq!(blend(walk, swim, 0.0), walk);
        assert_eq!(blend(walk, swim, 1.0), swim);
    }
}
