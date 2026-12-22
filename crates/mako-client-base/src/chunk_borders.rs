use glam::Vec3;
use mako_mods::{CHUNK_BORDERS, ModConfig, SettingValue};

const HEIGHT: i32 = 256;
const CHUNK: i32 = 16;
const GRID: i32 = 2;
const GRID_REACH: i32 = 32;
const MAX_RADIUS: i32 = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChunkBorders {
    pub color: u32,
    pub grid: bool,
    pub nearby: Option<(i32, u32)>,
}

impl ChunkBorders {
    pub fn from_config(config: &ModConfig) -> Self {
        let radius = match config.value(CHUNK_BORDERS, "radius") {
            Some(SettingValue::Number(radius)) if radius.is_finite() => radius.round() as i32,
            _ => 2,
        };
        Self {
            color: config.color(CHUNK_BORDERS, "color"),
            grid: config.flag(CHUNK_BORDERS, "grid"),
            nearby: config.flag(CHUNK_BORDERS, "nearby").then(|| {
                (
                    radius.clamp(1, MAX_RADIUS),
                    config.color(CHUNK_BORDERS, "nearby_color"),
                )
            }),
        }
    }

    pub fn lines(&self, feet: [f64; 3], line: impl FnMut(Vec3, Vec3, u32)) {
        self.lines_between(feet, 0, HEIGHT, line);
    }

    /// `lines` for a world from height `floor` to `ceiling`.
    pub fn lines_between(
        &self,
        feet: [f64; 3],
        floor: i32,
        ceiling: i32,
        mut line: impl FnMut(Vec3, Vec3, u32),
    ) {
        if !feet.iter().all(|v| v.is_finite()) {
            return;
        }
        let block = |v: f64| v.floor().clamp(i32::MIN as f64, i32::MAX as f64) as i32;
        let (cx, cz) = (
            block(feet[0]).div_euclid(CHUNK),
            block(feet[2]).div_euclid(CHUNK),
        );
        let (x0, z0) = (cx * CHUNK, cz * CHUNK);
        let mut vertical = |x: i32, z: i32, color: u32| {
            let (x, z) = (x as f32, z as f32);
            let (low, high) = (floor as f32, ceiling as f32);
            line(Vec3::new(x, low, z), Vec3::new(x, high, z), color);
        };
        let step = if self.grid { GRID } else { CHUNK };
        for i in (0..CHUNK).step_by(step as usize) {
            vertical(x0 + i, z0, self.color);
            vertical(x0 + CHUNK, z0 + i, self.color);
            vertical(x0 + CHUNK - i, z0 + CHUNK, self.color);
            vertical(x0, z0 + CHUNK - i, self.color);
        }
        if let Some((radius, color)) = self.nearby {
            for dx in -radius..=radius + 1 {
                for dz in -radius..=radius + 1 {
                    if !((0..=1).contains(&dx) && (0..=1).contains(&dz)) {
                        vertical(x0 + dx * CHUNK, z0 + dz * CHUNK, color);
                    }
                }
            }
        }
        if self.grid {
            let y = block(feet[1]).clamp(floor, ceiling);
            let low = (y - GRID_REACH).max(floor).div_euclid(GRID) * GRID;
            let high = (y + GRID_REACH).min(ceiling);
            let (x0, z0, x1, z1) = (
                x0 as f32,
                z0 as f32,
                (x0 + CHUNK) as f32,
                (z0 + CHUNK) as f32,
            );
            for y in (low..=high).step_by(GRID as usize) {
                let y = y as f32;
                let corners = [
                    Vec3::new(x0, y, z0),
                    Vec3::new(x1, y, z0),
                    Vec3::new(x1, y, z1),
                    Vec3::new(x0, y, z1),
                ];
                for i in 0..corners.len() {
                    line(corners[i], corners[(i + 1) % corners.len()], self.color);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn collect(borders: ChunkBorders, feet: [f64; 3]) -> Vec<(Vec3, Vec3, u32)> {
        let mut out = Vec::new();
        borders.lines(feet, |a, b, color| out.push((a, b, color)));
        out
    }

    const PLAIN: ChunkBorders = ChunkBorders {
        color: 0xffff55ff,
        grid: false,
        nearby: None,
    };

    #[test]
    fn plain_borders_are_four_full_height_corners_of_the_current_chunk() {
        let lines = collect(PLAIN, [-1.5, 70.0, 17.2]);
        let mut corners: Vec<_> = lines
            .iter()
            .map(|(a, b, color)| {
                assert_eq!((a.y, b.y, *color), (0.0, 256.0, 0xffff55ff));
                assert_eq!((a.x, a.z), (b.x, b.z));
                (a.x as i32, a.z as i32)
            })
            .collect();
        corners.sort();
        assert_eq!(corners, [(-16, 16), (-16, 32), (0, 16), (0, 32)]);
    }

    #[test]
    fn grid_adds_wall_lines_every_two_blocks_near_the_player() {
        let grid = ChunkBorders {
            grid: true,
            ..PLAIN
        };
        let lines = collect(grid, [5.0, 70.0, 5.0]);
        let verticals = lines.iter().filter(|(a, b, _)| a.y != b.y).count();
        let rings = lines.iter().filter(|(a, b, _)| a.y == b.y).count();
        assert_eq!(verticals, 32);
        assert_eq!(rings, 33 * 4);
        assert!(lines.iter().all(|(a, b, _)| {
            [a.x, b.x, a.z, b.z]
                .iter()
                .all(|v| (0.0..=16.0).contains(v))
        }));
        let floor = collect(grid, [5.0, 3.0, 5.0]);
        let lowest = floor.iter().map(|(a, _, _)| a.y).fold(f32::MAX, f32::min);
        let rings = floor.iter().filter(|(a, b, _)| a.y == b.y).count();
        assert_eq!(lowest, 0.0);
        assert_eq!(rings, 18 * 4);
    }

    #[test]
    fn nearby_chunks_get_corner_lines_in_their_own_color() {
        let nearby = ChunkBorders {
            nearby: Some((1, 0xff5555ff)),
            ..PLAIN
        };
        let lines = collect(nearby, [8.0, 64.0, 8.0]);
        let far: Vec<_> = lines.iter().filter(|l| l.2 == 0xff5555ff).collect();
        assert_eq!(far.len(), 4 * 4 - 4);
        assert!(far.iter().any(|(a, _, _)| (a.x, a.z) == (-16.0, -16.0)));
        assert!(far.iter().any(|(a, _, _)| (a.x, a.z) == (32.0, 32.0)));
        assert!(!far.iter().any(|(a, _, _)| (a.x, a.z) == (0.0, 0.0)));
        assert_eq!(lines.len(), far.len() + 4);
    }

    #[test]
    fn config_defaults_to_current_chunk_only() {
        let mut config = ModConfig::default();
        let borders = ChunkBorders::from_config(&config);
        assert_eq!(borders.nearby, None);
        assert!(borders.grid);
        assert!(config.set_value(CHUNK_BORDERS, "nearby", SettingValue::Bool(true)));
        assert!(config.set_value(CHUNK_BORDERS, "radius", SettingValue::Number(3.0)));
        assert_eq!(
            ChunkBorders::from_config(&config).nearby,
            Some((3, 0xff5555ff))
        );
        assert!(collect(PLAIN, [f64::NAN, 0.0, 0.0]).is_empty());
    }
}
