//! The arms of mobs with a spear in the main hand: the curves are a player's (`spear_arm`), which arm
//! points along the look differs. Read off the parts of the real client's models (`1.21.11-mobs28c`, oracle
//! run 52307558600), which these reach within 0.002 radians. A skeleton that attacks stretches both arms as
//! it does without a spear.

use glam::Vec3;

use super::mob_models::{MobPart, MobPose, PartAnim, RIDING_ARM};
use super::spear_arm::{SpearUse, spear_arm};
use crate::player_model::Joint;

/// The spear in the main hand of a mob.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MobSpear {
    /// At rest the empty arm points along the look, and the one with the spear hangs.
    pub crossed: bool,
    /// The mob uses the item of its main hand.
    pub used: bool,
    /// The charge the arm shows meanwhile; a left-handed mob shows none, like a left-handed player.
    pub using: Option<SpearUse>,
}

/// The pointing arm turns no further than this to either side, in degrees.
const WIDEST: f32 = 60.0;

/// Whether the mob strikes as it does without a spear.
pub(super) fn strikes_its_own_way(part: &MobPart, pose: &MobPose) -> bool {
    pose.aggressive && matches!(part.anim, PartAnim::SkeletonArm { .. })
}

/// Turns the arms of a mob that holds a spear. `sway` is the pitch and the roll of the idle right arm and
/// `walk` the swing of the right arm's step, in radians.
pub(super) fn hold_spear(
    joints: &mut [Joint],
    parts: &[MobPart],
    pose: &MobPose,
    sway: [f32; 2],
    walk: f32,
) {
    let Some(spear) = pose.mob_spear else { return };
    let main = usize::from(pose.left_handed);
    let points = if spear.crossed && !spear.used {
        1 - main
    } else {
        main
    };
    for (joint, part) in joints.iter_mut().zip(parts) {
        let side = match part.name {
            "right_arm" => 0,
            "left_arm" => 1,
            _ => continue,
        };
        // The arms of zombies sway twice as far as those of the others.
        let share = match part.anim {
            PartAnim::RaisedArm { .. } => 2.0,
            _ if strikes_its_own_way(part, pose) => return,
            PartAnim::Arm { .. } | PartAnim::SkeletonArm { .. } => 1.0,
            _ => return,
        };
        let mirror = if side == 0 { 1.0 } else { -1.0 };
        let mut angles = if side == points {
            let [pitch, inwards, roll] = spear_arm(spear.using, pose.head_pitch);
            let [_, rest, _] = spear_arm(None, 0.0);
            let yaw = (pose.head_yaw - mirror * rest).clamp(-WIDEST, WIDEST);
            let yaw = yaw - mirror * (inwards - rest);
            Vec3::new(pitch, yaw, mirror * roll) * (std::f32::consts::PI / 180.0)
        } else {
            let sitting = if pose.riding { RIDING_ARM } else { 0.0 };
            Vec3::X * (mirror * walk + sitting)
        };
        angles.x += mirror * share * sway[0];
        angles.z += mirror * share * sway[1];
        joint.angles = angles;
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::FRAC_PI_3;

    use super::super::mob_models::{mob_model, pose_joints};
    use super::*;

    /// One recorded frame: the age, the walk, the look (pitch and yaw) and the state, then the angles of
    /// the right and the left arm of the real client.
    struct Frame {
        mob: &'static str,
        age: f32,
        walk: [f32; 2],
        look: [f32; 2],
        used: Option<f32>,
        swing: f32,
        angry: bool,
        left: bool,
        rides: bool,
        arms: [[f32; 3]; 2],
    }

    const STILL: Frame = Frame {
        mob: "",
        age: 0.0,
        walk: [0.0; 2],
        look: [0.0; 2],
        used: None,
        swing: 0.0,
        angry: true,
        left: false,
        rides: false,
        arms: [[0.0; 3]; 2],
    };

    /// The right and the left arm.
    fn arms(frame: &Frame) -> [Joint; 2] {
        let parts = mob_model(frame.mob).unwrap().parts;
        // The windows of an iron spear, after its delay of 12 ticks.
        let charge = |ticks| SpearUse {
            ticks,
            delay: 12.0,
            dismount: 62.0,
            knockback: 147.0,
            damage: 237.0,
        };
        let pose = MobPose {
            age: frame.age,
            limb_swing: frame.walk[0],
            limb_amount: frame.walk[1],
            head_pitch: frame.look[0],
            head_yaw: frame.look[1],
            swing: frame.swing,
            swing_off_hand: frame.left,
            stabs: frame.swing > 0.0,
            aggressive: frame.angry,
            left_handed: frame.left,
            holding: [!frame.left, frame.left],
            riding: frame.rides,
            mob_spear: Some(MobSpear {
                crossed: matches!(
                    frame.mob,
                    "minecraft:zombie" | "minecraft:husk" | "minecraft:drowned"
                ),
                used: frame.used.is_some(),
                using: frame.used.filter(|_| !frame.left).map(charge),
            }),
            ..MobPose::default()
        };
        let mut joints = parts
            .iter()
            .map(|part| Joint {
                pivot: Vec3::from(part.pivot),
                angles: Vec3::from(part.angles),
            })
            .collect::<Vec<_>>();
        pose_joints(&mut joints, parts, &pose, &pose);
        ["right_arm", "left_arm"].map(|arm| {
            let at = parts.iter().position(|part| part.name == arm).unwrap();
            joints[at]
        })
    }

    /// Frames of `1.21.11-mobs28c` (oracle run 52307558600); the parched is from
    /// `1.21.11-shots-mob-spears/a_mt_bones` (run 52315337461).
    #[test]
    fn mobs_hold_a_spear_like_the_recorded_ones() {
        let frames = [
            Frame {
                mob: "minecraft:zombie",
                age: 210.86,
                walk: [50.606, 0.466],
                look: [-12.722, -74.531],
                arms: [[0.4099, 0.0, 0.1992], [-1.0928, -FRAC_PI_3, -0.1992]],
                ..STILL
            },
            Frame {
                mob: "minecraft:zombie",
                age: 101.88,
                walk: [18.257, 0.466],
                look: [-12.656, -10.725],
                used: Some(44.88),
                arms: [[-1.461, -0.2811, 0.001], [0.377, 0.0, -0.0032]],
                ..STILL
            },
            Frame {
                mob: "minecraft:zombie",
                age: 188.78,
                walk: [40.397, 0.426],
                look: [-23.072, -73.388],
                swing: 0.462,
                arms: [[-0.4259, 0.0, 0.0715], [-1.1817, -FRAC_PI_3, -0.0715]],
                ..STILL
            },
            Frame {
                mob: "minecraft:zombie_villager",
                age: 210.2,
                walk: [40.355, 0.465],
                look: [-17.25, 75.0],
                arms: [[-0.972, FRAC_PI_3, 0.1998], [-0.1834, 0.0, -0.1998]],
                ..STILL
            },
            Frame {
                mob: "minecraft:piglin",
                age: 72.84,
                walk: [9.88, 0.443],
                look: [0.0, 42.6],
                angry: false,
                arms: [[-0.8201, 0.6435, 0.0982], [0.4723, 0.0, -0.0982]],
                ..STILL
            },
            Frame {
                mob: "minecraft:zombie",
                age: 108.76,
                walk: [25.375, 0.072],
                look: [-20.569, -17.729],
                used: Some(69.76),
                left: true,
                arms: [[0.1106, 0.0, 0.0065], [-1.2141, -0.2094, -0.0065]],
                ..STILL
            },
            Frame {
                mob: "minecraft:zombie",
                age: 206.7,
                walk: [53.124, 0.44],
                look: [-9.85, 75.0],
                left: true,
                arms: [[-0.8468, FRAC_PI_3, 0.197], [-0.3919, 0.0, -0.197]],
                ..STILL
            },
            Frame {
                mob: "minecraft:skeleton",
                age: 187.66,
                look: [0.0, 78.347],
                swing: 0.403,
                angry: false,
                arms: [[-1.2938, FRAC_PI_3, 0.031], [-0.0004, 0.0, -0.031]],
                ..STILL
            },
            Frame {
                mob: "minecraft:skeleton",
                age: 125.86,
                walk: [42.183, 0.378],
                look: [-27.713, 1.487],
                swing: 0.308,
                arms: [[-2.119, 0.3946, 0.0663], [-2.2027, -0.3946, -0.0663]],
                ..STILL
            },
            Frame {
                mob: "minecraft:zombie",
                age: 21.68,
                angry: false,
                rides: true,
                arms: [[-0.529, 0.0, 0.0629], [-0.8701, 0.1, -0.0629]],
                ..STILL
            },
            Frame {
                mob: "minecraft:zombie",
                age: 57.38,
                look: [-1.406, 0.0],
                used: Some(15.38),
                rides: true,
                arms: [[-1.3836, -0.1, 0.1437], [-0.5637, 0.0, -0.1437]],
                ..STILL
            },
            Frame {
                mob: "minecraft:parched",
                age: 53.26,
                arms: [[-1.5915, -0.1, 0.054], [-1.5501, 0.1, -0.054]],
                ..STILL
            },
            Frame {
                mob: "minecraft:parched",
                age: 187.48,
                swing: 0.3937,
                arms: [[-2.3388, 0.4668, 0.0303], [-2.3383, -0.4668, -0.0303]],
                ..STILL
            },
        ];
        for frame in &frames {
            for (ours, real) in arms(frame).iter().zip(frame.arms) {
                let ours = ours.angles;
                let off = (ours - Vec3::from(real)).abs().max_element();
                let (mob, age) = (frame.mob, frame.age);
                assert!(off < 0.004, "{mob} at {age}: {ours:?}, recorded {real:?}");
            }
        }
    }

    /// Its shoulders are half a pixel further out than those of a skeleton, but not while it strikes
    /// (`a_mt_bones`, ticks 56 and 190).
    #[test]
    fn a_strike_pulls_in_the_shoulders_of_a_parched() {
        for (swing, x, z) in [(0.0, 5.5, 0.0), (0.3937, 4.9485, -0.7152)] {
            let frame = Frame {
                mob: "minecraft:parched",
                swing,
                ..STILL
            };
            let [right, left] = arms(&frame).map(|arm| arm.pivot);
            assert!(
                right.abs_diff_eq(Vec3::new(-x, 2.0, z), 0.001),
                "{swing}: {right:?}"
            );
            assert!(
                left.abs_diff_eq(Vec3::new(x, 2.0, -z), 0.001),
                "{swing}: {left:?}"
            );
        }
    }
}
