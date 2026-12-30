//! Where an ender dragon has been and how far its wings have beaten: its neck, tail and wings are
//! posed from this (`mako_render::v774::dragon`). Fitted to the recorded model states of
//! `1.21.11-model-pose-dragon`.

use mako_protocol::v774::metadata::EntityDataValue;

use crate::entities::Entity;
use crate::motion::{is_dead, wrap_degrees};

/// How many ticks of the flight a pose looks back over.
pub const FLIGHT_TRAIL: usize = 24;
/// One tick more, to blend between ticks.
const KEPT: usize = FLIGHT_TRAIL + 1;

const PHASE_INDEX: u8 = 16;
const HOVERING: i32 = 10;
const MOB_FLAGS_INDEX: u8 = 15;
const NO_AI: i8 = 1;

/// Where the wings of a dragon without AI stay. It keeps no flight either, so it faces yaw 0.
const STILL_FLAP: f32 = 0.5;
/// Wing beats a tick.
const SITTING_BEAT: f32 = 0.1;
const FLYING_BEAT: f32 = 0.2;
/// How far into a beat the wings are heard: all 3112 flaps of Oracle run 52332745507 came in the
/// tick that passed a point between 0.70146 and 0.70152.
const STROKE: f32 = 0.7015;

/// Whether the dragon sits on the portal or hovers in one place: its head hangs down.
pub fn dragon_sits(entity: &Entity) -> bool {
    match entity.metadata.get(&PHASE_INDEX) {
        Some(EntityDataValue::Int(phase)) => matches!(phase, 5..=7) || *phase == HOVERING,
        _ => true,
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Flight {
    /// Yaw (degrees) and height, one a tick; `last` is the newest. The real client keeps what the
    /// dragon had before it moved in a tick, so the newest is a tick old.
    kept: [(f32, f64); KEPT],
    last: usize,
    /// Before its first tick a dragon is drawn as if it had always been turned to 0.
    started: bool,
    flap: f32,
    prev_flap: f32,
    strokes: u32,
}

/// A dragon's flight as of a frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FlightPose {
    /// How many times the wings have beaten.
    pub flap: f32,
    /// The yaw (degrees) and the height (blocks) 1, 2, 3, ... ticks ago, the height from the first.
    pub trail: [[f32; 2]; FLIGHT_TRAIL],
}

/// The ids of the parts the real client hits follow the dragon's own: head, neck, body, three of
/// the tail and the two wings.
pub const DRAGON_PARTS: usize = 8;

/// One box of the dragon: the middle of its floor, its width and its height.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DragonPart {
    pub feet: [f64; 3],
    pub width: f32,
    pub height: f32,
}

impl Default for Flight {
    fn default() -> Self {
        Self {
            kept: [(0.0, 0.0); KEPT],
            last: 0,
            started: false,
            flap: 0.0,
            prev_flap: 0.0,
            strokes: 0,
        }
    }
}

impl Flight {
    /// One tick on, before which the dragon was turned to `yaw` at `height`.
    pub fn tick(&mut self, entity: &Entity, yaw: f32, height: f64) {
        self.prev_flap = self.flap;
        if is_dead(entity) {
            return;
        }
        let still = matches!(
            entity.metadata.get(&MOB_FLAGS_INDEX),
            Some(EntityDataValue::Byte(flags)) if flags & NO_AI != 0
        );
        if still {
            self.flap = STILL_FLAP;
            return;
        }
        if self.started {
            self.last = (self.last + 1) % KEPT;
            self.kept[self.last] = (yaw, height);
        } else {
            self.kept = [(yaw, height); KEPT];
            self.started = true;
        }
        self.flap += if dragon_sits(entity) {
            SITTING_BEAT
        } else {
            let [x, y, z] = entity.velocity;
            FLYING_BEAT / (10.0 * x.hypot(z) as f32 + 1.0) * (y as f32).exp2()
        };
        if (self.flap - STROKE).floor() > (self.prev_flap - STROKE).floor() {
            self.strokes = self.strokes.wrapping_add(1);
        }
    }

    /// How often the wings have been heard so far.
    pub fn strokes(&self) -> u32 {
        self.strokes
    }

    /// The boxes of a dragon at `at`, turned to `yaw` degrees, as of the last tick. Fitted to the
    /// boxes of the real client (`traces/1.21.11-dragon-parts`, oracle run 52326756015).
    ///
    /// A dragon that has not flown yet has none, and one without AI never flies: the real client
    /// keeps all eight of that one at 0, 0, 0 of the world (`04_noai`). None either while a height
    /// or a yaw from the server is no number to reckon with.
    pub fn parts(&self, at: [f64; 3], yaw: f32, sits: bool) -> Option<[DragonPart; DRAGON_PARTS]> {
        if !self.started {
            return None;
        }
        let ago = |ticks: usize| self.kept[(self.last + KEPT - ticks) % KEPT];
        let [newest, early, late] = [ago(0), ago(5), ago(10)];
        let pitch = f64::from((early.1 - late.1) as f32 * 10.0).to_radians();
        let (rise, level) = pitch.sin_cos();
        let ahead = |degrees: f32| {
            let (sin, cos) = f64::from(degrees).to_radians().sin_cos();
            [sin, -cos]
        };
        let forward = ahead(yaw);
        let part = |x: f64, y: f64, z: f64, width: f32, height: f32| DragonPart {
            feet: [at[0] + x, at[1] + y, at[2] + z],
            width,
            height,
        };
        let neck_height = if sits { -1.0 } else { early.1 - newest.1 };
        let before_body = |reach: f64, width: f32| {
            let [x, z] = forward.map(|axis| axis * reach * level);
            part(x, neck_height + rise * reach, z, width, width)
        };
        let tail = |index: usize| {
            let length = 2.0 * (index + 1) as f64;
            let then = ago(12 + 2 * index);
            let turned = ahead(yaw + wrap_degrees(then.0 - early.0));
            let [x, z] =
                std::array::from_fn(|axis| -(1.5 * forward[axis] + length * turned[axis]) * level);
            let y = 1.5 + then.1 - early.1 - (length + 1.5) * rise;
            part(x, y, z, 2.0, 2.0)
        };
        let [side_x, side_z] = [-forward[1] * 4.5, forward[0] * 4.5];
        let parts = [
            before_body(6.5, 1.0),
            before_body(5.5, 3.0),
            part(forward[0] * 0.5, 0.0, forward[1] * 0.5, 5.0, 3.0),
            tail(0),
            tail(1),
            tail(2),
            part(side_x, 2.0, side_z, 4.0, 2.0),
            part(-side_x, 2.0, -side_z, 4.0, 2.0),
        ];
        let sound = parts.iter().flat_map(|part| part.feet).all(f64::is_finite);
        sound.then_some(parts)
    }

    /// The flight `t` of the way from the last tick to the next.
    pub fn sample(&self, t: f32) -> FlightPose {
        let at = |ago: usize| self.kept[(self.last + KEPT - ago) % KEPT];
        let height = |ago: usize| {
            let (now, before) = (at(ago).1, at(ago + 1).1);
            before + (now - before) * f64::from(t)
        };
        let now = height(0);
        FlightPose {
            flap: self.prev_flap + (self.flap - self.prev_flap) * t,
            trail: std::array::from_fn(|ago| {
                let (yaw, before) = (at(ago).0, at(ago + 1).0);
                [
                    before + wrap_degrees(yaw - before) * t,
                    (height(ago) - now) as f32,
                ]
            }),
        }
    }
}
