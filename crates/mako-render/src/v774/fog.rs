//! The fog of 1.21.11: what the eye is in, blindness, darkness and boss bars, as ranges and
//! colours. Everything is measured on white and black concrete at known distances from the eye
//! (`1.21.11-vision-ramps`, `-vision-media`, `-vision-worlds`, `-vision-more`,
//! `-dimension-vision`); the ranges of the dimensions are those of the game's own data files.

use crate::daylight::night_vision_scale;

/// What the camera is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FogMedium {
    #[default]
    Air,
    Water,
    Lava,
    PowderSnow,
}

/// `visual/fog_start_distance` and `visual/fog_end_distance` where a dimension type has none.
pub const AIR_RANGE: [f32; 2] = [0.0, 1024.0];
/// The same of `data/minecraft/dimension_type/the_nether.json`.
pub const NETHER_RANGE: [f32; 2] = [10.0, 96.0];
/// `visual/water_fog_end_distance` where a biome does not change it.
pub const WATER_END: f32 = 96.0;
/// `visual/water_fog_color` where a biome has none.
pub const WATER_COLOR: [u8; 3] = [0x05, 0x05, 0x33];
const WATER_START: f32 = -8.0;
/// The share of the water's range that is clear on the first tick under water.
const FIRST_SIGHT: f32 = 0.25;
const LAVA_COLOR: [f32; 3] = [0.6, 0.1, 0.0];
const POWDER_SNOW_COLOR: [f32; 3] = [159.0 / 255.0, 187.0 / 255.0, 204.0 / 255.0];
const LAVA_RANGE: [f32; 2] = [0.25, 1.0];
const LAVA_FIRE_RESISTANCE_RANGE: [f32; 2] = [0.0, 5.0];
const POWDER_SNOW_RANGE: [f32; 2] = [0.0, 2.0];
const SPECTATOR_START: f32 = -8.0;
const SPECTATOR_SHARE: f32 = 0.5;
const BLINDNESS_END: f32 = 5.0;
const BLINDNESS_START_SHARE: f32 = 0.25;
/// Blindness lets go over its last ticks.
const BLINDNESS_FADE: f32 = 20.0;
const DARKNESS_END: f32 = 15.0;
const DARKNESS_START_SHARE: f32 = 0.75;
/// How much of the render distance lies in the fog that hides the edge of the loaded world, and
/// how many blocks at the least.
const EDGE_SHARE: f32 = 0.1;
const EDGE_LEAST: f32 = 4.0;
/// The End's `visual/fog_color` of `data/minecraft/dimension_type/the_end.json`.
pub const END_COLOR: [u8; 3] = [0x18, 0x13, 0x18];
/// What a wither's bar leaves of the fog's colour.
const WITHER: [f32; 3] = [0.7, 0.6, 0.6];

/// The night in `visual/fog_color` of `data/minecraft/timeline/day.json`; `visual/sky_color` goes
/// to black at the same keyframes.
const NIGHT_FOG: [f32; 3] = [15.0 / 255.0, 15.0 / 255.0, 22.0 / 255.0];
const DAY_TICKS: f64 = 24_000.0;
const DUSK: [f32; 2] = [11_867.0, 13_670.0];
const DAWN: [f32; 2] = [22_330.0, 24_133.0];
/// The air's fog with the bar of an ender dragon, at 4, 8 and 16 chunks alike.
const DRAGON_RANGE: [f32; 2] = [0.0, 96.0];

/// How far the colours of the sky and the fog have gone over into the night, 0 to 1.
fn night_share(time: f64) -> f32 {
    let time = time.rem_euclid(DAY_TICKS) as f32;
    let time = if time < DAWN[1] - DAY_TICKS as f32 {
        time + DAY_TICKS as f32
    } else {
        time
    };
    let ramp = |[from, to]: [f32; 2]| ((time - from) / (to - from)).clamp(0.0, 1.0);
    ramp(DUSK) - ramp(DAWN)
}

/// The sky colour of a biome at `time`.
pub fn sky_at(time: f64, sky: [f32; 3]) -> [f32; 3] {
    let day = 1.0 - night_share(time);
    sky.map(|c| c * day)
}

/// The fog colour of a biome at `time`.
pub fn fog_at(time: f64, fog: [f32; 3]) -> [f32; 3] {
    let night = night_share(time);
    [0, 1, 2].map(|i| whole(fog[i] * (1.0 + (NIGHT_FOG[i] - 1.0) * night)))
}

/// The fog takes on some of the sky's colour, more with a shorter render distance.
pub fn toward_sky(fog: [f32; 3], sky: [f32; 3], chunks: u32) -> [f32; 3] {
    let share = 1.0 - (0.25 + 0.75 * chunks.min(32) as f32 / 32.0).powf(0.25);
    [0, 1, 2].map(|i| whole(fog[i] + (sky[i] - fog[i]) * share))
}

/// The real client keeps the fog colour in whole 255ths: a dark one that night vision lifts shows
/// it (9, 10, 19 becomes 121, 134, 255).
fn whole(c: f32) -> f32 {
    (c * 255.0 + 1e-3).floor() / 255.0
}

/// The fog range of the overworld's air with this much rain in it ([`rain_haze`]). Fitted on black
/// concrete up to 190 blocks away (runs 52117238316 and 52118425237, rms 0.3 of 255).
pub fn rain_range(haze: f32) -> [f32; 2] {
    let [start, end] = AIR_RANGE;
    [start - 160.0 * haze, end - 256.0 * haze]
}

/// The haze a tick later: it follows the rain level by a fifth, less with a roof above the eye
/// (its cell's sky light from 15 down to 8) and half as thick where the biome has no rain.
pub fn rain_haze(haze: f32, rain: f32, sky_light: u8, biome_rains: bool) -> f32 {
    let open = ((f32::from(sky_light) - 8.0) / 7.0).clamp(0.0, 1.0);
    let target = rain * open * if biome_rains { 1.0 } else { 0.5 };
    haze + (target - haze) * 0.2
}

/// What the fog depends on besides the sky.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sight {
    pub medium: FogMedium,
    pub spectator: bool,
    pub fire_resistance: bool,
    /// The fog range of the dimension's air.
    pub air_range: [f32; 2],
    /// Whether a boss bar brings the fog of the ender dragon.
    pub dragon: bool,
    /// The biome's water fog.
    pub water_color: [f32; 3],
    pub water_end: f32,
    /// How far the eyes have got used to the water, 0 to 1 ([`water_sight`]).
    pub water_sight: f32,
    /// How much of a blindness is left, 1 until its last ticks and 0 without one.
    pub blindness: f32,
    /// How far darkness has come up, 0 to 1.
    pub darkness: f32,
    /// How far the bar of a wither has darkened the air, 0 to 1.
    pub wither: f32,
}

impl Default for Sight {
    fn default() -> Self {
        Self {
            medium: FogMedium::Air,
            spectator: false,
            fire_resistance: false,
            air_range: AIR_RANGE,
            dragon: false,
            water_color: WATER_COLOR.map(|c| f32::from(c) / 255.0),
            water_end: WATER_END,
            water_sight: 1.0,
            blindness: 0.0,
            darkness: 0.0,
            wither: 0.0,
        }
    }
}

/// How far the eyes have got used to the water after so many ticks in it.
pub fn water_sight(ticks: f32) -> f32 {
    0.6 * (ticks / 100.0).clamp(0.0, 1.0) + 0.4 * ((ticks - 100.0) / 500.0).clamp(0.0, 1.0)
}

/// The share of a blindness with `left` ticks to go; an endless one has a negative time.
pub fn blindness_share(left: i32) -> f32 {
    if left < 0 {
        1.0
    } else {
        (left as f32 / BLINDNESS_FADE).min(1.0)
    }
}

impl Sight {
    /// Neither lava nor powder snow lets blindness or darkness through.
    fn dense(&self) -> bool {
        matches!(self.medium, FogMedium::Lava | FogMedium::PowderSnow)
    }

    /// How much is left of the light in the fog and of the view.
    fn clear(&self) -> f32 {
        if self.dense() {
            1.0
        } else if self.blindness > 0.0 {
            1.0 - self.blindness
        } else {
            1.0 - self.darkness
        }
    }

    /// Whether blindness, darkness or the dragon's fog is there at all: the sky and everything in
    /// it are gone from their first tick to their last.
    pub fn hides_sky(&self) -> bool {
        self.blindness > 0.0 || self.darkness > 0.0 || self.dragon
    }

    /// Start and end of the fog by distance from the eye. `view` is the render distance in blocks.
    pub fn range(&self, view: f32) -> [f32; 2] {
        match self.medium {
            FogMedium::Lava | FogMedium::PowderSnow if self.spectator => {
                [SPECTATOR_START, view * SPECTATOR_SHARE]
            }
            FogMedium::Lava if self.fire_resistance => LAVA_FIRE_RESISTANCE_RANGE,
            FogMedium::Lava => LAVA_RANGE,
            FogMedium::PowderSnow => POWDER_SNOW_RANGE,
            _ if self.blindness > 0.0 => {
                let end = view + (BLINDNESS_END - view) * self.blindness;
                [end * BLINDNESS_START_SHARE, end]
            }
            _ if self.darkness > 0.0 => {
                let end = view + (DARKNESS_END - view) * self.darkness;
                [end * DARKNESS_START_SHARE, end]
            }
            FogMedium::Water => [
                WATER_START,
                self.water_end * self.water_sight.max(FIRST_SIGHT),
            ],
            FogMedium::Air if self.dragon => DRAGON_RANGE,
            FogMedium::Air => self.air_range,
        }
    }

    /// The colour of the fog. `air` is that of the air at this time and place.
    pub fn color(&self, air: [f32; 3], night_vision: f32) -> [f32; 3] {
        let base = match self.medium {
            FogMedium::Air => [0, 1, 2].map(|i| air[i] * (1.0 + (WITHER[i] - 1.0) * self.wither)),
            FogMedium::Water => self.water_color,
            FogMedium::Lava => return LAVA_COLOR,
            FogMedium::PowderSnow => POWDER_SNOW_COLOR,
        };
        let clear = self.clear();
        let dimmed = base.map(|c| c * clear * clear);
        let dimmed = if self.medium == FogMedium::Air && clear < 1.0 {
            dimmed.map(whole)
        } else {
            dimmed
        };
        let lift = if self.medium == FogMedium::Water {
            self.water_sight
        } else if self.clear() < 1.0 {
            0.0
        } else {
            night_vision
        };
        night_vision_scale(dimmed, lift)
    }
}

/// Start and end of the fog that hides the edge of the loaded world, by the larger of the
/// distance over the ground and the height.
pub fn edge_range(view: f32) -> [f32; 2] {
    [view - (view * EDGE_SHARE).max(EDGE_LEAST), view]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(ours: &[f32], real: &[f32], slack: f32) {
        for (o, r) in ours.iter().zip(real) {
            assert!((o - r).abs() <= slack, "{ours:?} {real:?}");
        }
    }

    fn byte(color: [f32; 3]) -> [f32; 3] {
        color.map(|c| c * 255.0)
    }

    const DAY: [f32; 3] = [184.0 / 255.0, 210.0 / 255.0, 1.0];
    const PLAINS_FOG: [f32; 3] = [192.0 / 255.0, 216.0 / 255.0, 1.0];
    /// The scenes stand in a patch of plains; the sky is that of the void around it.
    const VOID_SKY: [f32; 3] = [123.0 / 255.0, 164.0 / 255.0, 1.0];

    /// Horizons of `r02` to `r16` (run 52119622106) and `m0_mix` (run 52118979221).
    #[test]
    fn the_colour_of_the_air_is_the_real_one() {
        let at = |time, chunks| {
            byte(toward_sky(
                fog_at(time, PLAINS_FOG),
                sky_at(time, VOID_SKY),
                chunks,
            ))
        };
        near(&at(6000.0, 2), &[173.0, 202.0, 255.0], 0.1);
        near(&at(6000.0, 8), &[179.0, 206.0, 255.0], 0.1);
        near(&at(6000.0, 16), &[184.0, 210.0, 255.0], 0.1);
        near(&at(18_000.0, 16), &[9.0, 10.0, 19.0], 0.1);
        assert_eq!(at(133.0, 16), at(24_133.0, 16));
        assert_eq!(at(0.0, 16), at(24_000.0, 16));
    }

    /// `n2_dragon` of run 52122509791 and `n0_nether` of run 52121520198.
    #[test]
    fn the_end_and_the_nether_fog_like_the_real_ones() {
        let end = toward_sky(END_COLOR.map(|c| f32::from(c) / 255.0), [0.0; 3], 16);
        let dragon = Sight {
            dragon: true,
            ..Sight::default()
        };
        near(&byte(dragon.color(end, 0.0)), &[21.0, 16.0, 21.0], 0.1);
        near(&byte(dragon.color(end, 1.0)), &[255.0, 194.0, 255.0], 1.0);
        near(
            &byte(toward_sky(
                END_COLOR.map(|c| f32::from(c) / 255.0),
                [0.0; 3],
                4,
            )),
            &[18.0, 14.0, 18.0],
            0.1,
        );
        assert!(dragon.hides_sky());
        let nether = [46.0 / 255.0, 8.0 / 255.0, 9.0 / 255.0];
        near(
            &byte(Sight::default().color(nether, 1.0)),
            &[255.0, 44.0, 49.0],
            1.0,
        );
    }

    fn blind(left: i32) -> Sight {
        Sight {
            blindness: blindness_share(left),
            ..Sight::default()
        }
    }

    /// Fits to `b0_blind` of run 52118979221, 16 chunks: ticks left, start, end, fog colour.
    #[test]
    fn blindness_ends_like_the_real_one() {
        for (left, range, color) in [
            (99, [1.2, 5.0], [0.0; 3]),
            (20, [1.2, 5.0], [0.0; 3]),
            (19, [4.36, 17.55], [0.0; 3]),
            (17, [10.66, 42.61], [4.0, 4.0, 5.0]),
            (13, [23.16, 92.89], [22.0, 25.0, 31.0]),
            (10, [32.59, 130.74], [46.0, 52.0, 63.0]),
            (5, [47.56, 194.0], [103.0, 118.0, 143.0]),
            (1, [61.0, 243.0], [166.0, 189.0, 230.0]),
        ] {
            let sight = blind(left);
            near(&sight.range(256.0), &range, 1.2);
            near(&byte(sight.color(DAY, 0.0)), &color, 1.1);
            assert!(sight.hides_sky());
        }
        assert_eq!(blind(-1), blind(400));
        assert_eq!(blind(0).range(256.0), AIR_RANGE);
    }

    /// `d0_dark` of the same run: 22 ticks up, with the part of the tick, then 15 blocks.
    #[test]
    fn darkness_comes_up_like_the_real_one() {
        for (ticks, end, color) in [
            (0.46, 251.0, [176.0, 201.0, 244.0]),
            (6.1, 189.0, [96.0, 109.0, 133.0]),
            (11.4, 131.0, [42.0, 48.0, 59.0]),
            (18.4, 53.26, [4.0, 5.0, 6.0]),
            (19.44, 43.09, [2.0, 2.0, 3.0]),
            (21.34, 22.23, [0.0; 3]),
            (22.0, 15.0, [0.0; 3]),
        ] {
            let sight = Sight {
                darkness: ticks / 22.0,
                ..Sight::default()
            };
            let [start, far] = sight.range(256.0);
            near(&[start, far], &[end * 0.75, end], 1.3);
            near(&byte(sight.color(DAY, 0.0)), &color, 1.1);
        }
    }

    #[test]
    fn blindness_goes_before_darkness_and_night_vision_lifts_neither() {
        let both = Sight {
            darkness: 1.0,
            ..blind(-1)
        };
        assert_eq!(both.range(256.0), [1.25, 5.0]);
        let dark = Sight {
            darkness: 5.3 / 22.0,
            ..Sight::default()
        };
        let night = [9.0, 10.0, 19.0].map(|c| c / 255.0);
        assert!(dark.color(night, 1.0)[2] < night[2]);
        near(
            &byte(Sight::default().color(night, 1.0)),
            &[121.0, 134.0, 255.0],
            1.0,
        );
    }

    /// `a0_wither` of run 52121520198.
    #[test]
    fn a_wither_darkens_the_air() {
        let sight = |wither| Sight {
            wither,
            ..Sight::default()
        };
        near(
            &byte(sight(1.0).color(DAY, 0.0)),
            &[129.0, 126.0, 153.0],
            0.6,
        );
        near(
            &byte(sight(0.525).color(DAY, 0.0)),
            &[155.0, 166.0, 202.0],
            1.1,
        );
    }

    /// `w0_plains` of run 52119217130: ticks in the water, fog end and fog colour behind the
    /// overlay, which takes 4 of 100.
    #[test]
    fn water_clears_up_like_the_real_one() {
        for (ticks, end, blue) in [
            (0.0, 24.0, 52.1),
            (18.5, 24.0, 74.0),
            (38.0, 24.0, 99.0),
            (58.0, 34.0, 121.9),
            (98.0, 57.6, 170.8),
            (398.0, 80.0, 222.0),
            (600.0, 96.0, 255.0),
        ] {
            let sight = Sight {
                medium: FogMedium::Water,
                water_sight: water_sight(ticks),
                ..Sight::default()
            };
            near(&sight.range(256.0), &[-8.0, end], 1.5);
            near(&byte(sight.color(DAY, 0.0))[2..], &[blue], 3.0);
        }
    }

    #[test]
    fn darkness_leaves_the_colour_of_clear_water_until_it_is_complete() {
        let at = |darkness| Sight {
            medium: FogMedium::Water,
            darkness,
            ..Sight::default()
        };
        near(&byte(at(0.82).color(DAY, 0.0)), &[25.0, 25.0, 255.0], 0.5);
        assert_eq!(at(1.0).color(DAY, 0.0), [0.0; 3]);
        assert_eq!(at(1.0).range(256.0), [11.25, 15.0]);
    }

    /// `l0_lava` and `p0_snow` of run 52119217130.
    #[test]
    fn lava_and_powder_snow_take_no_notice_of_blindness() {
        for medium in [FogMedium::Lava, FogMedium::PowderSnow] {
            let plain = Sight {
                medium,
                ..Sight::default()
            };
            let blind = Sight {
                medium,
                darkness: 1.0,
                ..blind(-1)
            };
            assert_eq!(plain.range(256.0), blind.range(256.0));
            assert_eq!(plain.color(DAY, 0.0), blind.color(DAY, 0.0));
            let spectator = Sight {
                spectator: true,
                ..plain
            };
            assert_eq!(spectator.range(256.0), [-8.0, 128.0]);
        }
        let snow = Sight {
            medium: FogMedium::PowderSnow,
            ..Sight::default()
        };
        near(&byte(snow.color(DAY, 0.0)), &[159.0, 187.0, 204.0], 1.0);
        near(&byte(snow.color(DAY, 1.0)), &[199.0, 234.0, 255.0], 1.0);
    }

    #[test]
    fn rain_hazes_the_air_like_the_real_one() {
        for (haze, range) in [
            (0.44, [-62.0, 926.0]),
            (0.69, [-102.0, 861.0]),
            (0.95, [-143.0, 794.0]),
            (1.0, [-160.0, 768.0]),
        ] {
            near(&rain_range(haze), &range, 15.0);
        }
        let settled =
            |light, rains| (0..100).fold(0.0, |haze, _| rain_haze(haze, 1.0, light, rains));
        for (light, real) in [
            (15, 1.0),
            (13, 0.69),
            (12, 0.57),
            (11, 0.4),
            (10, 0.28),
            (8, 0.0),
        ] {
            near(&[settled(light, true)], &[real], 0.04);
        }
        near(&[settled(15, false)], &[0.5], 0.01);
    }

    /// `r04` to `r12` of run 52119622106: half of the edge is fog at these distances.
    #[test]
    fn the_edge_of_the_world_is_the_last_tenth() {
        for (chunks, half) in [
            (2.0, 30.2),
            (4.0, 60.8),
            (5.0, 76.0),
            (6.0, 91.2),
            (10.0, 152.0),
        ] {
            let [start, end] = edge_range(chunks * 16.0);
            near(&[(start + end) / 2.0], &[half], 0.3);
        }
    }
}
