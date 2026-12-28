//! The arms of a player who uses an item, seen from outside: a raised shield, a drawn bow, a crossbow
//! being loaded or held ready, a trident before the throw, a goat horn and a brush. Read off the
//! real client's own model (`1.21.11-model-use`, oracle run 52152132563), which these reach within
//! 0.001 radians before the sway of the arms is added.

use std::f32::consts::{FRAC_PI_2, FRAC_PI_6, PI};

use super::spear_arm::spear_arm;
pub use super::spear_arm::{SpearUse, grip};

/// What an arm is busy with.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum ArmUse {
    #[default]
    None,
    Block,
    Bow,
    Trident,
    /// A crossbow being loaded, 0 to 1. It takes both arms, as the bow and the loaded crossbow do.
    Load(f32),
    Loaded,
    Horn,
    Brush,
    /// A spear, which its arm points along the look all the time.
    Spear(Option<SpearUse>),
    /// One of two spears, the one that does not point: its arm hangs.
    SpareSpear,
}

impl ArmUse {
    fn takes_both(self) -> bool {
        matches!(self, Self::Bow | Self::Load(_) | Self::Loaded)
    }
}

/// The uses of the right and the left arm as they are drawn. If the arm `main` needs both arms, the other
/// one only holds its item (a loaded crossbow in each hand: `1.21.11-loaded/loaded_both`, oracle run
/// 52174125713). Of two spears only one points: the used one, or else that of the other arm
/// (`1.21.11-shots-mob-spears/a_mt_more`, oracle run 52315337461).
pub fn settled(mut uses: [ArmUse; 2], main: usize) -> [ArmUse; 2] {
    if let [ArmUse::Spear(_), ArmUse::Spear(_)] = uses {
        let used = matches!(uses[main], ArmUse::Spear(Some(_)));
        uses[if used { 1 - main } else { main }] = ArmUse::SpareSpear;
    }
    if uses[main].takes_both() {
        uses[1 - main] = ArmUse::None;
    }
    uses
}

const SHIELD_OUT: f32 = FRAC_PI_6;
/// A raised shield follows the look down only this far.
const SHIELD_DOWN: f32 = 25.0 * PI / 180.0;
const HORN_UP: f32 = 85.0 * PI / 180.0;

/// The pitch, yaw and roll of an arm, `None` when it only holds or hangs. `uses` are those of the right
/// and the left arm, `side` is 0 for the right one; `walk` is the swing of the step and `look` the
/// pitch and yaw of the head, all in radians.
pub(super) fn used_arm(
    uses: [ArmUse; 2],
    side: usize,
    walk: f32,
    look: [f32; 2],
) -> Option<[f32; 3]> {
    let [pitch, yaw] = look;
    let out = if side == 0 { -1.0 } else { 1.0 };
    let other = uses[1 - side];
    // The arm that helps with a bow or a crossbow.
    if other.takes_both() && !uses[side].takes_both() {
        let [pitch, yaw] = match other {
            ArmUse::Load(share) => [-FRAC_PI_2 + 0.6 * (1.0 - share), out * (0.4 + 0.45 * share)],
            ArmUse::Loaded => [-1.5 + pitch, out * 0.6 + yaw],
            _ => [-FRAC_PI_2 + pitch, out * 0.5 + yaw],
        };
        return Some([pitch, yaw, 0.0]);
    }
    let [pitch, yaw] = match uses[side] {
        ArmUse::None => return None,
        ArmUse::Spear(using) => {
            let arm = spear_arm(using, pitch.to_degrees());
            let [pitch, inwards, roll] = arm.map(f32::to_radians);
            return Some([pitch, out * inwards + yaw, -out * roll]);
        }
        ArmUse::Block => [
            walk * 0.5 - 0.3 * PI + pitch.min(SHIELD_DOWN),
            out * SHIELD_OUT + yaw.clamp(-SHIELD_OUT, SHIELD_OUT),
        ],
        ArmUse::Bow => [-FRAC_PI_2 + pitch, out * 0.1 + yaw],
        ArmUse::Trident => [walk * 0.5 - PI, 0.0],
        ArmUse::Load(_) => [-FRAC_PI_2 + 0.6, out * 0.8],
        ArmUse::Loaded => [-FRAC_PI_2 + 0.1 + pitch, out * 0.3 + yaw],
        ArmUse::Horn => [pitch - HORN_UP, out * FRAC_PI_6 + yaw],
        ArmUse::Brush => [walk * 0.5 - PI / 5.0, 0.0],
        ArmUse::SpareSpear => [walk, 0.0],
    };
    Some([pitch, yaw, 0.0])
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    /// A mannequin with a spear in each hand, right-handed (`1.21.11-shots-mob-spears/a_mt_more`, oracle
    /// run 52315337461).
    #[test]
    fn only_one_of_two_spears_points() {
        let rest = ArmUse::Spear(None);
        let used = ArmUse::Spear(Some(SpearUse {
            ticks: 1.0,
            delay: 12.0,
            dismount: 62.0,
            knockback: 147.0,
            damage: 237.0,
        }));
        for (uses, hangs) in [([rest; 2], 0), ([used, rest], 1), ([rest, used], 0)] {
            let uses = settled(uses, 0);
            let arm = |side| used_arm(uses, side, 0.0, [0.0; 2]).unwrap();
            assert_eq!(arm(hangs), [0.0; 3], "{uses:?}");
            assert!(arm(1 - hangs)[0] < -0.7, "{uses:?}");
        }
        assert_eq!(settled([rest, ArmUse::None], 0), [rest, ArmUse::None]);
    }

    #[test]
    fn a_crossbow_in_the_main_hand_takes_the_other_arm_along() {
        let (loaded, none) = (ArmUse::Loaded, ArmUse::None);
        assert_eq!(settled([loaded; 2], 0), [loaded, none]);
        assert_eq!(settled([loaded; 2], 1), [none, loaded]);
        assert_eq!(settled([none, loaded], 0), [none, loaded]);
        // The recorded arms: the right one at -1.471 and -0.3, the left one at -1.5 and 0.6.
        let arms =
            [0, 1].map(|side| used_arm(settled([loaded; 2], 0), side, 0.0, [0.0; 2]).unwrap());
        let recorded = [[-1.471, -0.3, 0.0], [-1.5, 0.6, 0.0]];
        for (ours, real) in arms.iter().flatten().zip(recorded.iter().flatten()) {
            assert!((ours - real).abs() < 1e-3, "{arms:?}");
        }
        // With a raised shield in the other hand its arm helps too, whichever hand holds the crossbow
        // (`loaded_shield_off` and `loaded_off_shield`, oracle run 52181284764).
        for (uses, recorded) in [
            (
                [loaded, ArmUse::Block],
                [[-1.471, -0.3, 0.0], [-1.5, 0.6, 0.0]],
            ),
            (
                [ArmUse::Block, loaded],
                [[-1.5, -0.6, 0.0], [-1.471, 0.3, 0.0]],
            ),
        ] {
            let arms = [0, 1].map(|side| used_arm(settled(uses, 0), side, 0.3, [0.0; 2]).unwrap());
            for (ours, real) in arms.iter().flatten().zip(recorded.iter().flatten()) {
                assert!((ours - real).abs() < 1e-3, "{uses:?}: {arms:?}");
            }
        }
    }

    /// A spear points along the look, does not swing with the steps, and is mirrored in the left hand
    /// (`1.21.11-spear-pose/third_idle_look`, oracle run 52185235259).
    #[test]
    fn a_resting_spear_follows_the_look() {
        let look = [-60.0f32, 30.0].map(f32::to_radians);
        for (side, turn) in [(0, 24.27), (1, 35.73)] {
            let arm = used_arm([ArmUse::Spear(None); 2], side, 0.7, look).unwrap();
            let [pitch, yaw, roll] = arm.map(f32::to_degrees);
            assert!((pitch + 104.16).abs() < 0.01 && (yaw - turn).abs() < 0.01 && roll == 0.0);
        }
    }

    /// Both arms of every recorded frame, with the sway that all arms have taken off.
    #[test]
    fn used_arms_match_the_recorded_ones() {
        let traces = [
            include_str!("../../../mako-difftest/traces/1.21.11-model-use/shield_off.json"),
            include_str!("../../../mako-difftest/traces/1.21.11-model-use/bow.json"),
            include_str!("../../../mako-difftest/traces/1.21.11-model-use/crossbow.json"),
            include_str!("../../../mako-difftest/traces/1.21.11-model-use/crossbow_off.json"),
            include_str!("../../../mako-difftest/traces/1.21.11-model-use/trident.json"),
            include_str!("../../../mako-difftest/traces/1.21.11-model-use/horn.json"),
            include_str!("../../../mako-difftest/traces/1.21.11-model-use/brush.json"),
        ];
        let mut seen = std::collections::BTreeMap::<String, u32>::new();
        for trace in traces {
            let trace: Value = serde_json::from_str(trace).unwrap();
            let ticks = trace["ticks"].as_array().unwrap().iter();
            for frame in ticks.flat_map(|tick| tick["models"].as_array().into_iter().flatten()) {
                let state = &frame["state"];
                let number = |key: &str| state[key].as_f64().unwrap() as f32;
                let share = number("ticksUsingItem") / number("maxCrossbowChargeDuration");
                let uses =
                    ["rightArmPose", "leftArmPose"].map(|arm| match state[arm].as_str().unwrap() {
                        "BLOCK" => ArmUse::Block,
                        "BOW_AND_ARROW" => ArmUse::Bow,
                        "THROW_TRIDENT" => ArmUse::Trident,
                        "CROSSBOW_CHARGE" => ArmUse::Load(share.min(1.0)),
                        "CROSSBOW_HOLD" => ArmUse::Loaded,
                        "TOOT_HORN" => ArmUse::Horn,
                        "BRUSH" => ArmUse::Brush,
                        _ => ArmUse::None,
                    });
                let look = [number("xRot"), number("yRot")].map(f32::to_radians);
                let bob = (number("ageInTicks") * 0.067).sin() * 0.05;
                let stride = number("walkAnimationPos") * 0.6662;
                for (side, name) in ["right_arm", "left_arm"].into_iter().enumerate() {
                    let phase = if side == 0 { PI } else { 0.0 };
                    let walk = (stride + phase).cos() * number("walkAnimationSpeed");
                    let Some([pitch, yaw, _]) = used_arm(uses, side, walk, look) else {
                        continue;
                    };
                    let real = |axis: usize| frame["parts"][name][axis].as_f64().unwrap() as f32;
                    let mirror = if side == 0 { 1.0 } else { -1.0 };
                    let off = [real(3) - mirror * bob - pitch, real(4) - yaw];
                    assert!(
                        off.iter().all(|off| off.abs() < 2e-3),
                        "{name} {uses:?} at {}: {off:?}",
                        number("ageInTicks")
                    );
                    let kind = format!("{:?}", uses[side]);
                    let kind = kind.split('(').next().unwrap();
                    *seen.entry(format!("{name} {kind}")).or_default() += 1;
                }
            }
        }
        assert!(
            seen.len() >= 11 && seen.values().all(|&n| n > 10),
            "{seen:?}"
        );
    }
}
