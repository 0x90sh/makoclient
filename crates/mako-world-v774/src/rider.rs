//! How a rider's body is drawn on a living mount.

use crate::motion::{EntityPose, wrap_degrees};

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

impl EntityPose {
    /// Turns the body of a rider whose living mount's body faces `mount`; the head keeps its look.
    pub fn turn_on_mount(&mut self, mount: f32) {
        let head = self.body_yaw + self.head_yaw;
        self.body_yaw = rider_body_yaw(head, mount);
        self.head_yaw = wrap_degrees(head - self.body_yaw);
    }
}
