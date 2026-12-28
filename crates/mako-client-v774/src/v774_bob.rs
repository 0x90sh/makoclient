//! View bobbing of the 1.21.11 client: the walk phase and the bob amount,
//! ticked with the player and sampled per frame.

use mako_render::first_person::Bobbing;

const BOB_LIMIT: f32 = 0.1;
const BOB_FOLLOW: f32 = 0.4;

/// What one client tick tells the bob.
#[derive(Debug, Clone, Copy, Default)]
pub struct BobTick {
    /// Horizontal distance the player moved in this tick.
    pub moved: f64,
    /// Horizontal speed of the player's velocity after the tick.
    pub speed: f64,
    pub on_ground: bool,
    pub swimming: bool,
    pub dead: bool,
    pub riding: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ViewBob {
    walked: f32,
    prev_walked: f32,
    amount: f32,
    prev_amount: f32,
}

impl ViewBob {
    /// A bob already running: the walk phase and the amount a tick started with (for replaying a
    /// recording that does not begin at rest).
    pub fn started_at(walked: f32, amount: f32) -> Self {
        Self {
            walked,
            prev_walked: walked,
            amount,
            prev_amount: amount,
        }
    }

    /// The state after two ticks of a recording: phase and amount of the tick before and the last.
    pub fn from_ticks(prev_walked: f32, walked: f32, prev_amount: f32, amount: f32) -> Self {
        Self {
            walked,
            prev_walked,
            amount,
            prev_amount,
        }
    }

    pub fn tick(&mut self, tick: BobTick) {
        self.prev_walked = self.walked;
        self.prev_amount = self.amount;
        self.walked += tick.moved as f32 * 0.6f32;
        if tick.riding {
            self.amount = 0.0;
            return;
        }
        let target = if tick.on_ground && !tick.dead && !tick.swimming {
            (tick.speed as f32).min(BOB_LIMIT)
        } else {
            0.0
        };
        self.amount += (target - self.amount) * BOB_FOLLOW;
    }

    /// How far the walk swings the own cape, in degrees: exact in the recorded frames of nine walks
    /// (`1.21.11-model-use`, oracle run 52156907421). Unlike the view it lies between two ticks.
    pub fn cape_swing(&self, partial: f32) -> f32 {
        let between = |from: f32, to: f32| from + (to - from) * partial;
        let walked = between(self.prev_walked, self.walked);
        (walked * 6.0).sin() * 32.0 * between(self.prev_amount, self.amount)
    }

    /// The phase runs on from the last tick's step, so it is extrapolated by
    /// `partial` (0 to 1) rather than blended back.
    pub fn sample(&self, partial: f32) -> Bobbing {
        let step = self.walked - self.prev_walked;
        Bobbing {
            walked: self.walked + step * partial,
            amount: self.prev_amount + (self.amount - self.prev_amount) * partial,
            tilt: 0.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use mako_render::first_person::bob_matrix;

    use super::*;

    fn ground(moved: f64, speed: f64) -> BobTick {
        BobTick {
            moved,
            speed,
            on_ground: true,
            ..BobTick::default()
        }
    }

    /// The own player steps forward and back and walks with a drawn bow (`1.21.11-model-use/02_bow`,
    /// oracle run 52156907421); it had walked 3.9763 before.
    #[test]
    fn the_cape_swings_with_the_recorded_walk() {
        let trace: serde_json::Value = serde_json::from_str(include_str!(
            "../../mako-difftest/traces/1.21.11-model-use/bow.json"
        ))
        .unwrap();
        let ticks = trace["ticks"].as_array().unwrap();
        let of = |tick: &serde_json::Value, key: &str| {
            let bits = u64::from_str_radix(tick[key].as_str().unwrap(), 16).unwrap();
            f64::from_bits(bits)
        };
        let mut bob = ViewBob::started_at(3.9763, 0.0);
        let mut most = 0.0f32;
        for (at, tick) in ticks.iter().enumerate().skip(2) {
            // What is drawn after a tick lies between the two before it.
            let [old, new] = [&ticks[at - 2], &ticks[at - 1]];
            let step = |key: &str| of(new, key) - of(old, key);
            bob.tick(ground(
                step("x").hypot(step("z")),
                of(old, "motion_x").hypot(of(old, "motion_z")),
            ));
            for frame in tick["models"].as_array().into_iter().flatten() {
                let real = frame["state"]["capeFlap"].as_f64().unwrap() as f32;
                let ours = bob.cape_swing(frame["partial"].as_f64().unwrap() as f32);
                assert!((ours - real).abs() < 0.02, "tick {at}: {ours}, {real}");
                most = most.max(real.abs());
            }
        }
        assert!(most > 0.5, "{most}");
    }

    #[test]
    fn the_phase_grows_by_six_tenths_of_the_distance_and_runs_ahead_of_the_tick() {
        let mut bob = ViewBob::default();
        bob.tick(ground(0.2, 0.1));
        bob.tick(ground(0.2, 0.1));
        let at_tick = bob.sample(0.0).walked;
        assert!((at_tick - 0.24).abs() < 1e-6);
        assert!((bob.sample(0.5).walked - 0.30).abs() < 1e-6);
        assert!((bob.sample(1.0).walked - 0.36).abs() < 1e-6);
    }

    #[test]
    fn the_phase_keeps_counting_in_the_air_and_while_sneaking() {
        let mut bob = ViewBob::default();
        bob.tick(BobTick {
            moved: 0.1,
            ..BobTick::default()
        });
        assert!((bob.sample(0.0).walked - 0.06).abs() < 1e-6);
    }

    #[test]
    fn the_amount_closes_forty_percent_of_the_gap_and_caps_at_a_tenth() {
        let mut bob = ViewBob::default();
        bob.tick(ground(0.2, 0.3));
        assert!((bob.sample(1.0).amount - 0.04).abs() < 1e-6);
        assert_eq!(bob.sample(0.0).amount, 0.0);
        assert!((bob.sample(0.5).amount - 0.02).abs() < 1e-6);
        for _ in 0..40 {
            bob.tick(ground(0.2, 0.3));
        }
        assert!((bob.sample(1.0).amount - 0.1).abs() < 1e-4);
    }

    #[test]
    fn the_amount_fades_in_the_air_water_death_and_drops_at_once_when_riding() {
        for cut in [
            BobTick {
                on_ground: false,
                ..ground(0.2, 0.1)
            },
            BobTick {
                swimming: true,
                ..ground(0.2, 0.1)
            },
            BobTick {
                dead: true,
                ..ground(0.2, 0.1)
            },
        ] {
            let mut bob = ViewBob::default();
            for _ in 0..40 {
                bob.tick(ground(0.2, 0.1));
            }
            bob.tick(cut);
            assert!((bob.sample(1.0).amount - 0.06).abs() < 1e-4);
        }
        let mut bob = ViewBob::default();
        for _ in 0..40 {
            bob.tick(ground(0.2, 0.1));
        }
        bob.tick(BobTick {
            riding: true,
            ..ground(0.0, 0.1)
        });
        assert_eq!(bob.sample(1.0).amount, 0.0);
    }

    #[test]
    fn the_peak_offsets_match_a_full_amount() {
        let at = |walked| {
            bob_matrix(Bobbing {
                walked,
                amount: 0.1,
                tilt: 0.0,
            })
            .transform_point3(glam::Vec3::ZERO)
        };
        let side = at(0.5);
        assert!((side.x.abs() - 0.05).abs() < 1e-3, "{side:?}");
        let down = at(1.0);
        assert!((down.y + 0.1).abs() < 1e-3, "{down:?}");
    }
}
