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
