//! The arm of a player with a spear, seen from outside: at rest, levelled at the enemy while the use key is
//! down, and stabbing; and the spear in the own hand. Read off the parts of the real client's player with all
//! seven spears and off the matrix of the item in the own hand (`1.21.11-spear-pose`, oracle runs 52168188984
//! and 52185235259).

use glam::{Mat4, Vec3};

/// When the parts of a use end, in ticks from its start: the delay and the three windows of the item's
/// `kinetic_weapon` component, each with the delay on top.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpearUse {
    pub ticks: f32,
    pub delay: f32,
    pub dismount: f32,
    pub knockback: f32,
    pub damage: f32,
}

/// Pitch below the look, turn inwards and roll of the resting arm, in degrees.
const REST: f32 = -44.163;
const INWARDS: f32 = 5.73;
const LEVELLED: f32 = -74.163;
/// The arm goes down, up and down again before it is level: the share of the delay, and the pitch.
const RAISE: [(f32, f32); 4] = [
    (0.0, REST),
    (0.5, REST - 40.0),
    (0.8, REST - 10.0),
    (1.0, LEVELLED),
];
/// 20 ticks before the knockback window ends the arm swings up within 25 ticks, in degrees every half
/// tick. All seven spears move on this one curve; no simple formula was found for it.
const LIFT: [f32; 51] = [
    0.01, 0.02, 0.03, 0.05, 0.06, 0.06, 0.06, 0.05, 0.02, -0.03, -0.08, -0.15, -0.22, -0.28, -0.31,
    -0.3, -0.24, -0.1, 0.11, 0.39, 0.71, 1.03, 1.29, 1.44, 1.4, 1.09, 0.46, -0.55, -1.93, -3.61,
    -5.41, -7.0, -7.91, -7.65, -5.79, -2.27, 2.48, 7.67, 12.24, 15.59, 17.49, 18.74, 19.61, 19.93,
    20.0, 20.0, 20.01, 20.03, 20.03, 20.02, 20.01,
];
const LIFT_LEAD: f32 = 20.0;
/// The last ticks, in which the arm goes back to rest.
const LOWER: f32 = 5.0;

fn between(points: &[(f32, f32)], at: f32) -> f32 {
    let next = points.partition_point(|&(t, _)| t <= at);
    match (
        next.checked_sub(1).and_then(|i| points.get(i)),
        points.get(next),
    ) {
        (Some(&(t0, a)), Some(&(t1, b))) => a + (b - a) * (at - t0) / (t1 - t0),
        (Some(&(_, a)), None) | (None, Some(&(_, a))) => a,
        (None, None) => 0.0,
    }
}

fn lift(ticks: f32) -> f32 {
    if ticks <= 0.0 {
        return 0.0;
    }
    let at = (ticks * 2.0).clamp(0.0, LIFT.len() as f32 - 1.0);
    let i = (at as usize).min(LIFT.len() - 2);
    let t = at - i as f32;
    let (b, c) = (LIFT[i], LIFT[i + 1]);
    let a = LIFT[i.saturating_sub(1)];
    let d = LIFT[(i + 2).min(LIFT.len() - 1)];
    0.5 * (2.0 * b
        + (c - a) * t
        + (2.0 * a - 5.0 * b + 4.0 * c - d) * t * t
        + (3.0 * b - a - 3.0 * c + d) * t * t * t)
}

/// The resting arm follows the look up and down only this far.
const HIGHEST: f32 = -120.0;
const LOWEST: f32 = 30.0;

/// Pitch, turn inwards and roll of the right arm in degrees; `look` is the pitch of the head. The turn of
/// the head is not in it.
pub(super) fn spear_arm(using: Option<SpearUse>, look: f32) -> [f32; 3] {
    let [pitch, inwards, roll] = using.map_or([REST, INWARDS, 0.0], levelled);
    let rest = (REST + look).clamp(HIGHEST, LOWEST);
    [rest + pitch - REST, inwards, roll]
}

fn levelled(using: SpearUse) -> [f32; 3] {
    let t = using.ticks;
    let share = |from: f32, over: f32| ((t - from) / over.max(1.0)).clamp(0.0, 1.0);
    let lowered = share(using.damage - LOWER, LOWER);
    // The arm begins to sway when it no longer throws riders off, and sways fully later on.
    let from = using.dismount - 20.0;
    let steady = 1.0 - share(from, using.knockback - 40.0 - from);
    let sway = (1.0 - steady * steady) * (1.0 - lowered * lowered);
    let slow = (t * 19.0).to_radians().sin() * sway;
    let fast = (t * 30.0).to_radians().sin() * sway;
    let level = between(&RAISE, t / using.delay.max(1.0));
    let pitch = level + lift(t - (using.knockback - LIFT_LEAD)) + 10.0 * lowered + 2.4 * slow;
    [pitch, INWARDS + 4.0 * fast, -2.0 * slow]
}

fn share(at: f32, from: f32, to: f32) -> f32 {
    ((at - from) / (to - from).max(f32::EPSILON)).clamp(0.0, 1.0)
}

/// The back swing of a stab, its thrust, and its way back to rest at `progress`, 0 to 1 each.
fn stab_parts(progress: f32) -> [f32; 3] {
    let back = share(progress, 0.0, 0.05);
    let rest = share(progress, 0.4, 1.0);
    let eased = if rest <= 0.0 {
        0.0
    } else if rest < 0.5 {
        (20.0 * rest - 10.0).exp2() / 2.0
    } else if rest < 1.0 {
        1.0 - (10.0 - 20.0 * rest).exp2() / 2.0
    } else {
        1.0
    };
    [
        0.5 - (back * std::f32::consts::PI).cos() / 2.0,
        share(progress, 0.05, 0.2),
        eased,
    ]
}

/// How far a stab turns the arm at `progress`, in degrees: back, forward, held, and slowly back to rest.
pub(super) fn stab(progress: f32) -> f32 {
    let [back, forward, rest] = stab_parts(progress);
    90.0 * back - 120.0 * forward * forward + 30.0 * rest
}

fn turned_about(at: Vec3, turn: Mat4) -> Mat4 {
    Mat4::from_translation(at) * turn * Mat4::from_translation(-at)
}

/// How far a movement goes back before it starts, or runs past its end before it settles.
const BACK: f32 = 1.701_58;

/// How the fist turns a spear that is in use, or at `stab` of a stab, seen from outside: a move of the
/// arm's own space. From the recorded matrices of all seven spears against those of the arm.
pub fn grip(using: Option<SpearUse>, stab: Option<f32>, left: bool) -> Mat4 {
    let side = if left { -1.0 } else { 1.0 };
    let turned = if let Some(using) = using {
        let t = using.ticks;
        if t >= using.damage {
            return Mat4::IDENTITY;
        }
        let raised = share(t, 0.0, using.delay);
        let steady = share(t, using.dismount - 20.0, using.knockback - 40.0);
        let held = 1.0 - share(t, using.damage - LOWER, using.damage);
        let shift = raised * raised * ((BACK + 1.0) * raised - BACK) * held;
        let tilt = Mat4::from_rotation_x((-70.0 * raised * held).to_radians());
        let turn = Mat4::from_rotation_y((side * 90.0 * raised * (1.0 - steady)).to_radians());
        Mat4::from_translation(Vec3::new(0.0, 0.0, -0.38 * shift))
            * turned_about(Vec3::new(side / 16.0, 0.097, -0.5), tilt * turn)
    } else if let Some(progress) = stab {
        let [_, forward, rest] = stab_parts(progress);
        let tipped = forward * forward - rest;
        turned_about(
            Vec3::new(0.0, 0.008, -0.492),
            Mat4::from_rotation_x((-70.0 * tipped).to_radians()),
        ) * Mat4::from_translation(Vec3::new(0.0, 0.39 * tipped, 0.0))
    } else {
        return Mat4::IDENTITY;
    };
    let fist = Mat4::from_rotation_x(-std::f32::consts::FRAC_PI_2)
        * Mat4::from_rotation_y(std::f32::consts::PI);
    fist * turned * fist.inverse()
}

/// From 0 to 1 with a run-up before and a run-out behind the end.
fn overshoot(at: f32) -> f32 {
    let back = BACK * 1.525;
    if at < 0.5 {
        let t = 2.0 * at;
        t * t * ((back + 1.0) * t - back) / 2.0
    } else {
        let t = 2.0 * at - 2.0;
        (t * t * ((back + 1.0) * t + back) + 2.0) / 2.0
    }
}

/// How the own hand moves a spear in use from its resting place; `side` is 1 for the right hand and -1 for
/// the left.
pub(crate) fn levelled_hand(using: SpearUse, side: f32) -> Mat4 {
    let t = using.ticks - 1.0;
    if t >= using.damage {
        return Mat4::IDENTITY;
    }
    let raised = share(t, 0.0, using.delay);
    let from = using.dismount - 20.0;
    let steady = share(t, from, using.knockback - 40.0);
    let lowered = share(t, using.damage - LOWER, using.damage);
    let sway = ((1.0 - (1.0 - steady) * (1.0 - steady)) * (1.0 - lowered * lowered)).sqrt();
    let slow = (t * 19.0).to_radians().sin() * sway;
    let fast = (t * 30.0).to_radians().sin() * sway;
    let lifted = lift(t - (using.knockback - LIFT_LEAD)) / 20.0;
    let pitch = -(65.0 * overshoot(raised) + 35.0 * lifted) * (1.0 - lowered) - fast;
    let turn = 90.0 * share(raised, 0.5, 0.55) * (1.0 - steady) - 4.0 * slow;
    let settled = share(raised, 0.8, 1.0);
    let shift = Vec3::new(
        side * (0.15 * raised.min(0.8) - 0.02 * settled - 0.1 * steady + 0.01 * slow),
        -0.075 * raised.min(0.5) + 0.0525 * share(raised, 0.5, 0.8) - 0.015 * settled + 0.02 * fast,
        0.1 * raised.min(0.5) - 0.05 * settled + 0.01 * slow,
    );
    Mat4::from_translation(shift)
        * turned_about(
            Vec3::new(0.0, 0.1, 0.0),
            Mat4::from_rotation_x(pitch.to_radians()),
        )
        * turned_about(
            Vec3::new(side * 0.15, 0.0, 0.0),
            Mat4::from_rotation_y((side * turn).to_radians()),
        )
}

/// How the own hand moves a spear at `progress` of a stab.
pub(crate) fn stab_hand(progress: f32, side: f32) -> Mat4 {
    let [back, forward, rest] = stab_parts(progress);
    let tipped = back - rest;
    let left = forward - 1.0;
    // The thrust runs past its end and settles.
    let drawn = if forward > 0.0 {
        -left * left * ((BACK + 1.0) * left + BACK)
    } else {
        back
    };
    Mat4::from_translation(Vec3::new(side * 0.1 * drawn, -0.075 * tipped, 0.65 * drawn))
        * Mat4::from_rotation_x((-70.0 * tipped).to_radians())
        * Mat4::from_translation(Vec3::new(0.0, 0.0, 0.25 * (tipped - drawn)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const NETHERITE: SpearUse = SpearUse {
        ticks: 0.0,
        delay: 8.0,
        dismount: 58.0,
        knockback: 118.0,
        damage: 183.0,
    };

    /// The recorded pitch of the arm below the look, its turn and its roll.
    #[test]
    fn a_levelled_spear_moves_like_the_recorded_one() {
        for (ticks, real) in [
            (1.78, [-61.97, 5.73, 0.00]),
            (5.12, [-70.16, 5.73, 0.00]),
            (7.12, [-63.17, 5.73, 0.00]),
            (11.80, [-74.16, 5.73, 0.00]),
            (45.26, [-73.65, 4.42, -0.42]),
            (59.98, [-72.51, 5.70, -1.37]),
            (74.70, [-75.00, 9.65, 0.70]),
            (94.78, [-74.13, 3.35, -0.03]),
            (104.16, [-74.36, 2.11, -0.03]),
            (108.84, [-75.34, 7.43, 2.00]),
            (112.18, [-77.82, 8.99, 0.96]),
            (114.20, [-81.72, 5.31, -0.34]),
            (116.20, [-67.82, 2.07, -1.48]),
            (120.88, [-52.51, 7.51, -1.37]),
            (150.32, [-55.14, 5.06, 0.81]),
            (169.72, [-54.80, 8.86, 0.53]),
            (179.76, [-50.47, 5.29, -0.14]),
            (181.78, [-47.18, 7.10, 0.48]),
            (189.80, [-44.17, 5.73, -0.00]),
        ] {
            let ours = levelled(SpearUse { ticks, ..NETHERITE });
            for (ours, real) in ours.into_iter().zip(real) {
                assert!((ours - real).abs() < 0.1, "{ticks}: {ours}, {real}");
            }
        }
    }

    /// The recorded pitch for the pitch of the head, at rest and at 176 ticks of use
    /// (`third_z_left` and `third_look`, oracle run 52187290865).
    #[test]
    fn the_arm_follows_the_look_within_limits() {
        for (look, real) in [
            (-85.0, -120.0),
            (-60.0, -104.16),
            (0.0, -44.16),
            (40.0, -4.16),
            (80.0, 30.0),
        ] {
            assert!((spear_arm(None, look)[0] - real).abs() < 0.01, "{look}");
        }
        let using = SpearUse {
            ticks: 20.0,
            ..NETHERITE
        };
        assert!((spear_arm(Some(using), 80.0)[0] - 0.0).abs() < 0.01);
        assert!((spear_arm(Some(using), 0.0)[0] - LEVELLED).abs() < 0.01);
    }

    /// Where the recorded spears were in the space of the fist, against their place at rest: netherite in
    /// use, and stabs with four of them (oracle run 52168188984).
    #[test]
    fn the_fist_turns_a_spear_like_the_recorded_ones() {
        let fist = Mat4::from_rotation_x(-std::f32::consts::FRAC_PI_2)
            * Mat4::from_rotation_y(std::f32::consts::PI);
        let near = |ours: Mat4, real: [f32; 3], left: bool, what: f32| {
            // The recorded player has slim arms, with the item half a pixel further in.
            let inward = if left { -0.5 / 16.0 } else { 0.5 / 16.0 };
            let slim = Mat4::from_translation(Vec3::X * inward);
            let ours = slim * ours * slim.inverse();
            let ours = (fist.inverse() * ours * fist).w_axis.truncate();
            assert!(
                ours.distance(Vec3::from_array(real)) < 0.01,
                "{what}: {ours}, {real:?}"
            );
        };
        for (ticks, real) in [
            (4.44, [0.3949, 0.2386, -0.1481]),
            (6.46, [0.5006, 0.1936, -0.4402]),
            (12.48, [0.5327, 0.0940, -0.7801]),
            (52.62, [0.4353, 0.3436, -0.6902]),
            (99.46, [0.0003, 0.5352, -0.6217]),
            (179.76, [0.0, 0.3853, -0.3263]),
            (189.8, [0.0, 0.0, 0.0]),
        ] {
            let using = Some(SpearUse { ticks, ..NETHERITE });
            near(grip(using, None, false), real, false, ticks);
            near(
                grip(using, None, true),
                [-real[0], real[1], real[2]],
                true,
                ticks,
            );
        }
        for (progress, real) in [
            (0.124, [0.0, 0.2333, -0.0460]),
            (0.18, [0.0, 0.5711, -0.4198]),
            (0.2, [0.0, 0.6041, -0.6842]),
            (0.66, [0.0, 0.5879, -0.4726]),
            (0.753, [0.0, 0.1454, -0.0161]),
        ] {
            near(grip(None, Some(progress), false), real, false, progress);
        }
        let level = fist.inverse()
            * grip(
                Some(SpearUse {
                    ticks: 20.0,
                    ..NETHERITE
                }),
                None,
                false,
            )
            * fist;
        let real =
            Mat4::from_rotation_x(-70f32.to_radians()) * Mat4::from_rotation_y(90f32.to_radians());
        assert!((0..3).all(|axis| (level.col(axis) - real.col(axis)).length() < 0.001));
    }

    /// How far the recorded arm was turned at a share of the stab.
    #[test]
    fn a_stab_goes_like_the_recorded_one() {
        for (progress, real) in [
            (0.076, 86.24),
            (0.106, 73.22),
            (0.136, 50.87),
            (0.164, 20.26),
            (0.223, -30.0),
            (0.398, -30.0),
            (0.573, -29.21),
            (0.661, -23.93),
            (0.719, -9.65),
            (0.777, -2.51),
            (0.865, -0.34),
            (0.982, -0.02),
        ] {
            let ours = stab(progress);
            assert!((ours - real).abs() < 0.8, "{progress}: {ours}, {real}");
        }
        assert_eq!(stab(0.0), 0.0);
    }
}
