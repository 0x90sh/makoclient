/// The most blocks one search through a box looks at. A server chooses the player's speed, and a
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
    pub fn new(x1: f64, y1: f64, z1: f64, x2: f64, y2: f64, z2: f64) -> Self {
        Self {
            min_x: x1.min(x2),
            min_y: y1.min(y2),
            min_z: z1.min(z2),
            max_x: x1.max(x2),
            max_y: y1.max(y2),
            max_z: z1.max(z2),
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

    pub fn add_coord(&self, x: f64, y: f64, z: f64) -> Self {
        let (mut d0, mut d1, mut d2) = (self.min_x, self.min_y, self.min_z);
        let (mut d3, mut d4, mut d5) = (self.max_x, self.max_y, self.max_z);
        if x < 0.0 {
            d0 += x;
        } else if x > 0.0 {
            d3 += x;
        }
        if y < 0.0 {
            d1 += y;
        } else if y > 0.0 {
            d4 += y;
        }
        if z < 0.0 {
            d2 += z;
        } else if z > 0.0 {
            d5 += z;
        }
        Self::new(d0, d1, d2, d3, d4, d5)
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

    pub fn contract(&self, x: f64, y: f64, z: f64) -> Self {
        Self::new(
            self.min_x + x,
            self.min_y + y,
            self.min_z + z,
            self.max_x - x,
            self.max_y - y,
            self.max_z - z,
        )
    }

    pub fn offset(&self, x: f64, y: f64, z: f64) -> Self {
        Self::new(
            self.min_x + x,
            self.min_y + y,
            self.min_z + z,
            self.max_x + x,
            self.max_y + y,
            self.max_z + z,
        )
    }

    pub fn intersects(&self, other: &Aabb) -> bool {
        other.max_x > self.min_x
            && other.min_x < self.max_x
            && other.max_y > self.min_y
            && other.min_y < self.max_y
            && other.max_z > self.min_z
            && other.min_z < self.max_z
    }

    pub fn calculate_x_offset(&self, other: &Aabb, mut offset: f64) -> f64 {
        if other.max_y > self.min_y
            && other.min_y < self.max_y
            && other.max_z > self.min_z
            && other.min_z < self.max_z
        {
            if offset > 0.0 && other.max_x <= self.min_x {
                let d = self.min_x - other.max_x;
                if d < offset {
                    offset = d;
                }
            } else if offset < 0.0 && other.min_x >= self.max_x {
                let d = self.max_x - other.min_x;
                if d > offset {
                    offset = d;
                }
            }
        }
        offset
    }

    pub fn calculate_y_offset(&self, other: &Aabb, mut offset: f64) -> f64 {
        if other.max_x > self.min_x
            && other.min_x < self.max_x
            && other.max_z > self.min_z
            && other.min_z < self.max_z
        {
            if offset > 0.0 && other.max_y <= self.min_y {
                let d = self.min_y - other.max_y;
                if d < offset {
                    offset = d;
                }
            } else if offset < 0.0 && other.min_y >= self.max_y {
                let d = self.max_y - other.min_y;
                if d > offset {
                    offset = d;
                }
            }
        }
        offset
    }

    pub fn calculate_z_offset(&self, other: &Aabb, mut offset: f64) -> f64 {
        if other.max_x > self.min_x
            && other.min_x < self.max_x
            && other.max_y > self.min_y
            && other.min_y < self.max_y
        {
            if offset > 0.0 && other.max_z <= self.min_z {
                let d = self.min_z - other.max_z;
                if d < offset {
                    offset = d;
                }
            } else if offset < 0.0 && other.min_z >= self.max_z {
                let d = self.max_z - other.min_z;
                if d > offset {
                    offset = d;
                }
            }
        }
        offset
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sweep_stops_at_the_face() {
        let wall = Aabb::new(1.0, 0.0, 0.0, 2.0, 1.0, 1.0);
        let body = Aabb::new(0.0, 0.0, 0.2, 0.6, 1.8, 0.8);
        assert_eq!(wall.calculate_x_offset(&body, 1.0), 0.4);
        assert_eq!(wall.calculate_x_offset(&body, 0.2), 0.2);
        assert_eq!(wall.calculate_x_offset(&body, -1.0), -1.0);
    }

    #[test]
    fn sweep_ignores_boxes_that_are_not_overlapping_on_other_axes() {
        let wall = Aabb::new(1.0, 5.0, 0.0, 2.0, 6.0, 1.0);
        let body = Aabb::new(0.0, 0.0, 0.2, 0.6, 1.8, 0.8);
        assert_eq!(wall.calculate_x_offset(&body, 1.0), 1.0);
    }

    #[test]
    fn floor_sweep_lands_on_top() {
        let floor = Aabb::new(0.0, 0.0, 0.0, 1.0, 1.0, 1.0);
        let body = Aabb::new(0.2, 1.5, 0.2, 0.8, 3.3, 0.8);
        assert_eq!(floor.calculate_y_offset(&body, -2.0), -0.5);
    }

    #[test]
    fn touching_boxes_do_not_intersect() {
        let a = Aabb::new(0.0, 0.0, 0.0, 1.0, 1.0, 1.0);
        let b = Aabb::new(1.0, 0.0, 0.0, 2.0, 1.0, 1.0);
        assert!(!a.intersects(&b));
        assert!(a.intersects(&a.offset(0.5, 0.0, 0.0)));
    }

    #[test]
    fn add_coord_grows_only_in_the_move_direction() {
        let a = Aabb::new(0.0, 0.0, 0.0, 1.0, 1.0, 1.0).add_coord(-1.0, 2.0, 0.0);
        assert_eq!((a.min_x, a.max_x, a.min_y, a.max_y), (-1.0, 1.0, 0.0, 3.0));
    }
}
