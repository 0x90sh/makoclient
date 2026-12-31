//! The blocks near the camera that the entity pass draws from their block entity: banners,
//! player and dragon heads, `block_things`, beacons, gateways and the text on signs. They are found in one
//! walk a frame, and a table by block state says what a block is: a base can have thousands of
//! chests, furnaces and hoppers in range that are none of these.

use mako_render::v774::block_entities::{DRAGON_TILE, PLAYER_TILE, banner_of, sign_of, skull_of};
use mako_world_v774::{BlockRegistry, BlockState, World};

use super::block_things;

/// Block entities within this many blocks are drawn.
const RANGE: f64 = 64.0;
/// Beacons and end gateways within this many blocks show, and send up their beam.
const BEAM_RANGE: f64 = 192.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Other,
    Banner,
    Head,
    Thing,
    Beacon,
    Gateway,
    Sign,
    /// A spawner with a mob in it.
    Cage,
    /// Items lie in it: a campfire or a shelf.
    Laid,
}

impl Kind {
    fn of(name: &str) -> Self {
        if banner_of(name).is_some() {
            Self::Banner
        } else if skull_of(name).is_some_and(|s| s.tile == PLAYER_TILE || s.tile == DRAGON_TILE) {
            Self::Head
        } else if block_things::is_drawn(name) {
            Self::Thing
        } else if name == "beacon" {
            Self::Beacon
        } else if name == "end_gateway" {
            Self::Gateway
        } else if sign_of(name).is_some() {
            Self::Sign
        } else if matches!(name, "spawner" | "trial_spawner") {
            Self::Cage
        } else if name.ends_with("campfire") || name.ends_with("_shelf") {
            Self::Laid
        } else {
            Self::Other
        }
    }
}

/// The kind of every block state.
#[derive(Debug, Default)]
pub struct Kinds(Vec<Kind>);

impl Kinds {
    pub fn new(registry: &BlockRegistry) -> Self {
        let kind = |state| registry.short_name(state).map_or(Kind::Other, Kind::of);
        Self(
            (0..registry.state_count() as BlockState)
                .map(kind)
                .collect(),
        )
    }

    pub fn get(&self, state: BlockState) -> Kind {
        self.0.get(state as usize).copied().unwrap_or(Kind::Other)
    }
}

struct NearBlock {
    kind: Kind,
    at: [i32; 3],
    state: BlockState,
}

#[derive(Default)]
pub struct NearBlocks {
    found: Vec<NearBlock>,
}

impl NearBlocks {
    /// Looks through the block entities near `eye` once more. Signs count their range from
    /// `view`, where the picture is taken from: a few blocks away with F5.
    pub fn find(&mut self, world: &World, kinds: &Kinds, eye: [f64; 3], view: [f64; 3]) {
        self.found.clear();
        walk(world, eye, BEAM_RANGE, |at, state| {
            let kind = kinds.get(state);
            let from = if kind == Kind::Sign { view } else { eye };
            if matches!(kind, Kind::Beacon | Kind::Gateway)
                || (kind != Kind::Other && distance_squared(at, from) <= RANGE * RANGE)
            {
                self.found.push(NearBlock { kind, at, state });
            }
        });
        // Only so many items have a texture cell at a time: the nearest shelves get theirs first.
        if self.found.iter().any(|block| block.kind == Kind::Laid) {
            let distance = |block: &NearBlock| distance_squared(block.at, eye);
            self.found
                .sort_unstable_by(|a, b| distance(a).total_cmp(&distance(b)));
        }
    }

    pub fn of(&self, kind: Kind) -> impl Iterator<Item = ([i32; 3], BlockState)> + '_ {
        self.found
            .iter()
            .filter(move |block| block.kind == kind)
            .map(|block| (block.at, block.state))
    }
}

/// From the middle of the block to `eye`.
pub fn distance_squared(at: [i32; 3], eye: [f64; 3]) -> f64 {
    let [dx, dy, dz] = std::array::from_fn(|i| f64::from(at[i]) + 0.5 - eye[i]);
    dx * dx + dy * dy + dz * dz
}

/// Calls `visit` with the place and the state of every block entity in the columns within
/// `reach` blocks of `eye`.
pub fn walk(world: &World, eye: [f64; 3], reach: f64, mut visit: impl FnMut([i32; 3], BlockState)) {
    let columns = |at: f64| {
        let edge = |at: f64| (at.floor() as i32) >> 4;
        edge(at - reach)..=edge(at + reach)
    };
    for chunk_x in columns(eye[0]) {
        for chunk_z in columns(eye[2]) {
            walk_column(world, (chunk_x, chunk_z), &mut visit);
        }
    }
}

/// Calls `visit` with the place and the state of every block entity in the column.
pub fn walk_column(
    world: &World,
    (chunk_x, chunk_z): (i32, i32),
    visit: &mut impl FnMut([i32; 3], BlockState),
) {
    let Some(column) = world.column(chunk_x, chunk_z) else {
        return;
    };
    for &(x, y, z) in column.block_entities.keys() {
        let Some(height) = y
            .checked_sub(world.dimension.min_y)
            .and_then(|height| usize::try_from(height).ok())
        else {
            continue;
        };
        let Some(section) = column.sections.get(height / 16) else {
            continue;
        };
        let state = section.get(usize::from(x), height % 16, usize::from(z));
        let at = [
            (chunk_x << 4) + i32::from(x),
            y,
            (chunk_z << 4) + i32::from(z),
        ];
        visit(at, state);
    }
}

#[cfg(test)]
mod tests {
    use mako_world_v774::{
        AIR, BiomeSection, BlockEntityEntry, Column, Dimension, LightSection, Section,
    };
    use rustc_hash::FxHashMap;

    use super::*;

    const REPORT: &[u8] = br#"{
        "minecraft:air": {"states": [{"id": 0, "default": true}]},
        "minecraft:chest": {"states": [{"id": 1, "default": true}]},
        "minecraft:white_banner": {"states": [{"id": 2, "default": true}]},
        "minecraft:player_head": {"states": [{"id": 3, "default": true}]},
        "minecraft:zombie_head": {"states": [{"id": 4, "default": true}]},
        "minecraft:bell": {"states": [{"id": 5, "default": true}]},
        "minecraft:beacon": {"states": [{"id": 6, "default": true}]},
        "minecraft:oak_wall_sign": {"states": [{"id": 7, "default": true}]},
        "minecraft:end_gateway": {"states": [{"id": 8, "default": true}]},
        "minecraft:oak_shelf": {"states": [{"id": 9, "default": true}]},
        "minecraft:campfire": {"states": [{"id": 10, "default": true}]}
    }"#;

    fn world(blocks: &[([i32; 3], BlockState)]) -> World {
        let dimension = Dimension::OVERWORLD;
        let mut world = World::new(dimension);
        for &([x, y, z], state) in blocks {
            let place = (x >> 4, z >> 4);
            let mut column = world.column(place.0, place.1).cloned().unwrap_or(Column {
                sections: vec![Section::Uniform(AIR); dimension.sections()],
                biomes: vec![BiomeSection::Uniform(0); dimension.sections()],
                sky_light: vec![LightSection::Absent; dimension.light_sections()],
                block_light: vec![LightSection::Uniform(0); dimension.light_sections()],
                block_entities: FxHashMap::default(),
            });
            column.block_entities.insert(
                ((x & 15) as u8, y, (z & 15) as u8),
                BlockEntityEntry {
                    kind: 0,
                    data: None,
                },
            );
            world.insert_column(place.0, place.1, column);
            world.set_block(x, y, z, state);
        }
        world
    }

    #[test]
    fn the_nearest_shelf_comes_first() {
        let registry = BlockRegistry::from_blocks_report(REPORT).unwrap();
        let kinds = Kinds::new(&registry);
        let world = world(&[
            ([9, 64, 0], 9),
            ([2, 64, 0], 10),
            ([5, 64, 0], 9),
            ([-30, 64, 0], 9),
        ]);
        let mut near = NearBlocks::default();
        near.find(&world, &kinds, [0.0, 64.0, 0.0], [0.0, 64.0, 0.0]);
        let places: Vec<i32> = near.of(Kind::Laid).map(|(at, _)| at[0]).collect();
        assert_eq!(places, [2, 5, 9, -30]);
    }

    #[test]
    fn a_state_is_what_its_block_is() {
        let registry = BlockRegistry::from_blocks_report(REPORT).unwrap();
        let kinds = Kinds::new(&registry);
        let expected = [
            Kind::Other,
            Kind::Other,
            Kind::Banner,
            Kind::Head,
            Kind::Other,
            Kind::Thing,
            Kind::Beacon,
            Kind::Sign,
            Kind::Gateway,
            Kind::Laid,
            Kind::Laid,
            Kind::Other,
        ];
        let seen: [Kind; 12] = std::array::from_fn(|state| kinds.get(state as BlockState));
        assert_eq!(seen, expected);
    }

    #[test]
    fn the_walk_sees_what_the_world_lists() {
        let blocks = [
            ([0, -64, 0], 1),
            ([15, 319, -1], 2),
            ([-17, 70, 33], 3),
            ([64, 0, 64], 5),
            ([200, 0, 0], 6),
            ([3, 400, 3], 7),
        ];
        let world = world(&blocks);
        for (eye, reach) in [([0.5, 70.0, 0.5], 64.0), ([-90.2, 0.0, 7.9], 192.0)] {
            let mut seen = Vec::new();
            walk(&world, eye, reach, |at, state| seen.push((at, state)));
            let listed: Vec<_> = world
                .block_entities_near(eye[0], eye[2], reach)
                .filter_map(|(at, _)| Some((at, world.block(at[0], at[1], at[2])?)))
                .collect();
            assert!(!seen.is_empty());
            assert_eq!(seen, listed);
        }
    }

    #[test]
    fn only_beacons_and_gateways_are_found_past_the_range() {
        let registry = BlockRegistry::from_blocks_report(REPORT).unwrap();
        let kinds = Kinds::new(&registry);
        let world = world(&[
            ([10, 70, 0], 2),
            ([70, 70, 0], 2),
            ([10, 70, 10], 1),
            ([150, 0, 0], 6),
            ([0, 60, 150], 8),
        ]);
        let mut near = NearBlocks::default();
        let eye = [0.0, 70.0, 0.0];
        near.find(&world, &kinds, eye, eye);
        let found = |kind| near.of(kind).collect::<Vec<_>>();
        assert_eq!(found(Kind::Banner), [([10, 70, 0], 2)]);
        assert_eq!(found(Kind::Beacon), [([150, 0, 0], 6)]);
        assert_eq!(found(Kind::Gateway), [([0, 60, 150], 8)]);
        assert_eq!(near.found.len(), 3);
    }

    #[test]
    fn signs_are_found_around_the_camera_of_the_picture() {
        let registry = BlockRegistry::from_blocks_report(REPORT).unwrap();
        let kinds = Kinds::new(&registry);
        let world = world(&[
            ([66, 70, 0], 7),
            ([-62, 70, 0], 7),
            ([66, 71, 0], 2),
            ([-62, 71, 0], 2),
        ]);
        let mut near = NearBlocks::default();
        near.find(&world, &kinds, [0.0, 70.0, 0.0], [4.0, 70.0, 0.0]);
        let found = |kind| near.of(kind).collect::<Vec<_>>();
        assert_eq!(found(Kind::Sign), [([66, 70, 0], 7)]);
        assert_eq!(found(Kind::Banner), [([-62, 71, 0], 2)]);
    }
}
