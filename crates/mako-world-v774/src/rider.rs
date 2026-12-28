//! How a rider's body is drawn on a living mount, and how a walking strider lifts its rider.

use crate::motion::{EntityPose, table_cos, wrap_degrees};

/// How far the body may lag behind the head, seen from the mount.
const REACH: f32 = 85.0;
/// Past this the body comes round to the head by a fifth of the angle.
const EASY: f32 = 50.0;

/// The yaw a rider's body is drawn with, from where its head looks and how the mount's body stands
/// (all in degrees, the head's in the world). It holds in 2240 recorded frames of riders on horses,
/// pigs, striders, spiders, camels, llamas, ravagers and chickens (`1.21.11-model-riders`).
pub fn rider_body_yaw(head: f32, mount: f32) -> f32 {
    let turn = wrap_degrees(head - mount).clamp(-REACH, REACH);
    let eased = if turn.abs() > EASY { turn * 0.2 } else { 0.0 };
    head - turn + eased
}

/// How far the legs of a mount have walked and how hard they swing.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Walk {
    pub far: f32,
    pub hard: f32,
}

impl Walk {
    /// One tick in which the mount went from `from` to `to`.
    pub fn step(&mut self, from: [f64; 3], to: [f64; 3]) {
        let [x, z] = [to[0] - from[0], to[2] - from[2]];
        let pace = ((x * x + z * z).sqrt() as f32 * 4.0).min(1.0);
        self.hard += (pace - self.hard) * 0.4;
        self.far += self.hard;
    }

    /// How far a strider with these legs lifts its rider: 1488 recorded heights in 17 scenes, all to
    /// the last bit (`strider_bare`, `strider_ground_late_*`, `strider_lava_late_*`, `ride_strider`,
    /// `click_strider`, `ride_strider_water` and more).
    pub fn strider_lift(self) -> f64 {
        f64::from(0.24 * table_cos(self.far * 1.5) * self.hard.min(0.25))
    }
}

impl EntityPose {
    /// Turns the body of a rider whose living mount's body faces `mount`; the head keeps its look.
    pub fn turn_on_mount(&mut self, mount: f32) {
        let head = self.body_yaw + self.head_yaw;
        self.body_yaw = rider_body_yaw(head, mount);
        self.head_yaw = wrap_degrees(head - self.body_yaw);
    }
}
