//! The arms of pillagers, vindicators, evokers and illusioners. They fold them as one part, or show two
//! of their own. Every number was fitted to the recorded parts with size, speed and shift left open
//! (`1.21.11-model-illagers`, oracle run 52334807539, about 4,000 frames, worst 0.0003 radians, and
//! `1.21.11-model-poses`, 52347594060, for the look).

use std::f32::consts::{FRAC_PI_2, PI};

use glam::Vec3;

use super::mob_models::MobPose;

/// What an illager does with its arms.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum IllagerArms {
    Crossed,
    /// They hang and swing with the steps.
    #[default]
    Hanging,
    /// It strikes with what it holds, or with both fists.
    Attacks,
    Casts,
    Aims,
    HoldsCrossbow,
    LoadsCrossbow,
    Celebrates,
}

/// The arm that holds the weapon while it attacks, and how far it swings to and fro.
const WEAPON_ARM: [f32; 2] = [-1.885, 0.15];
const FREE_ARM_SWING: f32 = 0.5;
const WEAPON_TURN: f32 = 0.1571;
/// Two fists are held out like an attacking zombie's.
const FISTS: f32 = -PI / 1.5;

impl IllagerArms {
    /// Whether what it holds is drawn. A vindicator lowers its axe before it cheers.
    pub fn shows_item(self) -> bool {
        !matches!(self, Self::Crossed | Self::Celebrates)
    }

    /// The angles of the arm at `side`, 1 on the right and -1 on the left; `None` while they hang.
    pub(super) fn angles(self, side: f32, pose: &MobPose) -> Option<Vec3> {
        let main = (side < 0.0) == pose.left_handed;
        let sway = (pose.age * 0.09).cos() * 0.05 + 0.05;
        let bob = (pose.age * 0.067).sin() * 0.05;
        let rest = 1.0 - pose.swing;
        let hit = (pose.swing * PI).sin();
        let follow = ((1.0 - rest * rest) * PI).sin() * 0.4;
        // Its strike and its casting count 0.6662 a tick, like the steps of all.
        let wave = (pose.age * 0.6662).cos();
        let (yaw, pitch) = (pose.head_yaw.to_radians(), pose.head_pitch.to_radians());
        Some(match self {
            Self::Crossed | Self::Hanging => return None,
            Self::Attacks if !pose.holding[usize::from(pose.left_handed)] => Vec3::new(
                FISTS + hit * 1.2 - follow + side * bob,
                -side * (0.1 - hit * 0.6),
                side * sway,
            ),
            Self::Attacks => {
                let [up, swing] = WEAPON_ARM;
                let raised = if main {
                    up + (pose.age * 0.09).cos() * swing + hit * 2.2
                } else {
                    (pose.age * 0.19).cos() * FREE_ARM_SWING + hit * 1.2
                };
                Vec3::new(
                    raised - follow + side * bob,
                    side * WEAPON_TURN,
                    side * sway,
                )
            }
            Self::Casts => Vec3::new(wave * 0.25, 0.0, side * PI * 0.75),
            Self::Celebrates => {
                let out = if side > 0.0 { 2.670_354 } else { PI * 0.75 };
                Vec3::new(wave * 0.05, 0.0, side * out)
            }
            // These follow the look, and are those of a right-handed one, whichever hand holds the weapon.
            Self::Aims if side > 0.0 => Vec3::new(-FRAC_PI_2 + pitch, -0.1 + yaw, 0.0),
            Self::Aims => Vec3::new(-0.942_477_8 + pitch, -0.4 + yaw, FRAC_PI_2),
            Self::HoldsCrossbow if side > 0.0 => Vec3::new(-1.470_796_3 + pitch, -0.3 + yaw, 0.0),
            Self::HoldsCrossbow => Vec3::new(-1.5 + pitch, 0.6 + yaw, 0.0),
            Self::LoadsCrossbow if side > 0.0 => Vec3::new(-0.970_796_3, -0.8, 0.0),
            Self::LoadsCrossbow => Vec3::new(-0.970_796_3, 0.4, 0.0),
        })
    }
}
