//! How a squid swims: the stroke of its arms, and how it tilts, turns and rolls. The client counts all of it
//! by itself. Read off the recorded squids of `1.21.11-shots-kinds2` (oracle run 52197354986): four in the
//! water and four out of it, for 105 ticks and more.

use std::f32::consts::{FRAC_PI_4, PI, TAU};

/// The server lets a squid begin its next stroke.
pub(crate) const STROKES: i8 = 19;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct Pose {
    /// How far the arms are spread, in radians.
    pub arms: f32,
    /// In degrees.
    pub tilt: f32,
    pub roll: f32,
    pub yaw: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Swim {
    /// Where in its stroke it is: it works up to half a turn, then glides.
    phase: f32,
    pace: f32,
    spin: f32,
    now: Pose,
    before: Pose,
    begun: bool,
}

impl Swim {
    /// Every squid has a pace of its own, which follows from its id.
    pub fn new(id: i32) -> Self {
        Self {
            phase: 0.0,
            pace: 0.2 / (1.0 + first_random(i64::from(id))),
            spin: 0.0,
            now: Pose::default(),
            before: Pose::default(),
            begun: false,
        }
    }

    pub fn stroke(&mut self) {
        self.phase = 0.0;
    }

    /// One tick. `velocity` is what the server said last, `yaw` the way the squid faced when it came.
    pub fn tick(&mut self, wet: bool, velocity: [f64; 3], yaw: f32) {
        if !self.begun {
            self.begun = true;
            self.now.yaw = yaw;
        }
        self.before = self.now;
        // It waits at the end until the server lets it go on.
        self.phase = (self.phase + self.pace).min(TAU);
        let pose = &mut self.now;
        if wet {
            let share = self.phase / PI;
            if share < 1.0 {
                pose.arms = (share * share * PI).sin() * FRAC_PI_4;
                self.spin = if share > 0.75 { 1.0 } else { self.spin * 0.8 };
            } else {
                pose.arms = 0.0;
                self.spin *= 0.99;
            }
            let [x, y, z] = velocity.map(|part| part as f32);
            // The turn does not take the short way round, in the real client neither.
            pose.yaw += (-x.atan2(z).to_degrees() - pose.yaw) * 0.1;
            pose.roll += self.spin * 1.5 * PI;
            pose.tilt += (-x.hypot(z).atan2(y).to_degrees() - pose.tilt) * 0.1;
        } else {
            pose.arms = self.phase.sin().abs() * FRAC_PI_4;
            pose.tilt += (-90.0 - pose.tilt) * 0.02;
        }
        if !(pose.yaw + pose.tilt).is_finite() {
            *pose = Pose {
                yaw,
                ..Pose::default()
            };
        }
    }

    /// `t` of the way from the last tick to the next.
    pub fn at(&self, t: f32) -> Pose {
        let between = |from: f32, to: f32| from + (to - from) * t;
        Pose {
            arms: between(self.before.arms, self.now.arms),
            tilt: between(self.before.tilt, self.now.tilt),
            roll: between(self.before.roll, self.now.roll),
            yaw: between(self.before.yaw, self.now.yaw),
        }
    }
}

/// The first number `java.util.Random` gives for a seed, 0 to 1. Its documentation says how it counts.
fn first_random(seed: i64) -> f32 {
    const MULTIPLIER: u64 = 0x5_DEEC_E66D;
    const MASK: u64 = (1 << 48) - 1;
    let start = (seed.cast_unsigned() ^ MULTIPLIER) & MASK;
    let next = start.wrapping_mul(MULTIPLIER).wrapping_add(0xB) & MASK;
    (next >> 24) as f32 / (1u32 << 24) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The recorded pace of eight squids, each fitted by itself.
    #[test]
    fn the_pace_of_a_squid_follows_from_its_id() {
        for (id, pace) in [
            (243, 0.115_274),
            (244, 0.115_304),
            (246, 0.115_292),
            (257, 0.114_065),
            (260, 0.114_081),
        ] {
            assert!((Swim::new(id).pace - pace).abs() < 4e-5, "{id}");
        }
    }

    #[test]
    fn the_arms_of_a_squid_stroke_and_rest_like_the_recorded_ones() {
        let arms = |wet: bool, ticks: usize| {
            let mut swim = Swim::new(257);
            (0..ticks).for_each(|_| swim.tick(wet, [0.0; 3], 0.0));
            swim.now.arms
        };
        // The recorded value at tick n has n - 1 steps.
        for (ticks, real) in [
            (5, 0.082),
            (9, 0.259),
            (13, 0.506),
            (19, 0.781),
            (26, 0.262),
            (40, 0.0),
        ] {
            let ours = arms(true, ticks);
            assert!((ours - real).abs() < 6e-3, "{ticks}: {ours}, {real}");
        }
        let mut dry = Swim::new(243);
        for (step, real) in [0.090, 0.179, 0.266, 0.349, 0.428, 0.501, 0.567]
            .into_iter()
            .enumerate()
        {
            dry.tick(false, [0.0; 3], 0.0);
            assert!((dry.now.arms - real).abs() < 2e-3, "{step}");
        }
    }

    /// Squid 259 from the tick its velocity came, and squid 243 out of the water.
    #[test]
    fn a_squid_tilts_and_turns_the_way_it_moves() {
        let mut swim = Swim::new(259);
        for (tilt, yaw) in [(-11.3, 17.1), (-21.5, 32.5), (-30.7, 46.3), (-38.9, 58.8)] {
            swim.tick(true, [-0.031, -0.084, -0.194], 0.0);
            assert!((swim.now.tilt - tilt).abs() < 0.1, "{:?}", swim.now);
            assert!((swim.now.yaw - yaw).abs() < 0.3, "{:?}", swim.now);
        }
        let mut dry = Swim::new(243);
        for tilt in [-1.80, -3.56, -5.29, -6.99, -8.65] {
            dry.tick(false, [0.0; 3], 0.0);
            assert!((dry.now.tilt - tilt).abs() < 0.01);
        }
        swim.tick(true, [f64::NAN; 3], 5.0);
        assert_eq!(swim.now.yaw, 5.0);
    }
}
