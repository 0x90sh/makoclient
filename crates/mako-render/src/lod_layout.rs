use glam::Mat4;

pub const TILE_CELLS: i32 = 24;
pub const RING_HALF_TILES: i32 = 3;
pub const MAX_RING: u8 = 13;
pub const LOD_NEAR: f32 = 2.0;
const TRIM_MARGIN: f64 = 1.2;
const DETAIL_DISTANCE: i32 = 384;
const BAND_TILES: i32 = 1;
pub const VOXEL_RINGS: u8 = 2;
const VOXEL_PAST_EXACT: i32 = 144;
const VOXEL_PAST_EXACT_LOW: i32 = 48;
const VOXEL_REACH: i32 = 512;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rect {
    pub min_x: i32,
    pub min_z: i32,
    pub max_x: i32,
    pub max_z: i32,
}

impl Rect {
    pub fn contains_rect(&self, other: &Rect) -> bool {
        other.min_x >= self.min_x
            && other.max_x <= self.max_x
            && other.min_z >= self.min_z
            && other.max_z <= self.max_z
    }

    pub fn intersects(&self, other: &Rect) -> bool {
        other.min_x < self.max_x
            && other.max_x > self.min_x
            && other.min_z < self.max_z
            && other.max_z > self.min_z
    }

    pub fn contains_point(&self, x: i32, z: i32) -> bool {
        x >= self.min_x && x < self.max_x && z >= self.min_z && z < self.max_z
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TileKey {
    pub ring: u8,
    pub x: i32,
    pub z: i32,
    pub cuts: [Option<Rect>; 2],
    pub voxel: bool,
}

impl TileKey {
    pub fn is_cut(&self) -> bool {
        self.cuts.iter().any(Option::is_some)
    }

    pub fn excludes(&self, x: i32, z: i32) -> bool {
        self.cuts
            .iter()
            .flatten()
            .any(|cut| cut.contains_point(x, z))
    }

    pub fn cell(&self) -> i32 {
        1 << self.ring
    }

    pub fn size(&self) -> i32 {
        TILE_CELLS << self.ring
    }

    pub fn origin(&self) -> (i32, i32) {
        (self.x * self.size(), self.z * self.size())
    }

    pub fn rect(&self) -> Rect {
        let (x, z) = self.origin();
        Rect {
            min_x: x,
            min_z: z,
            max_x: x + self.size(),
            max_z: z + self.size(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FarDetail {
    Low,
    #[default]
    High,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LodConfig {
    pub chunks: u32,
    pub near_chunks: u32,
    pub exact_chunks: u32,
    pub detail: FarDetail,
}

impl LodConfig {
    pub fn distance(&self) -> i32 {
        i32::try_from(u64::from(self.chunks) * 16).unwrap_or(i32::MAX / 4)
    }

    fn exact(&self) -> u32 {
        self.exact_chunks.max(self.near_chunks)
    }

    fn detail_reach(&self, ring: u8) -> i32 {
        let exact = i32::try_from(self.exact()).unwrap_or(i32::MAX / 64) * 16;
        match (self.detail, ring) {
            (FarDetail::Low, 0 | 1) => exact + VOXEL_PAST_EXACT_LOW,
            (FarDetail::High, 0) => exact + VOXEL_PAST_EXACT,
            (FarDetail::High, 1) => {
                VOXEL_REACH.max(exact + VOXEL_PAST_EXACT + 2 * (TILE_CELLS << 1))
            }
            _ => 0,
        }
    }
}

pub fn ring_count(distance: i32) -> u8 {
    let mut ring = 0;
    while ring < MAX_RING && (RING_HALF_TILES - 1) * (TILE_CELLS << ring) < distance {
        ring += 1;
    }
    ring + 1
}

pub fn ring_center_tile(ring: u8, cam_x: i32, cam_z: i32) -> (i32, i32) {
    let size = TILE_CELLS << ring;
    (cam_x.div_euclid(size), cam_z.div_euclid(size))
}

pub fn first_ring(hole: Option<Rect>) -> u8 {
    let Some(hole) = hole else {
        return 0;
    };
    let half = (hole.max_x - hole.min_x).max(hole.max_z - hole.min_z) / 2;
    let mut ring = 0;
    while ring < MAX_RING && (DETAIL_DISTANCE << (ring + 1)) <= half {
        ring += 1;
    }
    ring
}

pub fn ring_half_tiles(ring: u8, cam_x: i32, cam_z: i32, inner: Option<Rect>, reach: i32) -> i32 {
    let size = TILE_CELLS << ring;
    let (cx, cz) = ring_center_tile(ring, cam_x, cam_z);
    let need = inner.map_or(0, |inner| {
        let below = |low: i32, center: i32| center - low.div_euclid(size);
        let above = |high: i32, center: i32| (high + size - 1).div_euclid(size) - center;
        below(inner.min_x, cx)
            .max(above(inner.max_x, cx))
            .max(below(inner.min_z, cz))
            .max(above(inner.max_z, cz))
    });
    let reach_tiles = if reach > 0 {
        (reach + size - 1) / size + 1
    } else {
        0
    };
    RING_HALF_TILES.max(need + BAND_TILES).max(reach_tiles)
}

pub fn ring_rect(ring: u8, cam_x: i32, cam_z: i32, half_tiles: i32) -> Rect {
    let size = TILE_CELLS << ring;
    let (cx, cz) = ring_center_tile(ring, cam_x, cam_z);
    Rect {
        min_x: (cx - half_tiles) * size,
        min_z: (cz - half_tiles) * size,
        max_x: (cx + half_tiles) * size,
        max_z: (cz + half_tiles) * size,
    }
}

pub fn near_hole(near_chunks: u32, cam_x: i32, cam_z: i32) -> Option<Rect> {
    let half = (i32::try_from(near_chunks).ok()? - 1) * 16;
    if half < 16 {
        return None;
    }
    let size = TILE_CELLS;
    let (cx, cz) = ring_center_tile(0, cam_x, cam_z);
    let center_x = cx * size + size / 2;
    let center_z = cz * size + size / 2;
    Some(Rect {
        min_x: center_x - half,
        min_z: center_z - half,
        max_x: center_x + half,
        max_z: center_z + half,
    })
}

fn beyond(rect: &Rect, cam_x: i32, cam_z: i32, limit: f64) -> bool {
    let gap = |low: i32, high: i32, at: i32| -> f64 {
        if at < low {
            f64::from(low) - f64::from(at)
        } else if at > high {
            f64::from(at) - f64::from(high)
        } else {
            0.0
        }
    };
    gap(rect.min_x, rect.max_x, cam_x).max(gap(rect.min_z, rect.max_z, cam_z)) > limit
}

pub fn plan(config: &LodConfig, cam_x: i32, cam_z: i32) -> Vec<TileKey> {
    let mut keys = Vec::new();
    if config.chunks <= config.near_chunks {
        return keys;
    }
    let limit = f64::from(config.distance()) * TRIM_MARGIN;
    let (anchor_x, anchor_z) = ring_center_tile(0, cam_x, cam_z);
    let (anchor_x, anchor_z) = (
        anchor_x * TILE_CELLS + TILE_CELLS / 2,
        anchor_z * TILE_CELLS + TILE_CELLS / 2,
    );
    let hole = near_hole(config.near_chunks, cam_x, cam_z);
    let target = near_hole(config.exact(), cam_x, cam_z);
    let mut inner: Option<Rect> = None;
    for ring in first_ring(target)..ring_count(config.distance()) {
        let half_tiles = ring_half_tiles(
            ring,
            cam_x,
            cam_z,
            inner.or(hole),
            config.detail_reach(ring),
        );
        let rect = ring_rect(ring, cam_x, cam_z, half_tiles);
        let size = TILE_CELLS << ring;
        let (cx, cz) = ring_center_tile(ring, cam_x, cam_z);
        let first = keys.len();
        for z in (cz - half_tiles)..(cz + half_tiles) {
            for x in (cx - half_tiles)..(cx + half_tiles) {
                let mut key = TileKey {
                    ring,
                    x,
                    z,
                    cuts: [None; 2],
                    voxel: false,
                };
                let tile = key.rect();
                let covers = |cut: Option<Rect>| cut.is_some_and(|cut| cut.contains_rect(&tile));
                if covers(hole) || covers(inner) {
                    continue;
                }
                let cut = |cut: Option<Rect>| cut.filter(|cut| cut.intersects(&tile));
                key.cuts = [cut(hole), cut(inner)];
                if beyond(&tile, anchor_x, anchor_z, limit) {
                    continue;
                }
                key.voxel = ring < VOXEL_RINGS && !covers(target);
                keys.push(key);
            }
        }
        let center_x = f64::from(anchor_x);
        let center_z = f64::from(anchor_z);
        keys[first..].sort_by(|a, b| {
            let distance = |key: &TileKey| {
                let (ox, oz) = key.origin();
                let half = f64::from(size) / 2.0;
                (f64::from(ox) + half - center_x)
                    .abs()
                    .max((f64::from(oz) + half - center_z).abs())
            };
            distance(a).total_cmp(&distance(b))
        });
        inner = Some(rect);
    }
    keys
}

pub fn lod_projection(fov_y: f32, aspect: f32) -> Mat4 {
    Mat4::perspective_infinite_reverse_rh(fov_y, aspect.max(0.01), LOD_NEAR)
}

pub fn lod_cull_projection(fov_y: f32, aspect: f32, far: f32) -> Mat4 {
    Mat4::perspective_rh(fov_y, aspect.max(0.01), LOD_NEAR, far)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(chunks: u32) -> LodConfig {
        LodConfig {
            chunks,
            near_chunks: 3,
            exact_chunks: 3,
            detail: FarDetail::High,
        }
    }

    #[test]
    fn ring_count_grows_with_the_logarithm_of_the_distance() {
        assert_eq!(ring_count(16 * 16), 4);
        assert_eq!(ring_count(512 * 16), 9);
        assert_eq!(ring_count(2048 * 16), 11);
        assert_eq!(ring_count(10_000 * 16), 13);
        assert!(ring_count(i32::MAX) <= MAX_RING + 1);
    }

    #[test]
    fn rings_double_their_cells_and_tiles_stay_bounded() {
        let keys = plan(&config(10_000), 0, 0);
        let mut per_ring = [0usize; 16];
        for key in &keys {
            per_ring[usize::from(key.ring)] += 1;
            assert_eq!(key.cell(), 1 << key.ring);
            assert_eq!(key.size(), TILE_CELLS << key.ring);
        }
        let rings = usize::from(ring_count(160_000));
        for count in &per_ring[usize::from(VOXEL_RINGS) + 1..rings] {
            assert!(
                (1..=(2 * (RING_HALF_TILES + 1)).pow(2) as usize).contains(count),
                "{per_ring:?}"
            );
        }
        assert!(
            per_ring[..usize::from(VOXEL_RINGS)]
                .iter()
                .all(|count| *count > 0)
        );
        assert!(per_ring[rings..].iter().all(|count| *count == 0));
        assert!(keys.len() < 1500, "{}", keys.len());
    }

    #[test]
    fn voxel_rings_reach_past_the_exact_chunks_and_skip_the_exact_area() {
        for (cam_x, cam_z) in [(0, 0), (37, -500), (-1234, 98765)] {
            let cfg = LodConfig {
                chunks: 1024,
                near_chunks: 16,
                exact_chunks: 16,
                detail: FarDetail::High,
            };
            let keys = plan(&cfg, cam_x, cam_z);
            let owner = |x: i32, z: i32| {
                *keys
                    .iter()
                    .find(|key| key.rect().contains_point(x, z) && !key.excludes(x, z))
                    .unwrap_or_else(|| panic!("{x},{z} is not covered"))
            };
            for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let detail = owner(cam_x + dx * (16 * 16 + 128), cam_z + dz * (16 * 16 + 128));
                assert_eq!((detail.ring, detail.voxel), (0, true), "{detail:?}");
                let middle = owner(cam_x + dx * 510, cam_z + dz * 510);
                assert!(middle.ring <= 1 && middle.voxel, "{middle:?}");
            }
            assert!(keys.iter().all(|key| !key.voxel || key.ring < VOXEL_RINGS));
            let loading = plan(
                &LodConfig {
                    near_chunks: 3,
                    ..cfg
                },
                cam_x,
                cam_z,
            );
            let target = near_hole(16, cam_x, cam_z).unwrap();
            for key in &loading {
                assert_eq!(
                    key.voxel,
                    key.ring < VOXEL_RINGS && !target.contains_rect(&key.rect())
                );
            }
            assert!(loading.iter().any(|key| key.ring == 0 && !key.voxel));
        }
    }

    #[test]
    fn rings_tile_the_plane_without_gaps_or_overlaps() {
        for near_chunks in [3, 12, 16, 40] {
            rings_cover_the_plane_once(LodConfig {
                chunks: 600,
                near_chunks,
                exact_chunks: near_chunks,
                detail: FarDetail::High,
            });
        }
    }

    #[test]
    fn low_detail_keeps_voxel_tiles_near_the_exact_chunks() {
        for near_chunks in [8, 16] {
            rings_cover_the_plane_once(LodConfig {
                chunks: 600,
                near_chunks,
                exact_chunks: near_chunks,
                detail: FarDetail::Low,
            });
        }
        for (cam_x, cam_z) in [(0, 0), (37, -500), (-1234, 98765)] {
            let high = LodConfig {
                chunks: 32,
                near_chunks: 8,
                exact_chunks: 8,
                detail: FarDetail::High,
            };
            let low = LodConfig {
                detail: FarDetail::Low,
                ..high
            };
            let voxel_tiles = |cfg: &LodConfig| {
                plan(cfg, cam_x, cam_z)
                    .iter()
                    .filter(|key| key.voxel)
                    .count()
            };
            assert!(voxel_tiles(&low) * 2 < voxel_tiles(&high));
            let owner = |cfg: &LodConfig, x: i32, z: i32| {
                *plan(cfg, cam_x, cam_z)
                    .iter()
                    .find(|key| key.rect().contains_point(x, z) && !key.excludes(x, z))
                    .unwrap_or_else(|| panic!("{x},{z} is not covered"))
            };
            for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let (x, z) = (cam_x + dx * 140, cam_z + dz * 140);
                assert!(owner(&low, x, z).voxel);
                let (x, z) = (cam_x + dx * 400, cam_z + dz * 400);
                assert!(!owner(&low, x, z).voxel);
                assert!(owner(&high, x, z).voxel);
            }
        }
    }

    #[test]
    fn a_1024_chunk_plan_has_a_bounded_number_of_tiles() {
        let cfg = config(1024);
        let rings = usize::from(ring_count(cfg.distance()));
        assert_eq!(rings, 10);
        let coarse = rings - usize::from(VOXEL_RINGS) - 1;
        for (cam_x, cam_z) in [(0, 0), (-77, 5000), (123_456, -9)] {
            let keys = plan(&cfg, cam_x, cam_z);
            let far = keys.iter().filter(|key| key.ring > VOXEL_RINGS).count();
            assert!(far <= coarse * 64, "{far}");
            assert!(far > coarse * 18, "{far}");
            assert!(keys.len() < 1500, "{}", keys.len());
        }
    }

    #[test]
    fn one_block_cells_start_right_at_the_exact_chunks() {
        for (cam_x, cam_z) in [(0, 0), (37, -500), (-1234, 98765)] {
            let cfg = LodConfig {
                chunks: 1024,
                near_chunks: 16,
                exact_chunks: 16,
                detail: FarDetail::High,
            };
            let hole = near_hole(cfg.near_chunks, cam_x, cam_z).unwrap();
            let keys = plan(&cfg, cam_x, cam_z);
            let ring_zero: Vec<_> = keys.iter().filter(|key| key.ring == 0).collect();
            assert!(!ring_zero.is_empty());
            assert!(ring_zero.iter().all(|key| key.cell() == 1));
            for (x, z) in [
                (hole.min_x - 1, cam_z),
                (hole.max_x, cam_z),
                (cam_x, hole.min_z - 1),
                (cam_x, hole.max_z),
                (hole.min_x - 24, hole.min_z - 24),
            ] {
                let owner = keys
                    .iter()
                    .find(|key| key.rect().contains_point(x, z) && !key.excludes(x, z))
                    .unwrap_or_else(|| panic!("{x},{z} is not covered"));
                assert_eq!(owner.ring, 0, "{x},{z} -> {owner:?}");
            }
            assert!(keys.len() < 1800, "{}", keys.len());
        }
        assert_eq!(first_ring(near_hole(16, 0, 0)), 0);
        assert_eq!(first_ring(near_hole(32, 0, 0)), 0);
        assert_eq!(first_ring(near_hole(64, 0, 0)), 1);
        assert_eq!(first_ring(None), 0);
    }

    fn rings_cover_the_plane_once(cfg: LodConfig) {
        // Tiles are looked up through coarse buckets: every tile is listed in
        // each bucket its rectangle touches, so a point only tests the tiles
        // of its own bucket. The checks are the same as testing every tile.
        const BUCKET: i32 = 128;
        for (cam_x, cam_z) in [(0, 0), (31, -1), (-1234, 98765), (1000, 33)] {
            let keys = plan(&cfg, cam_x, cam_z);
            let hole = near_hole(cfg.near_chunks, cam_x, cam_z).unwrap();
            let mut buckets: std::collections::HashMap<(i32, i32), Vec<usize>> =
                std::collections::HashMap::new();
            for (index, key) in keys.iter().enumerate() {
                let rect = key.rect();
                for bz in rect.min_z.div_euclid(BUCKET)..=(rect.max_z - 1).div_euclid(BUCKET) {
                    for bx in rect.min_x.div_euclid(BUCKET)..=(rect.max_x - 1).div_euclid(BUCKET) {
                        buckets.entry((bx, bz)).or_default().push(index);
                    }
                }
            }
            let half = (cfg.distance() / 2).min(2000);
            let step = 7;
            let mut z = cam_z - half;
            while z < cam_z + half {
                let mut x = cam_x - half;
                while x < cam_x + half {
                    let candidates = buckets
                        .get(&(x.div_euclid(BUCKET), z.div_euclid(BUCKET)))
                        .map_or(&[][..], Vec::as_slice);
                    let covers = |&&index: &&usize| {
                        let key = &keys[index];
                        key.rect().contains_point(x, z) && !key.excludes(x, z)
                    };
                    let count = candidates.iter().filter(covers).count();
                    if hole.contains_point(x, z) {
                        assert_eq!(count, 0, "overlap in the hole at {x},{z}");
                    } else if count != 1 {
                        let covering: Vec<_> =
                            candidates.iter().filter(covers).map(|&i| keys[i]).collect();
                        panic!("{x},{z} is covered {covering:?}");
                    }
                    x += step;
                }
                z += step;
            }
        }
    }

    #[test]
    fn the_hole_stays_inside_the_loaded_chunks_for_any_camera_in_the_tile() {
        let near = 3;
        for cam in [0, 1, 11, 12, 23, 24, -1, -12, -25, 4097] {
            let hole = near_hole(near, cam, cam).unwrap();
            let loaded_min = (cam.div_euclid(16) - near as i32) * 16;
            let loaded_max = (cam.div_euclid(16) + near as i32 + 1) * 16;
            assert!(
                hole.min_x >= loaded_min && hole.max_x <= loaded_max,
                "{cam}"
            );
        }
        assert!(near_hole(1, 0, 0).is_none());
    }

    #[test]
    fn nothing_is_planned_when_the_far_distance_is_inside_the_loaded_area() {
        assert!(plan(&config(3), 0, 0).is_empty());
        assert!(plan(&config(0), 0, 0).is_empty());
    }

    #[test]
    fn the_plan_only_changes_when_the_camera_crosses_a_ring_zero_tile() {
        let cfg = config(2048);
        let base = plan(&cfg, 100, 100);
        assert_eq!(base, plan(&cfg, 119, 96));
        assert_ne!(base, plan(&cfg, 120, 100));
        assert_ne!(base, plan(&cfg, 100, 95));
    }

    #[test]
    fn crossing_a_coarse_tile_boundary_leaves_far_rings_alone() {
        let cfg = config(2048);
        let before = plan(&cfg, 100, 100);
        let after = plan(&cfg, 125, 100);
        let far = |keys: &[TileKey]| {
            keys.iter()
                .filter(|key| key.ring >= 3)
                .copied()
                .collect::<Vec<_>>()
        };
        let unchanged = far(&before)
            .iter()
            .filter(|key| far(&after).contains(key))
            .count();
        assert!(unchanged * 10 >= far(&before).len() * 9);
    }

    #[test]
    fn tiles_beyond_the_far_distance_are_dropped() {
        let keys = plan(&config(100), 0, 0);
        let limit = 100.0 * 16.0 * TRIM_MARGIN;
        for key in &keys {
            assert!(!beyond(&key.rect(), 16, 16, limit));
        }
        let far = keys.iter().map(|key| key.ring).max().unwrap();
        assert!(far < ring_count(1600));
    }

    #[test]
    fn reversed_z_keeps_one_block_steps_apart_at_160000_blocks() {
        let projection = lod_projection(70f32.to_radians(), 16.0 / 9.0);
        let depth = |distance: f32| {
            let clip = projection * glam::Vec4::new(0.0, 0.0, -distance, 1.0);
            clip.z / clip.w
        };
        let mut previous = depth(LOD_NEAR);
        assert!((previous - 1.0).abs() < 1e-6);
        let mut distance = LOD_NEAR;
        while distance < 160_000.0 {
            distance = (distance * 1.5).min(160_000.0);
            let current = depth(distance);
            assert!(current < previous && current > 0.0);
            previous = current;
        }
        for far in [1000.0f32, 16_000.0, 100_000.0, 160_000.0] {
            let near_step = depth(far);
            let next = depth(far + 1.0);
            assert!(next < near_step, "no depth step at {far}");
            let steps = (near_step - next) / (near_step * f32::EPSILON);
            assert!(steps > 8.0, "only {steps} representable steps at {far}");
        }
    }

    #[test]
    fn a_standard_depth_buffer_would_lose_the_steps_at_that_distance() {
        let projection = Mat4::perspective_rh(70f32.to_radians(), 1.0, LOD_NEAR, 160_000.0);
        let depth = |distance: f32| {
            let clip = projection * glam::Vec4::new(0.0, 0.0, -distance, 1.0);
            clip.z / clip.w
        };
        assert_eq!(depth(150_000.0), depth(150_001.0));
    }

    #[test]
    fn the_cull_projection_reaches_the_far_distance() {
        let projection = lod_cull_projection(70f32.to_radians(), 1.0, 200_000.0);
        let clip = projection * glam::Vec4::new(0.0, 0.0, -160_000.0, 1.0);
        assert!(clip.z / clip.w < 1.0);
    }
}
