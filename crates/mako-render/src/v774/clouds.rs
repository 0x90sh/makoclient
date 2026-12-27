//! The colour and the reach of the 1.21.11 clouds.

use crate::clouds::{
    CloudLayer, CloudVertex, MODERN_LAYER, SHADE_X, SHADE_Z, THICKNESS, Weather, push_quad,
};

const DAY: f64 = 24_000.0;
/// `visual/cloud_color` in the game's `timeline/day.json`: white by day, (25, 25, 38) by night,
/// straight lines between these times.
const NIGHT: [f32; 3] = [25.0 / 255.0, 25.0 / 255.0, 38.0 / 255.0];
const DUSK: [f32; 2] = [11_867.0, 13_670.0];
const DAWN: [f32; 2] = [22_330.0, 24_133.0];
/// What full rain and a full thunderstorm take from the colour (real frames at noon 0.61 and 0.147
/// of it are left, at midnight 0.61, run 52117863699).
const RAIN: f32 = 0.39;
const THUNDER: f32 = 0.853;
const CHUNK: f32 = 16.0;

/// The cloud layer at a time of day, in the weather (the thunder level times the rain level) and
/// with the Cloud Distance option in chunks.
pub fn layer(time: f64, weather: Weather, chunks: i32) -> CloudLayer {
    CloudLayer {
        color: color(time, weather),
        reach: MODERN_LAYER.reach.min(chunks.max(0) as f32 * CHUNK),
        ..MODERN_LAYER
    }
}

/// The layer with the colour and the height a dimension type gives its clouds. The time of day and
/// the weather darken that colour like the white of the overworld.
pub fn of_dimension(
    layer: CloudLayer,
    color: Option<[u8; 3]>,
    height: Option<f32>,
) -> CloudLayer {
    let [r, g, b] = color.unwrap_or([255; 3]).map(|c| f32::from(c) / 255.0);
    let [lit_r, lit_g, lit_b] = layer.color;
    CloudLayer {
        color: [lit_r * r, lit_g * g, lit_b * b],
        height: height.map_or(layer.height, f64::from),
        ..layer
    }
}

/// The four walls of the cell the eye is in. From the inside of a cloud the real client shows
/// them, however far the cloud goes on (`1.21.11-shots-cloud-inside`, run 52127069485).
pub fn push_walls(out: &mut Vec<CloudVertex>, cell: f32) {
    let top = THICKNESS;
    for at in [0.0, cell] {
        push_quad(
            out,
            [
                [0.0, 0.0, at],
                [cell, 0.0, at],
                [cell, top, at],
                [0.0, top, at],
            ],
            SHADE_Z,
        );
        push_quad(
            out,
            [
                [at, 0.0, 0.0],
                [at, top, 0.0],
                [at, top, cell],
                [at, 0.0, cell],
            ],
            SHADE_X,
        );
    }
}

fn color(time: f64, weather: Weather) -> [f32; 3] {
    let time = time.rem_euclid(DAY) as f32;
    let way = |[from, to]: [f32; 2], at: f32| ((at - from) / (to - from)).clamp(0.0, 1.0);
    let night = if time < DUSK[0] {
        1.0 - way(DAWN, time + DAY as f32)
    } else {
        way(DUSK, time) - way(DAWN, time)
    };
    let thunder = weather.thunder.clamp(0.0, 1.0);
    let rain = (weather.rain.clamp(0.0, 1.0) - thunder).max(0.0);
    let left = (1.0 - RAIN * rain) * (1.0 - THUNDER * thunder);
    NIGHT.map(|dark| (1.0 + (dark - 1.0) * night) * left)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Colours read off the undersides of the real client's clouds.
    #[test]
    fn the_colour_follows_the_real_frames() {
        for (time, rain, thunder, real) in [
            (6000.0, 0.0, 0.0, [1.0, 1.0]),
            (12_300.0, 0.0, 0.0, [0.79, 0.789]),
            (12_800.0, 0.0, 0.0, [0.539, 0.558]),
            (13_300.0, 0.0, 0.0, [0.283, 0.326]),
            (18_000.0, 0.0, 0.0, [0.093, 0.157]),
            (22_800.0, 0.0, 0.0, [0.332, 0.375]),
            (23_300.0, 0.0, 0.0, [0.585, 0.607]),
            (6000.0, 0.49, 0.0, [0.808, 0.821]),
            (6000.0, 1.0, 0.0, [0.608, 0.626]),
            (6000.0, 1.0, 0.49, [0.460, 0.472]),
            (6000.0, 1.0, 1.0, [0.145, 0.151]),
            (18_000.0, 1.0, 0.0, [0.058, 0.093]),
        ] {
            let ours = color(time, Weather { rain, thunder });
            for (c, r) in ours.into_iter().zip([real[0], real[0], real[1]]) {
                assert!((c - r).abs() < 0.02, "{time} {rain} {thunder}: {ours:?}");
            }
        }
        assert_eq!(
            color(0.0, Weather::default()),
            color(24_000.0, Weather::default())
        );
    }

    #[test]
    fn the_walls_stand_around_the_cell_of_the_eye() {
        let mut out = Vec::new();
        push_walls(&mut out, 12.0);
        assert_eq!(out.len(), 24);
        assert!(out.iter().all(|v| {
            let [x, y, z] = v.pos;
            [0.0, 4.0].contains(&y) && [0.0, 12.0].contains(&x) && [0.0, 12.0].contains(&z)
        }));
    }

    #[test]
    fn the_distance_option_shortens_the_reach_only() {
        let reach = |chunks| layer(6000.0, Weather::default(), chunks).reach;
        assert_eq!(
            [reach(128), reach(64), reach(16), reach(2)],
            [1024.0, 1024.0, 256.0, 32.0]
        );
        assert_eq!(reach(-5), 0.0);
    }
}
