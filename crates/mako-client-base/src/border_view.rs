use std::time::Instant;

use mako_world::{Border, BorderMotion};

const WALL_HEIGHT: f32 = 256.0;
const TILE_BLOCKS: f64 = 2.0;
const SCROLL_MILLIS: u128 = 3000;
const GROWING: [f32; 3] = [0.25, 1.0, 0.5];
const SHRINKING: [f32; 3] = [1.0, 0.1875, 0.1875];
const STATIONARY: [f32; 3] = [0.125, 0.625, 1.0];
const ALPHA_POWER: i32 = 4;
const VIGNETTE_RED: u32 = 0xff2020;
const VIGNETTE_PEAK: f32 = 0.6;
const VIGNETTE_STEPS: u32 = 48;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Wall {
    pub corners: [[f32; 3]; 4],
    pub tile: [[f32; 2]; 4],
    pub color: [f32; 4],
}

pub fn scroll(now: Instant, start: Instant) -> f32 {
    let millis = now.saturating_duration_since(start).as_millis() % SCROLL_MILLIS;
    millis as f32 / SCROLL_MILLIS as f32
}

pub fn walls(
    border: &Border,
    eye: [f64; 2],
    reach: f64,
    now: Instant,
    scroll: f32,
) -> [Option<Wall>; 4] {
    let [min_x, min_z, max_x, max_z] = border.bounds(now);
    let rgb = match border.motion(now) {
        BorderMotion::Growing => GROWING,
        BorderMotion::Shrinking => SHRINKING,
        BorderMotion::Stationary => STATIONARY,
    };
    let [ex, ez] = eye;
    let sides = [
        (ex - min_x, false, min_x, ez, min_z, max_z),
        (max_x - ex, false, max_x, ez, min_z, max_z),
        (ez - min_z, true, min_z, ex, min_x, max_x),
        (max_z - ez, true, max_z, ex, min_x, max_x),
    ];
    sides.map(|(distance, along_x, edge, around, low, high)| {
        if distance >= reach || reach <= 0.0 {
            return None;
        }
        let from = low.max(around - reach);
        let to = high.min(around + reach);
        if to <= from {
            return None;
        }
        let strength = (1.0 - distance.clamp(0.0, reach) / reach).powi(ALPHA_POWER) as f32;
        let base = (from / TILE_BLOCKS).floor() * TILE_BLOCKS;
        let u0 = ((from - base) / TILE_BLOCKS) as f32 + scroll;
        let u1 = ((to - base) / TILE_BLOCKS) as f32 + scroll;
        let v1 = WALL_HEIGHT / TILE_BLOCKS as f32;
        let point = |along: f64, y: f32| {
            if along_x {
                [along as f32, y, edge as f32]
            } else {
                [edge as f32, y, along as f32]
            }
        };
        Some(Wall {
            corners: [
                point(from, 0.0),
                point(to, 0.0),
                point(to, WALL_HEIGHT),
                point(from, WALL_HEIGHT),
            ],
            tile: [[u0, 0.0], [u1, 0.0], [u1, v1], [u0, v1]],
            color: [rgb[0], rgb[1], rgb[2], strength],
        })
    })
}

pub fn vignette_rects(
    size: (f32, f32),
    strength: f32,
) -> impl Iterator<Item = (f32, f32, f32, f32, u32, f32)> {
    let (w, h) = size;
    let depth = w.min(h) * 0.25;
    let strength = strength.clamp(0.0, 1.0);
    (0..VIGNETTE_STEPS).flat_map(move |step| {
        let inset = depth * step as f32 / VIGNETTE_STEPS as f32;
        let band = depth / VIGNETTE_STEPS as f32;
        let fade = 1.0 - step as f32 / VIGNETTE_STEPS as f32;
        let alpha = VIGNETTE_PEAK * strength * fade * fade;
        [
            (0.0, inset, w, band, VIGNETTE_RED, alpha),
            (0.0, h - inset - band, w, band, VIGNETTE_RED, alpha),
            (
                inset,
                inset + band,
                band,
                h - 2.0 * (inset + band),
                VIGNETTE_RED,
                alpha,
            ),
            (
                w - inset - band,
                inset + band,
                band,
                h - 2.0 * (inset + band),
                VIGNETTE_RED,
                alpha,
            ),
        ]
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn border(diameter: f64) -> Border {
        let mut border = Border::default();
        border.set_size(diameter);
        border
    }

    #[test]
    fn only_walls_within_reach_are_drawn() {
        let now = Instant::now();
        let walls = walls(&border(200.0), [95.0, 0.0], 16.0, now, 0.0);
        assert!(walls[1].is_some());
        assert!(walls[0].is_none() && walls[2].is_none() && walls[3].is_none());
        let east = walls[1].unwrap();
        assert_eq!(east.corners[0][0], 100.0);
        assert_eq!(east.corners[0][2], -16.0);
        assert_eq!(east.corners[1][2], 16.0);
        assert_eq!(east.corners[2][1], WALL_HEIGHT);
    }

    #[test]
    fn the_wall_fades_in_with_the_fourth_power_of_closeness() {
        let now = Instant::now();
        let at = |x: f64| {
            walls(&border(200.0), [x, 0.0], 16.0, now, 0.0)[1]
                .unwrap()
                .color[3]
        };
        assert_eq!(at(100.0), 1.0);
        assert!((at(92.0) - 0.0625).abs() < 1e-6);
        assert!(at(120.0) == 1.0);
    }

    #[test]
    fn the_colour_follows_the_motion() {
        let now = Instant::now();
        let colour = |border: &Border| {
            walls(border, [140.0, 0.0], 16.0, now, 0.0)[1]
                .unwrap()
                .color
        };
        assert_eq!(colour(&border(200.0))[..3], STATIONARY);
        let mut shrinking = Border::default();
        shrinking.lerp_size(300.0, 200.0, 60_000, now);
        assert_eq!(colour(&shrinking)[..3], SHRINKING);
        let mut growing = Border::default();
        growing.lerp_size(200.0, 300.0, 60_000, now);
        assert_eq!(colour(&growing)[..3], GROWING);
    }

    #[test]
    fn the_texture_coordinates_stay_small_and_scroll() {
        let now = Instant::now();
        let mut far = Border::default();
        far.set_center(1.0e6, 0.0);
        far.set_size(200.0);
        let wall = walls(&far, [1.0e6 + 99.0, 0.0], 16.0, now, 0.25)[1].unwrap();
        assert!(
            wall.tile
                .iter()
                .all(|[u, v]| u.abs() < 40.0 && v.abs() < 200.0)
        );
        assert_eq!(wall.tile[0][0], 0.25);
        assert_eq!(wall.tile[1][0] - wall.tile[0][0], 16.0);
    }

    #[test]
    fn the_scroll_wraps_every_three_seconds() {
        let start = Instant::now();
        assert_eq!(scroll(start, start), 0.0);
        assert_eq!(
            scroll(start + std::time::Duration::from_millis(1500), start),
            0.5
        );
        assert_eq!(
            scroll(start + std::time::Duration::from_millis(3000), start),
            0.0
        );
    }

    #[test]
    fn the_vignette_is_invisible_without_a_warning() {
        assert!(vignette_rects((400.0, 200.0), 0.0).all(|r| r.5 == 0.0));
        let strong: f32 = vignette_rects((400.0, 200.0), 1.0)
            .map(|r| r.5)
            .fold(0.0, f32::max);
        assert!(strong > 0.0 && strong <= VIGNETTE_PEAK);
    }
}
