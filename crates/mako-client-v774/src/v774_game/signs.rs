//! Sign boards past the draw range of block entities.
//!
//! The real client draws a sign's board only while the sign is within 64 blocks of the camera
//! (measured: drawn at 63.1 blocks from the block's centre, gone from 64.1; scenarios
//! `40_sign_range` to `45_sign_range_76`). The boards are part of the chunk mesh here, so a sign
//! that has block entity data (what a server sends, the real client's condition) is marked
//! "lidless" while it is out of range: the mesher then leaves the board out, and the block is
//! meshed again whenever the sign crosses the range. A column's far signs are marked when it is
//! loaded, before its first mesh.

use mako_world_v774::World;
use rustc_hash::{FxHashMap, FxHashSet};

use super::near::{Kind, Kinds, distance_squared, walk, walk_column};

/// Boards are drawn within this many blocks of the camera.
pub const RANGE: f64 = 64.0;
/// Block entities are looked at within this many blocks (a little more than the range).
const SCAN: f64 = 72.0;

/// Whether a sign whose block centre is `distance_squared` from the camera is out of range.
pub fn out_of_range(distance_squared: f64) -> bool {
    distance_squared > RANGE * RANGE
}

#[derive(Default)]
pub struct Signs {
    /// By column: the mesh of one only asks for its own.
    hidden: FxHashMap<(i32, i32), FxHashSet<[i32; 3]>>,
    gone: Vec<[i32; 3]>,
    changes: Vec<([i32; 3], bool)>,
}

impl Signs {
    pub fn clear(&mut self) {
        self.hidden.clear();
    }

    /// The signs of a column that the chunk mesh draws without their board.
    pub fn hidden(&self, x: i32, z: i32) -> impl Iterator<Item = [i32; 3]> + '_ {
        self.hidden.get(&(x, z)).into_iter().flatten().copied()
    }

    fn is_hidden(&self, at: [i32; 3]) -> bool {
        let signs = self.hidden.get(&column_of(at));
        signs.is_some_and(|signs| signs.contains(&at))
    }

    /// Notes a sign as hidden or shown; true when its block needs meshing again.
    fn set(&mut self, world: &mut World, at: [i32; 3], hidden: bool) -> bool {
        let column = column_of(at);
        if hidden {
            self.hidden.entry(column).or_default().insert(at);
        } else if let Some(signs) = self.hidden.get_mut(&column) {
            signs.remove(&at);
            if signs.is_empty() {
                self.hidden.remove(&column);
            }
        }
        world.set_lidless(at, hidden)
    }

    /// Hides the boards of a column that was just loaded and is not meshed yet. `tick` looks no
    /// farther than `SCAN`.
    pub fn column_loaded(
        &mut self,
        world: &mut World,
        kinds: &Kinds,
        eye: [f64; 3],
        (x, z): (i32, i32),
    ) {
        self.changes.clear();
        walk_column(world, (x, z), &mut |at, state| {
            if kinds.get(state) == Kind::Sign && out_of_range(distance_squared(at, eye)) {
                self.changes.push((at, true));
            }
        });
        for i in 0..self.changes.len() {
            let (at, out) = self.changes[i];
            self.set(world, at, out);
        }
    }

    /// Hides the boards that left the range and brings back the ones that entered it (or whose
    /// sign is gone); the blocks that need meshing again go to `dirty`.
    pub fn tick(
        &mut self,
        world: &mut World,
        kinds: &Kinds,
        eye: [f64; 3],
        dirty: &mut Vec<[i32; 3]>,
    ) {
        // Nothing is left to mesh of a column that was unloaded.
        self.hidden.retain(|&(x, z), signs| {
            let loaded = world.column(x, z).is_some();
            if !loaded {
                for &at in signs.iter() {
                    world.set_lidless(at, false);
                }
            }
            loaded
        });
        // Signs that were broken or replaced (and their data dropped).
        self.gone.clear();
        for &at in self.hidden.values().flatten() {
            let still_sign = world
                .block(at[0], at[1], at[2])
                .is_some_and(|state| kinds.get(state) == Kind::Sign);
            if !still_sign {
                self.gone.push(at);
            }
        }
        for i in 0..self.gone.len() {
            let at = self.gone[i];
            if self.set(world, at, false) {
                dirty.push(at);
            }
        }
        // The signs near the range.
        self.changes.clear();
        walk(world, eye, SCAN, |at, state| {
            if kinds.get(state) != Kind::Sign {
                return;
            }
            let out = out_of_range(distance_squared(at, eye));
            if out != self.is_hidden(at) {
                self.changes.push((at, out));
            }
        });
        for i in 0..self.changes.len() {
            let (at, out) = self.changes[i];
            if self.set(world, at, out) {
                dirty.push(at);
            }
        }
    }
}

fn column_of(at: [i32; 3]) -> (i32, i32) {
    (at[0] >> 4, at[2] >> 4)
}

#[cfg(test)]
mod tests {
    use mako_world_v774::{
        BiomeSection, BlockEntityEntry, BlockRegistry, Column, Dimension, LightSection, Section,
    };

    use super::*;

    const SIGN: [i32; 3] = [100, 2, 8];

    /// A sign 100 blocks along x.
    fn world() -> (World, Kinds) {
        let registry = BlockRegistry::from_blocks_report(
            br#"{"minecraft:air": {"states": [{"id": 0, "default": true}]},
                "minecraft:oak_wall_sign": {"states": [{"id": 1, "default": true}]}}"#,
        )
        .unwrap();
        let mut world = World::new(Dimension::OVERWORLD);
        let dimension = world.dimension;
        let sign = BlockEntityEntry {
            kind: 0,
            data: None,
        };
        let column = Column {
            sections: vec![Section::Uniform(1); dimension.sections()],
            biomes: vec![BiomeSection::Uniform(0); dimension.sections()],
            sky_light: vec![LightSection::Absent; dimension.light_sections()],
            block_light: vec![LightSection::Uniform(0); dimension.light_sections()],
            block_entities: FxHashMap::from_iter([((4, 2, 8), sign)]),
        };
        world.insert_column(6, 0, column);
        (world, Kinds::new(&registry))
    }

    #[test]
    fn a_far_sign_has_no_board_from_the_first_mesh_on() {
        let (mut world, kinds) = world();
        let mut signs = Signs::default();
        signs.column_loaded(&mut world, &kinds, [0.0, 2.0, 8.0], (6, 0));
        assert!(world.is_lidless(SIGN));
        assert_eq!(signs.hidden(6, 0).collect::<Vec<_>>(), [SIGN]);
        assert_eq!(signs.hidden(5, 0).count(), 0);
        let mut dirty = Vec::new();
        signs.tick(&mut world, &kinds, [0.0, 2.0, 8.0], &mut dirty);
        signs.tick(&mut world, &kinds, [30.0, 2.0, 8.0], &mut dirty);
        assert!(world.is_lidless(SIGN) && dirty.is_empty());
        signs.tick(&mut world, &kinds, [40.0, 2.0, 8.0], &mut dirty);
        assert!(!world.is_lidless(SIGN));
        assert_eq!(dirty, [SIGN]);
        assert_eq!(signs.hidden(6, 0).count(), 0);
        // One that is loaded in range keeps its board.
        signs.column_loaded(&mut world, &kinds, [40.0, 2.0, 8.0], (6, 0));
        assert!(!world.is_lidless(SIGN));
    }

    #[test]
    fn a_hidden_sign_is_forgotten_with_its_column() {
        let (mut world, kinds) = world();
        let mut signs = Signs::default();
        signs.column_loaded(&mut world, &kinds, [0.0, 2.0, 8.0], (6, 0));
        world.unload(6, 0);
        let mut dirty = Vec::new();
        signs.tick(&mut world, &kinds, [0.0, 2.0, 8.0], &mut dirty);
        assert!(dirty.is_empty() && !world.is_lidless(SIGN));
        assert_eq!(signs.hidden(6, 0).count(), 0);
    }

    #[test]
    fn the_range_is_the_measured_one() {
        // Drawn at 63.1 blocks, gone from 64.1.
        assert!(!out_of_range(63.1 * 63.1));
        assert!(out_of_range(64.1 * 64.1));
        assert!(!out_of_range(64.0 * 64.0));
    }
}
