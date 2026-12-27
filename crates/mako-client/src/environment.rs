use mako_mods::{ENVIRONMENT, ModConfig, SettingValue};
use mako_render::daylight::{FOG_START_FRACTION, WeatherView};

use crate::mods::Mods;

const TIMES: [Option<f64>; 5] = [
    None,
    Some(1000.0),
    Some(6000.0),
    Some(12_000.0),
    Some(18_000.0),
];
const WEATHERS: [Option<(f32, f32)>; 4] =
    [None, Some((0.0, 0.0)), Some((1.0, 0.0)), Some((1.0, 1.0))];
const FOG_STARTS: [f32; 3] = [FOG_START_FRACTION, 0.9, 0.98];
const CUSTOM_TIME: usize = TIMES.len();
const CUSTOM_FOG: usize = FOG_STARTS.len();
const DAY_TICKS: f64 = 24_000.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    time: Option<f64>,
    weather: Option<(f32, f32)>,
    pub hide_clouds: bool,
    pub fog_start: f32,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            time: None,
            weather: None,
            hide_clouds: false,
            fog_start: FOG_START_FRACTION,
        }
    }
}

impl Look {
    pub fn read(mods: &Mods) -> Self {
        if !mods.active(ENVIRONMENT) {
            return Self::default();
        }
        let config = &mods.config;
        Self {
            time: match config.choice(ENVIRONMENT, "time") {
                CUSTOM_TIME => number(config, "custom_time")
                    .map(|ticks| f64::from(ticks).rem_euclid(DAY_TICKS)),
                choice => TIMES.get(choice).copied().flatten(),
            },
            weather: WEATHERS
                .get(config.choice(ENVIRONMENT, "weather"))
                .copied()
                .flatten(),
            hide_clouds: config.flag(ENVIRONMENT, "hide_clouds"),
            fog_start: match config.choice(ENVIRONMENT, "fog") {
                CUSTOM_FOG => number(config, "fog_distance")
                    .map_or(FOG_START_FRACTION, |percent| {
                        (percent / 100.0).clamp(0.5, 0.99)
                    }),
                choice => FOG_STARTS
                    .get(choice)
                    .copied()
                    .unwrap_or(FOG_START_FRACTION),
            },
        }
    }

    pub fn time(&self, server: f64) -> f64 {
        self.time.unwrap_or(server)
    }

    pub fn weather(&self, server: WeatherView) -> WeatherView {
        match self.weather {
            Some((rain, thunder)) => WeatherView {
                rain,
                thunder,
                flash: if thunder > 0.0 { server.flash } else { 0.0 },
                ..server
            },
            None => server,
        }
    }
}

fn number(config: &ModConfig, key: &str) -> Option<f32> {
    match config.value(ENVIRONMENT, key) {
        Some(SettingValue::Number(value)) if value.is_finite() => Some(value),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look(settings: &[(&str, SettingValue)]) -> Look {
        let mut mods = Mods::new(ModConfig::default(), None);
        mods.toggle(ENVIRONMENT);
        for (key, value) in settings {
            mods.config.set_value(ENVIRONMENT, key, *value);
        }
        Look::read(&mods)
    }

    #[test]
    fn server_values_pass_through_until_a_setting_is_chosen() {
        let server = WeatherView {
            rain: 0.4,
            thunder: 0.2,
            flash: 0.5,
            time: 3.0,
            ..WeatherView::default()
        };
        let off = Look::read(&Mods::new(ModConfig::default(), None));
        assert_eq!(off, Look::default());
        let plain = look(&[]);
        assert_eq!(plain.time(13_000.0), 13_000.0);
        assert_eq!(plain.weather(server), server);
        assert_eq!(plain.fog_start, FOG_START_FRACTION);
        assert!(!plain.hide_clouds);
    }

    #[test]
    fn chosen_time_weather_fog_and_clouds_replace_the_server_view() {
        let server = WeatherView {
            rain: 1.0,
            thunder: 1.0,
            flash: 0.5,
            time: 3.0,
            ..WeatherView::default()
        };
        let chosen = look(&[
            ("time", SettingValue::Choice(2)),
            ("weather", SettingValue::Choice(1)),
            ("fog", SettingValue::Choice(2)),
            ("hide_clouds", SettingValue::Bool(true)),
        ]);
        assert_eq!(chosen.time(18_000.0), 6000.0);
        let clear = chosen.weather(server);
        assert_eq!((clear.rain, clear.thunder, clear.flash), (0.0, 0.0, 0.0));
        assert_eq!(clear.time, 3.0);
        assert_eq!(chosen.fog_start, 0.98);
        assert!(chosen.hide_clouds);
    }

    #[test]
    fn custom_time_and_fog_distance_use_their_sliders() {
        let custom = look(&[
            ("time", SettingValue::Choice(5)),
            ("custom_time", SettingValue::Number(13_500.0)),
            ("fog", SettingValue::Choice(3)),
            ("fog_distance", SettingValue::Number(95.0)),
        ]);
        assert_eq!(custom.time(1000.0), 13_500.0);
        assert!((custom.fog_start - 0.95).abs() < 1e-6);
        let defaults = look(&[
            ("time", SettingValue::Choice(5)),
            ("fog", SettingValue::Choice(3)),
        ]);
        assert_eq!(defaults.time(1000.0), 6000.0);
        assert!((defaults.fog_start - 0.9).abs() < 1e-6);
    }

    #[test]
    fn the_changer_is_off_by_default() {
        let config = ModConfig::default();
        assert!(!config.enabled(ENVIRONMENT));
        assert_eq!(Look::read(&Mods::new(config, None)), Look::default());
    }
}
