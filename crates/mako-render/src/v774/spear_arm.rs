//! The arm of a player with a spear, seen from outside: at rest, levelled at the enemy while the use key is
//! down, and stabbing. Read off the parts of the real client's player with all seven spears
//! (`1.21.11-spear-pose`, oracle runs 52168188984 and 52185235259).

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

/// How far a stab turns the arm at `progress`, in degrees: back, forward, held, and slowly back to rest.
pub(super) fn stab(progress: f32) -> f32 {
    let share = |from: f32, to: f32| ((progress - from) / (to - from)).clamp(0.0, 1.0);
    let back = share(0.0, 0.05);
    let forward = share(0.05, 0.2);
    let rest = share(0.4, 1.0);
    let eased = if rest <= 0.0 {
        0.0
    } else if rest < 0.5 {
        (20.0 * rest - 10.0).exp2() / 2.0
    } else {
        1.0 - (10.0 - 20.0 * rest).exp2() / 2.0
    };
    90.0 * (0.5 - (back * std::f32::consts::PI).cos() / 2.0) - 120.0 * forward * forward
        + 30.0 * eased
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
