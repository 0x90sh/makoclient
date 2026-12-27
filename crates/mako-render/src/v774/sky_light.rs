//! The light of the sky in 1.21.11: how bright and which colour it is at a time of day and in the
//! weather, per dimension type.
//!
//! The keyframes are those of `data/minecraft/timeline/day.json` in the player's jar. What rain,
//! thunder and lightning do to them is measured on white concrete under sixteen sky light levels
//! (`1.21.11-light-map`).

use crate::daylight::WeatherView;

const DAY: f64 = 24_000.0;
/// `visual/sky_light_factor` and the red and green of `visual/sky_light_color` (blue stays 1) as
/// they go from day to night.
const NIGHT_FACTOR: f32 = 0.24;
const NIGHT_COLOR: [f32; 3] = [122.0 / 255.0, 122.0 / 255.0, 1.0];
const KEYS: [(f32, f32); 4] = [
    (730.0, 0.0),
    (11_270.0, 0.0),
    (13_140.0, 1.0),
    (22_860.0, 1.0),
];
/// The same for `gameplay/sky_light_level`, which loses 11 of 15 levels by night.
const LEVEL_KEYS: [(f32, f32); 4] = [
    (133.0, 0.0),
    (11_867.0, 0.0),
    (13_670.0, 1.0),
    (22_330.0, 1.0),
];
const NIGHT_LEVELS_LOST: f32 = 11.0;
/// How far full rain and a full thunderstorm move the sky light from its own value to that of the
/// night (measured 0.313 and 0.526).
const RAIN: f32 = 0.3125;
const THUNDER: f32 = 0.527_34;

/// What a dimension type says about its light.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DimensionLight {
    /// `ambient_light`: the share of the light that is there without any source.
    pub ambient: f32,
    /// Whether that share has the hue of the End.
    pub end: bool,
    /// `visual/sky_light_factor`.
    pub sky_factor: f32,
    /// `visual/sky_light_color`.
    pub sky_color: [f32; 3],
    /// Whether the day timeline and the weather change the sky light.
    pub day_cycle: bool,
}

impl DimensionLight {
    pub const OVERWORLD: Self = Self {
        ambient: 0.0,
        end: false,
        sky_factor: 1.0,
        sky_color: [1.0; 3],
        day_cycle: true,
    };

    /// `ambient_light`, `visual/sky_light_factor` and `visual/sky_light_color` of
    /// `data/minecraft/dimension_type/the_nether.json` and `the_end.json`.
    pub const NETHER: Self = Self {
        ambient: 0.1,
        end: false,
        sky_factor: 0.0,
        sky_color: NIGHT_COLOR,
        day_cycle: false,
    };
    pub const END: Self = Self {
        ambient: 0.25,
        end: true,
        sky_factor: 0.0,
        sky_color: [229.0 / 255.0, 128.0 / 255.0, 1.0],
        day_cycle: false,
    };

    /// The light of the vanilla dimension type of this name; the overworld's for any other.
    pub fn named(name: &str) -> Self {
        match name {
            "minecraft:the_nether" => Self::NETHER,
            "minecraft:the_end" => Self::END,
            _ => Self::OVERWORLD,
        }
    }

    /// The colour a surface under full sky light gets from the sky at `time`.
    pub fn sky(&self, time: f64, weather: WeatherView) -> [f32; 3] {
        if !self.day_cycle {
            return self.sky_color.map(|c| c * self.sky_factor);
        }
        let night = night_share(time);
        let storm = storm_share(weather);
        let mix = |day: f32, dark: f32| {
            let now = day * (1.0 + (dark - 1.0) * night);
            now + (dark - now) * storm
        };
        // A lightning flash gives the sky light its full strength and leaves its colour.
        let factor = if weather.flash > 0.0 {
            1.0
        } else {
            mix(self.sky_factor, NIGHT_FACTOR)
        };
        [0, 1, 2].map(|i| mix(self.sky_color[i], NIGHT_COLOR[i]) * factor)
    }
}

impl Default for DimensionLight {
    fn default() -> Self {
        Self::OVERWORLD
    }
}

/// How many levels the sky light is lower than what the chunks say, for what the game does with
/// the light at the player (`gameplay/sky_light_level`: 15 by day, 4 by night, in the weather as
/// far from it as the sky light itself). The strength of the vignette shows it: 0.66 at 12700 is
/// level 10, and rain and thunder close in as this says (run 52115895737).
pub fn sky_darkening(time: f64, weather: WeatherView) -> u8 {
    let night = share(&LEVEL_KEYS, time);
    let dark = night + (1.0 - night) * storm_share(weather);
    (dark * NIGHT_LEVELS_LOST) as u8
}

/// How far the day has gone over into the night, 0 to 1.
pub fn night_share(time: f64) -> f32 {
    share(&KEYS, time)
}

fn share(keys: &[(f32, f32); 4], time: f64) -> f32 {
    let time = time.rem_euclid(DAY) as f32;
    let [first, .., last] = *keys;
    let after = keys.iter().position(|key| time < key.0);
    let ((t0, v0), (t1, v1), time) = match after {
        Some(0) => ((last.0 - DAY as f32, last.1), first, time),
        Some(i) => (keys[i - 1], keys[i], time),
        None => (last, (first.0 + DAY as f32, first.1), time),
    };
    v0 + (v1 - v0) * (time - t0) / (t1 - t0)
}

/// How far the weather moves the sky light to that of the night, 0 to 1. `thunder` is the thunder
/// level times the rain level, as the renderer gets it.
fn storm_share(weather: WeatherView) -> f32 {
    let thunder = weather.thunder.clamp(0.0, 1.0);
    let rain = (weather.rain.clamp(0.0, 1.0) - thunder).max(0.0);
    1.0 - (1.0 - RAIN * rain) * (1.0 - THUNDER * thunder)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn weather(rain: f32, thunder: f32) -> WeatherView {
        WeatherView {
            rain,
            thunder,
            ..WeatherView::default()
        }
    }

    fn near(ours: [f32; 3], real: [f32; 2]) {
        for (c, r) in ours.into_iter().zip([real[0], real[0], real[1]]) {
            assert!((c - r).abs() < 0.012, "{ours:?} {real:?}");
        }
    }

    /// Red and green, and blue, fitted to the real client's light map (run 52115891816).
    #[test]
    fn the_sky_light_follows_the_measured_day() {
        for (time, real) in [
            (6000.0, [1.0, 1.0]),
            (12_300.0, [0.4145, 0.5863]),
            (12_600.0, [0.2896, 0.4635]),
            (13_000.0, [0.1533, 0.2995]),
            (18_000.0, [0.1155, 0.2420]),
            (23_300.0, [0.2529, 0.4224]),
            (23_700.0, [0.4160, 0.5866]),
        ] {
            near(DimensionLight::OVERWORLD.sky(time, weather(0.0, 0.0)), real);
        }
    }

    #[test]
    fn rain_and_thunder_move_it_to_the_night() {
        for (rain, thunder, real) in [
            (0.49, 0.0, [0.8147, 0.8886]),
            (1.0, 0.0, [0.6396, 0.7666]),
            (1.0, 0.25, [0.6160, 0.7518]),
            (1.0, 0.5, [0.5734, 0.7179]),
            (1.0, 0.74, [0.5114, 0.6698]),
            (1.0, 1.0, [0.4364, 0.6037]),
        ] {
            near(
                DimensionLight::OVERWORLD.sky(6000.0, weather(rain, thunder)),
                real,
            );
        }
        near(
            DimensionLight::OVERWORLD.sky(18_000.0, weather(1.0, 1.0)),
            [0.1155, 0.2418],
        );
    }

    #[test]
    fn a_flash_gives_full_strength_in_the_colour_of_the_moment() {
        let flash = |rain, thunder| WeatherView {
            flash: 0.4,
            ..weather(rain, thunder)
        };
        near(
            DimensionLight::OVERWORLD.sky(18_000.0, flash(0.0, 0.0)),
            [0.48, 1.0],
        );
        near(
            DimensionLight::OVERWORLD.sky(6000.0, flash(1.0, 1.0)),
            [0.7226, 1.0],
        );
    }

    #[test]
    fn a_dimension_without_the_day_keeps_its_own_light() {
        let end = DimensionLight::named("minecraft:the_end");
        assert_eq!(end.sky(6000.0, weather(1.0, 1.0)), [0.0; 3]);
        assert_eq!(
            end.sky(6000.0, weather(0.0, 0.0)),
            end.sky(18_000.0, weather(0.0, 0.0))
        );
    }

    #[test]
    fn the_light_at_the_player_loses_levels_by_night_and_in_the_weather() {
        let lost = |time, rain, thunder| sky_darkening(time, weather(rain, thunder));
        assert_eq!(lost(6000.0, 0.0, 0.0), 0);
        assert_eq!(lost(12_700.0, 0.0, 0.0), 5);
        assert_eq!(lost(18_000.0, 0.0, 0.0), 11);
        assert_eq!(lost(6000.0, 1.0, 0.0), 3);
        assert_eq!(lost(6000.0, 1.0, 1.0), 5);
        assert_eq!(lost(18_000.0, 1.0, 1.0), 11);
    }

    #[test]
    fn the_keyframes_join_over_midnight() {
        assert_eq!(night_share(22_860.0), 1.0);
        assert_eq!(night_share(730.0), 0.0);
        assert!((night_share(0.0) - night_share(24_000.0)).abs() < 1e-6);
        assert!((night_share(-100.0) - night_share(23_900.0)).abs() < 1e-6);
    }
}
