//! How a rider's body is drawn on a living mount.

use mako_protocol::v774::metadata::EntityDataValue;

use crate::entities::Entity;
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

/// Entity data of a camel: the game time at which it last began to sit down, as a negative number, or to
/// get up.
const CAMEL_CHANGE: u8 = 19;

/// Whether a camel sits at the game time `now` or is about to, and the ticks since that began. The server
/// names the moment, so a camel that comes into view in between is as far as the others see it; its data
/// can be a few ticks ahead of the client's time, and then the number is below 0
/// (`1.21.11-model-lead-sit/01_sit`, oracle run 52325311378).
pub(crate) fn camel_rest(entity: &Entity, now: f64) -> (bool, f32) {
    match entity.metadata.get(&CAMEL_CHANGE) {
        Some(EntityDataValue::Long(at)) => (*at < 0, (now - at.unsigned_abs() as f64) as f32),
        _ => (false, f32::INFINITY),
    }
}

/// How many blocks lower the front or the back seat is than on a standing camel, so many ticks after it began
/// to sit down or get up. Straight ways between points that were fitted with times and heights open to the
/// riders of a camel and a camel husk, worst 0.0005 blocks (`1.21.11-model-camel-sit`, oracle runs
/// 52350082307 and 52363545821).
pub(crate) fn camel_sinks(behind: bool, sits: bool, since: f32) -> f64 {
    const SAT: f32 = 1.23;
    let (from, knee, height, end, to) = match (sits, behind) {
        (true, false) => (0.0, 28.0, 0.615, 40.0, SAT),
        (true, true) => (0.0, 28.0, 0.123, 40.0, SAT),
        (false, false) => (SAT, 24.0, 0.492, 52.0, 0.0),
        (false, true) => (SAT, 32.0, 0.799, 52.0, 0.0),
    };
    let since = since.clamp(0.0, end);
    f64::from(if since < knee {
        from + (height - from) * since / knee
    } else {
        height + (to - height) * (since - knee) / (end - knee)
    })
}

impl EntityPose {
    /// Turns the body of a rider whose living mount's body faces `mount`; the head keeps its look.
    pub fn turn_on_mount(&mut self, mount: f32) {
        let head = self.body_yaw + self.head_yaw;
        self.body_yaw = rider_body_yaw(head, mount);
        self.head_yaw = wrap_degrees(head - self.body_yaw);
    }
}
