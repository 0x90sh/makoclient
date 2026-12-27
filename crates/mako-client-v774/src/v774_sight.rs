//! What the player's effects and the water do to the view: how far blindness, darkness and the
//! sight under water have come, tick by tick. Measured on the real client one frame a tick
//! (`1.21.11-vision-ramps`, `1.21.11-vision-media`, `1.21.11-vision-more`).

use mako_physics_v774::CollisionWorld;
use mako_physics_v774::collision::BlockKind;
use mako_render::v774::fog::{FogMedium, blindness_share, water_sight};

use crate::v774_view::{point_in_lava, point_in_water};

/// Darkness comes up in this many ticks and goes in its last ones.
const DARKNESS_TICKS: u8 = 22;
const WATER_TICKS: u16 = 600;
const WATER_LOSS: u16 = 10;

/// The time an effect has left, `-1` without end; `None` when the player does not have it.
pub type Left = Option<i32>;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SightState {
    blindness: f32,
    /// Ticks darkness is up, last tick and this one.
    darkness: [u8; 2],
    /// Ticks the eyes have been in the water, up to where it is as clear as it gets.
    water: u16,
    /// Ticks since the player came into this dimension: Darkness pulses with them.
    age: u32,
}

/// What Darkness takes from the light at the height of a pulse, and how long half a one lasts.
const PULSE_DEPTH: f32 = 0.45;
const PULSE_TICKS: u32 = 40;

impl SightState {
    pub fn tick(&mut self, blindness: Left, darkness: Left, eyes_in_water: bool) {
        self.age = self.age.wrapping_add(1);
        self.blindness = blindness.map_or(0.0, blindness_share);
        let before = self.darkness[1];
        self.darkness = match darkness {
            None => [0; 2],
            Some(left) if left < 0 || left > i32::from(DARKNESS_TICKS) => {
                [before, (before + 1).min(DARKNESS_TICKS)]
            }
            Some(_) => [before, before.saturating_sub(1)],
        };
        self.water = if eyes_in_water {
            (self.water + 1).min(WATER_TICKS)
        } else {
            self.water.saturating_sub(WATER_LOSS)
        };
    }

    /// Darkness the server sends without letting it come up is there at once.
    pub fn darken_at_once(&mut self) {
        self.darkness = [DARKNESS_TICKS; 2];
    }

    pub fn blindness(&self) -> f32 {
        self.blindness
    }

    /// How far darkness has come up, 0 to 1, `partial` of the way into this tick.
    pub fn darkness(&self, partial: f32) -> f32 {
        let [before, after] = self.darkness.map(f32::from);
        (before + (after - before) * partial) / f32::from(DARKNESS_TICKS)
    }

    /// What Darkness takes from the light and from the brightness option in this tick, with the
    /// Darkness Pulsing option at `scale`.
    pub fn dimming(&self, scale: f32) -> [f32; 2] {
        let up = scale * f32::from(self.darkness[1]) / f32::from(DARKNESS_TICKS);
        let turn = (self.age % (2 * PULSE_TICKS)) as f32 / PULSE_TICKS as f32;
        let pulse = (turn * std::f32::consts::PI).cos().max(0.0);
        [PULSE_DEPTH * scale * up * pulse, up]
    }

    pub fn water(&self) -> f32 {
        water_sight(f32::from(self.water))
    }
}

/// What a camera at `eye` is in.
pub fn medium_at(world: &impl CollisionWorld, eye: [f64; 3]) -> FogMedium {
    let [x, y, z] = eye.map(|v| v.floor() as i32);
    if world.block_physics(x, y, z).kind == BlockKind::PowderSnow {
        FogMedium::PowderSnow
    } else if point_in_water(world, eye) {
        FogMedium::Water
    } else if point_in_lava(world, eye) {
        FogMedium::Lava
    } else {
        FogMedium::Air
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(ticks: i32, mut left: Left) -> SightState {
        let mut state = SightState::default();
        for _ in 0..ticks {
            state.tick(None, left, false);
            left = left.map(|left| if left < 0 { left } else { left - 1 });
        }
        state
    }

    /// The Brightness option under an effect of 40 ticks shows the ticks of darkness
    /// (`g10_10` of run 52121557214): 17 of 22 with 23 ticks to go, gone with 6.
    #[test]
    fn a_short_darkness_turns_round_before_it_is_complete() {
        let at = |left: i32| after(40 - left, Some(39)).darkness(1.0) * 22.0;
        for (left, ticks) in [
            (39, 1.0),
            (30, 10.0),
            (23, 17.0),
            (22, 16.0),
            (7, 1.0),
            (6, 0.0),
        ] {
            assert!((at(left) - ticks).abs() < 1e-3, "{left}: {}", at(left));
        }
    }

    #[test]
    fn an_endless_darkness_stays_and_ends_at_once_when_taken_away() {
        let mut state = after(100, Some(-1));
        assert_eq!(state.darkness(0.3), 1.0);
        state.tick(None, None, false);
        assert_eq!(state.darkness(0.0), 0.0);
        state.darken_at_once();
        assert_eq!(state.darkness(0.0), 1.0);
    }

    /// `g05_10`, `g10_05` and `g05_05` of run 52121557214: ticks from the height of the pulse and
    /// what was missing of the light.
    #[test]
    fn the_pulse_is_as_deep_as_the_real_one() {
        let mut state = after(80, Some(-1));
        for (option, at, real) in [
            (1.0, 11, 0.2918),
            (1.0, 13, 0.2353),
            (1.0, 15, 0.1741),
            (1.0, 19, 0.0375),
            (1.0, 21, 0.0),
            (1.0, 40, 0.0),
            (1.0, 65, 0.1741),
            (0.5, 0, 0.1135),
            (0.5, 10, 0.0811),
        ] {
            state.age = 800 + at;
            let [light, brightness] = state.dimming(option);
            assert!((light - real).abs() < 0.005, "{at}: {light} {real}");
            assert_eq!(brightness, option);
        }
        assert_eq!(state.dimming(0.0), [0.0; 2]);
    }

    #[test]
    fn darkness_moves_within_a_tick() {
        assert!((after(3, Some(-1)).darkness(0.5) * 22.0 - 2.5).abs() < 1e-4);
    }

    #[test]
    fn the_eyes_lose_the_water_ten_times_faster() {
        let mut state = SightState::default();
        for _ in 0..700 {
            state.tick(None, None, true);
        }
        assert_eq!(state.water(), 1.0);
        for _ in 0..20 {
            state.tick(None, None, false);
        }
        assert!((state.water() - water_sight(400.0)).abs() < 1e-6);
    }
}
