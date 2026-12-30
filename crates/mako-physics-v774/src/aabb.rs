pub const COLLISION_EPSILON: f64 = 1.0e-7;

/// The most blocks one search through a box looks at. A server chooses speeds and positions, and a
/// box swept by a speed no server means would keep the client busy for minutes.
const MAX_SEARCH_BLOCKS: f64 = 4_194_304.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Aabb {
    pub min_x: f64,
    pub min_y: f64,
    pub min_z: f64,
    pub max_x: f64,
    pub max_y: f64,
    pub max_z: f64,
}

impl Aabb {
    pub fn new(min_x: f64, min_y: f64, min_z: f64, max_x: f64, max_y: f64, max_z: f64) -> Self {
        Self {
            min_x: min_x.min(max_x),
            min_y: min_y.min(max_y),
            min_z: min_z.min(max_z),
            max_x: min_x.max(max_x),
            max_y: min_y.max(max_y),
            max_z: min_z.max(max_z),
        }
    }

    pub fn from_feet(x: f64, y: f64, z: f64, width: f32, height: f32) -> Self {
        let half = f64::from(width) / 2.0;
        Self {
            min_x: x - half,
            min_y: y,
            min_z: z - half,
            max_x: x + half,
            max_y: y + f64::from(height),
            max_z: z + half,
        }
    }

    /// Whether the box is near and small enough to look at every block in it.
    pub fn is_searchable(&self) -> bool {
        const FARTHEST: f64 = 1.0e9;
        let near = [
            self.min_x, self.min_y, self.min_z, self.max_x, self.max_y, self.max_z,
        ]
        .iter()
        .all(|v| v.abs() <= FARTHEST);
        let span = |low: f64, high: f64| high - low + 4.0;
        near && span(self.min_x, self.max_x)
            * span(self.min_y, self.max_y)
            * span(self.min_z, self.max_z)
            <= MAX_SEARCH_BLOCKS
    }

    pub fn union(&self, other: &Aabb) -> Self {
        Self {
            min_x: self.min_x.min(other.min_x),
            min_y: self.min_y.min(other.min_y),
            min_z: self.min_z.min(other.min_z),
            max_x: self.max_x.max(other.max_x),
            max_y: self.max_y.max(other.max_y),
            max_z: self.max_z.max(other.max_z),
        }
    }

    pub fn offset(&self, dx: f64, dy: f64, dz: f64) -> Self {
        Self {
            min_x: self.min_x + dx,
            min_y: self.min_y + dy,
            min_z: self.min_z + dz,
            max_x: self.max_x + dx,
            max_y: self.max_y + dy,
            max_z: self.max_z + dz,
        }
    }

    pub fn expand(&self, x: f64, y: f64, z: f64) -> Self {
        Self::new(
            self.min_x - x,
            self.min_y - y,
            self.min_z - z,
            self.max_x + x,
            self.max_y + y,
            self.max_z + z,
        )
    }

    pub fn deflate(&self, x: f64, y: f64, z: f64) -> Self {
        Self::new(
            self.min_x + x,
            self.min_y + y,
            self.min_z + z,
            self.max_x - x,
            self.max_y - y,
            self.max_z - z,
        )
    }

    pub fn expand_towards(&self, x: f64, y: f64, z: f64) -> Self {
        let mut min_x = self.min_x;
        let mut min_y = self.min_y;
        let mut min_z = self.min_z;
        let mut max_x = self.max_x;
        let mut max_y = self.max_y;
        let mut max_z = self.max_z;
        if x < 0.0 {
            min_x += x;
        } else if x > 0.0 {
            max_x += x;
        }
        if y < 0.0 {
            min_y += y;
        } else if y > 0.0 {
            max_y += y;
        }
        if z < 0.0 {
            min_z += z;
        } else if z > 0.0 {
            max_z += z;
        }
        Self {
            min_x,
            min_y,
            min_z,
            max_x,
            max_y,
            max_z,
        }
    }

    /// Whether the two overlap when seen from above, at whatever height.
    pub fn is_above_or_below(&self, other: &Aabb) -> bool {
        self.max_x > other.min_x
            && self.min_x < other.max_x
            && self.max_z > other.min_z
            && self.min_z < other.max_z
    }

    pub fn intersects(&self, other: &Aabb) -> bool {
        other.max_x > self.min_x
            && other.min_x < self.max_x
            && other.max_y > self.min_y
            && other.min_y < self.max_y
            && other.max_z > self.min_z
            && other.min_z < self.max_z
    }

    pub fn contains_point(&self, x: f64, y: f64, z: f64) -> bool {
        x >= self.min_x
            && x <= self.max_x
            && y >= self.min_y
            && y <= self.max_y
            && z >= self.min_z
            && z <= self.max_z
    }

    /// Where the segment from `from` to `to` first enters the box, as a fraction of the
    /// segment from 0 to 1. A start inside the box is not a hit; callers test that with
    /// `contains_point` first.
    pub fn clip(&self, from: [f64; 3], to: [f64; 3]) -> Option<f64> {
        let mut enter = 0.0_f64;
        let mut leave = 1.0_f64;
        let lows = [self.min_x, self.min_y, self.min_z];
        let highs = [self.max_x, self.max_y, self.max_z];
        for axis in 0..3 {
            let delta = to[axis] - from[axis];
            if delta.abs() < 1.0e-12 {
                if from[axis] < lows[axis] || from[axis] > highs[axis] {
                    return None;
                }
                continue;
            }
            let near = (lows[axis] - from[axis]) / delta;
            let far = (highs[axis] - from[axis]) / delta;
            let (near, far) = if near <= far {
                (near, far)
            } else {
                (far, near)
            };
            enter = enter.max(near);
            leave = leave.min(far);
            if enter > leave {
                return None;
            }
        }
        Some(enter)
    }

    pub fn closest_point(&self, x: f64, y: f64, z: f64) -> [f64; 3] {
        [
            x.clamp(self.min_x, self.max_x),
            y.clamp(self.min_y, self.max_y),
            z.clamp(self.min_z, self.max_z),
        ]
    }

    pub fn distance_to_point_sq(&self, x: f64, y: f64, z: f64) -> f64 {
        let [cx, cy, cz] = self.closest_point(x, y, z);
        let dx = x - cx;
        let dy = y - cy;
        let dz = z - cz;
        dx * dx + dy * dy + dz * dz
    }

    pub fn collide_x(&self, other: &Aabb, mut delta: f64) -> f64 {
        if delta.abs() < COLLISION_EPSILON {
            return 0.0;
        }
        if other.max_y - self.min_y > COLLISION_EPSILON
            && self.max_y - other.min_y > COLLISION_EPSILON
            && other.max_z - self.min_z > COLLISION_EPSILON
            && self.max_z - other.min_z > COLLISION_EPSILON
        {
            if delta > 0.0 && other.max_x - self.min_x <= COLLISION_EPSILON {
                let d = self.min_x - other.max_x;
                if d < delta {
                    delta = d.max(0.0);
                }
            } else if delta < 0.0 && other.min_x - self.max_x >= -COLLISION_EPSILON {
                let d = self.max_x - other.min_x;
                if d > delta {
                    delta = d.min(0.0);
                }
            }
        }
        delta
    }

    pub fn collide_y(&self, other: &Aabb, mut delta: f64) -> f64 {
        if delta.abs() < COLLISION_EPSILON {
            return 0.0;
        }
        if other.max_x - self.min_x > COLLISION_EPSILON
            && self.max_x - other.min_x > COLLISION_EPSILON
            && other.max_z - self.min_z > COLLISION_EPSILON
            && self.max_z - other.min_z > COLLISION_EPSILON
        {
            if delta > 0.0 && other.max_y - self.min_y <= COLLISION_EPSILON {
                let d = self.min_y - other.max_y;
                if d < delta {
                    delta = d.max(0.0);
                }
            } else if delta < 0.0 && other.min_y - self.max_y >= -COLLISION_EPSILON {
                let d = self.max_y - other.min_y;
                if d > delta {
                    delta = d.min(0.0);
                }
            }
        }
        delta
    }

    pub fn collide_z(&self, other: &Aabb, mut delta: f64) -> f64 {
        if delta.abs() < COLLISION_EPSILON {
            return 0.0;
        }
        if other.max_x - self.min_x > COLLISION_EPSILON
            && self.max_x - other.min_x > COLLISION_EPSILON
            && other.max_y - self.min_y > COLLISION_EPSILON
            && self.max_y - other.min_y > COLLISION_EPSILON
        {
            if delta > 0.0 && other.max_z - self.min_z <= COLLISION_EPSILON {
                let d = self.min_z - other.max_z;
                if d < delta {
                    delta = d.max(0.0);
                }
            } else if delta < 0.0 && other.min_z - self.max_z >= -COLLISION_EPSILON {
                let d = self.max_z - other.min_z;
                if d > delta {
                    delta = d.min(0.0);
                }
            }
        }
        delta
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intersects_and_closest_point_work() {
        let a = Aabb::from_feet(0.0, 0.0, 0.0, 0.6, 1.8);
        let b = Aabb::new(0.2, 1.0, 0.2, 1.0, 2.0, 1.0);
        let c = Aabb::new(1.0, 0.0, 0.0, 2.0, 1.0, 1.0);
        assert!(a.intersects(&b));
        assert!(!a.intersects(&c));
        assert!(a.contains_point(0.0, 0.5, 0.0));
        assert_eq!(c.closest_point(0.0, 0.5, 0.5), [1.0, 0.5, 0.5]);
        assert!((c.distance_to_point_sq(0.0, 0.5, 0.5) - 1.0).abs() < 1e-12);
    }

    #[test]
    fn swept_axis_collision_clamps_to_face() {
        let floor = Aabb::new(-1.0, 0.0, -1.0, 1.0, 1.0, 1.0);
        let player = Aabb::from_feet(0.0, 1.25, 0.0, 0.6, 1.8);
        assert!((floor.collide_y(&player, -0.5) + 0.25).abs() < 1e-12);
        assert!((floor.collide_x(&player, 0.5) - 0.5).abs() < 1e-12);

        let wall = Aabb::new(1.0, 1.0, -1.0, 2.0, 3.0, 1.0);
        let half = f64::from(0.6f32) / 2.0;
        assert!((wall.collide_x(&player, 1.0) - (1.0 - half)).abs() < 1e-12);
        assert!((wall.collide_z(&player, 1.0) - 1.0).abs() < 1e-12);
    }
}
