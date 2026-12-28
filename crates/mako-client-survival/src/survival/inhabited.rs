use mako_world::{ColumnPos, World};
use rustc_hash::FxHashMap;

const DEFAULT_RADIUS: i32 = 10;

/// For how many ticks a player was near each chunk.
#[derive(Debug)]
pub struct Inhabited {
    ticks: FxHashMap<ColumnPos, u64>,
    radius: i32,
    /// What was counted since the player came into this chunk. It joins `ticks` when they leave.
    here: Square,
}

/// A count for every chunk around `center`, row by row.
#[derive(Debug, Default)]
struct Square {
    center: [i32; 2],
    radius: i32,
    counts: Vec<u32>,
}

impl Square {
    fn new(center: [i32; 2], radius: i32) -> Self {
        let side = (radius.max(0) * 2 + 1) as usize;
        Self {
            center,
            radius,
            counts: vec![0; side * side],
        }
    }

    fn places(&mut self) -> impl Iterator<Item = (ColumnPos, &mut u32)> {
        let ([x, z], radius) = (self.center, self.radius);
        let around = move |at: i32| at - radius..=at + radius;
        around(z)
            .flat_map(move |z| around(x).map(move |x| ColumnPos { x, z }))
            .zip(&mut self.counts)
    }

    fn at(&self, pos: ColumnPos) -> u32 {
        let [dx, dz] = [pos.x - self.center[0], pos.z - self.center[1]].map(|d| d + self.radius);
        let side = self.radius * 2 + 1;
        if (0..side).contains(&dx) && (0..side).contains(&dz) {
            self.counts
                .get((dz * side + dx) as usize)
                .copied()
                .unwrap_or(0)
        } else {
            0
        }
    }
}

impl Default for Inhabited {
    fn default() -> Self {
        Self {
            ticks: FxHashMap::default(),
            radius: DEFAULT_RADIUS,
            here: Square::default(),
        }
    }
}

impl Inhabited {
    pub fn set_radius(&mut self, chunks: u8) {
        self.radius = i32::from(chunks);
    }

    pub fn tick(&mut self, world: &World, player: [f64; 2]) {
        let center = player.map(|at| (at.floor() as i32).div_euclid(16));
        if self.here.counts.is_empty()
            || center != self.here.center
            || self.radius != self.here.radius
        {
            for (pos, count) in self.here.places().filter(|(_, count)| **count > 0) {
                *self.ticks.entry(pos).or_default() += u64::from(*count);
            }
            self.here = Square::new(center, self.radius);
        }
        for (pos, count) in self.here.places() {
            *count += u32::from(world.column(pos).is_some());
        }
    }

    pub fn at(&self, pos: ColumnPos) -> u64 {
        self.ticks.get(&pos).copied().unwrap_or(0) + u64::from(self.here.at(pos))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mako_world::Column;

    fn world_with(columns: &[(i32, i32)]) -> World {
        let mut world = World::default();
        for &(x, z) in columns {
            world.insert_column(ColumnPos { x, z }, Column::empty());
        }
        world
    }

    #[test]
    fn only_chunks_inside_the_radius_accumulate_time() {
        let world = world_with(&[(0, 0), (3, 0), (-4, 2), (30, 0)]);
        let mut inhabited = Inhabited::default();
        inhabited.set_radius(3);
        for _ in 0..5 {
            inhabited.tick(&world, [8.0, 8.0]);
        }
        assert_eq!(inhabited.at(ColumnPos { x: 0, z: 0 }), 5);
        assert_eq!(inhabited.at(ColumnPos { x: 3, z: 0 }), 5);
        assert_eq!(inhabited.at(ColumnPos { x: -4, z: 2 }), 0);
        assert_eq!(inhabited.at(ColumnPos { x: 30, z: 0 }), 0);
    }

    #[test]
    fn negative_coordinates_use_the_chunk_below_zero() {
        let world = world_with(&[(-1, -1), (0, 0)]);
        let mut inhabited = Inhabited::default();
        inhabited.set_radius(0);
        inhabited.tick(&world, [-0.5, -0.5]);
        assert_eq!(inhabited.at(ColumnPos { x: -1, z: -1 }), 1);
        assert_eq!(inhabited.at(ColumnPos { x: 0, z: 0 }), 0);
    }

    #[test]
    fn time_adds_up_when_the_player_moves_or_the_view_distance_changes() {
        let world = world_with(&[(0, 0), (1, 0), (2, 0), (0, 2)]);
        let mut inhabited = Inhabited::default();
        inhabited.set_radius(1);
        let at = |inhabited: &Inhabited| {
            [(0, 0), (1, 0), (2, 0), (0, 2)].map(|(x, z)| inhabited.at(ColumnPos { x, z }))
        };
        assert_eq!(at(&inhabited), [0; 4]);
        inhabited.tick(&world, [8.0, 8.0]);
        inhabited.tick(&world, [8.0, 8.0]);
        assert_eq!(at(&inhabited), [2, 2, 0, 0]);
        inhabited.tick(&world, [24.0, 8.0]);
        assert_eq!(at(&inhabited), [3, 3, 1, 0]);
        inhabited.set_radius(2);
        inhabited.tick(&world, [24.0, 8.0]);
        assert_eq!(at(&inhabited), [4, 4, 2, 1]);
        inhabited.tick(&world, [8.0, 8.0]);
        assert_eq!(at(&inhabited), [5, 5, 3, 2]);
    }

    #[test]
    fn time_stays_after_a_chunk_is_unloaded_and_loaded_again() {
        let mut world = world_with(&[(0, 0)]);
        let mut inhabited = Inhabited::default();
        inhabited.tick(&world, [0.0, 0.0]);
        world.take_column(ColumnPos { x: 0, z: 0 });
        inhabited.tick(&world, [0.0, 0.0]);
        assert_eq!(inhabited.at(ColumnPos { x: 0, z: 0 }), 1);
    }
}
