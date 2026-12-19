use mako_world::{ColumnPos, World};
use rustc_hash::FxHashMap;

const DEFAULT_RADIUS: i32 = 10;

#[derive(Debug)]
pub struct Inhabited {
    ticks: FxHashMap<ColumnPos, u64>,
    radius: i32,
}

impl Default for Inhabited {
    fn default() -> Self {
        Self {
            ticks: FxHashMap::default(),
            radius: DEFAULT_RADIUS,
        }
    }
}

impl Inhabited {
    pub fn set_radius(&mut self, chunks: u8) {
        self.radius = i32::from(chunks);
    }

    pub fn tick(&mut self, world: &World, player: [f64; 2]) {
        let center = ColumnPos {
            x: (player[0].floor() as i32).div_euclid(16),
            z: (player[1].floor() as i32).div_euclid(16),
        };
        for (pos, _) in world.columns() {
            if (pos.x - center.x).abs().max((pos.z - center.z).abs()) <= self.radius {
                *self.ticks.entry(*pos).or_default() += 1;
            }
        }
    }

    pub fn at(&self, pos: ColumnPos) -> u64 {
        self.ticks.get(&pos).copied().unwrap_or(0)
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
    fn time_stays_after_a_chunk_is_unloaded_and_loaded_again() {
        let mut world = world_with(&[(0, 0)]);
        let mut inhabited = Inhabited::default();
        inhabited.tick(&world, [0.0, 0.0]);
        world.take_column(ColumnPos { x: 0, z: 0 });
        inhabited.tick(&world, [0.0, 0.0]);
        assert_eq!(inhabited.at(ColumnPos { x: 0, z: 0 }), 1);
    }
}
