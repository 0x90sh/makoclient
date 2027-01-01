//! How a rider's body is drawn on a living mount, and how a walking strider lifts its rider.

use mako_protocol::v774::metadata::EntityDataValue;

use crate::entities::Entity;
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

/// Entity data of a camel: the game time at which it last began to sit down, as a negative number, or to
/// get up.
const CAMEL_CHANGE: u8 = 19;

/// Ticks a camel takes to sit down and to get up.
const SITS_DOWN: f32 = 40.0;
const GETS_UP: f32 = 52.0;

/// The body of a camel that sits down or gets up. It begins with the first tick in which the movement is
/// seen running and goes on by the ticks from there, also when the camel came into view in between or the
/// world's clock is set right. That clock only says when it is over: the camel then sits or stands at once
/// (`1.21.11-model-camel-sit`, `cs_view` of oracle run 52350082307 and `cs_up` of 52363545821).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct RestingBody {
    change: Option<i64>,
    began: Option<u64>,
}

impl RestingBody {
    pub fn tick(before: Option<Self>, camel: &Entity, now: f64, tick: u64) -> Self {
        let change = camel_change(camel);
        let same = before.filter(|before| before.change == change);
        let (sits, since) = camel_rest(camel, now);
        let running = since >= 0.0 && since < camel_takes(sits);
        Self {
            change,
            began: same
                .and_then(|same| same.began)
                .or_else(|| running.then_some(tick)),
        }
    }

    /// A tick in which the world stands still: the body stays where it is.
    pub fn hold(&mut self) {
        self.began = self.began.map(|tick| tick + 1);
    }

    /// Whether the camel sits or is about to, and how many ticks its body is into that at the time `at`,
    /// counted like the ticks.
    pub fn sample(body: Option<Self>, camel: &Entity, now: f64, at: f64) -> (bool, f32) {
        let (sits, since) = camel_rest(camel, now);
        if since < 0.0 || since >= camel_takes(sits) {
            return (sits, since);
        }
        let change = camel_change(camel);
        let since = match body {
            Some(Self {
                change: seen,
                began: Some(began),
            }) if seen == change => (at - began as f64) as f32,
            // Until its first tick a camel that just came into view stands.
            None if !sits => f32::INFINITY,
            _ => -1.0,
        };
        (sits, since)
    }
}

const fn camel_takes(sits: bool) -> f32 {
    if sits { SITS_DOWN } else { GETS_UP }
}

fn camel_change(camel: &Entity) -> Option<i64> {
    match camel.metadata.get(&CAMEL_CHANGE) {
        Some(EntityDataValue::Long(at)) => Some(*at),
        _ => None,
    }
}

/// Whether a camel sits at the game time `now` or is about to, and the ticks since the moment the server
/// named for that. Its data can be a few ticks ahead of the client's time, and then the number is below 0
/// (`1.21.11-model-lead-sit/01_sit`, oracle run 52325311378). Riders go by this.
pub(crate) fn camel_rest(entity: &Entity, now: f64) -> (bool, f32) {
    camel_change(entity).map_or((false, f32::INFINITY), |at| {
        (at < 0, (now - at.unsigned_abs() as f64) as f32)
    })
}

/// How many blocks lower the front or the back seat is than on a standing camel, so many ticks after it began
/// to sit down or get up. Straight ways between points that were fitted with times and heights open to the
/// riders of a camel and a camel husk, worst 0.0005 blocks (`1.21.11-model-camel-sit`, oracle runs
/// 52350082307 and 52363545821).
pub(crate) fn camel_sinks(behind: bool, sits: bool, since: f32) -> f64 {
    const SAT: f32 = 1.23;
    let (from, knee, height, end, to) = match (sits, behind) {
        (true, false) => (0.0, 28.0, 0.615, SITS_DOWN, SAT),
        (true, true) => (0.0, 28.0, 0.123, SITS_DOWN, SAT),
        (false, false) => (SAT, 24.0, 0.492, GETS_UP, 0.0),
        (false, true) => (SAT, 32.0, 0.799, GETS_UP, 0.0),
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
