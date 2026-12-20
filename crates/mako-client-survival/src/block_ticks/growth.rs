use mako_integrated_server::{
    AXIS_Y, TreePart, TreeShape, grow_tree, state_id, state_meta, tree_shape,
};
use mako_world::light::light_tables;
use mako_world::{BlockState, World};

use super::{BlockTicks, Pos, light_at, state_at};

const GRASS: u16 = 2;
const DIRT: u16 = 3;
const SAPLING: u16 = 6;
const FARMLAND: u16 = 60;
const CACTUS: u16 = 81;
const CANE: u16 = 83;
const LEAVES: u16 = 18;
const LEAVES_2: u16 = 161;
const LOG: u16 = 17;
const LOG_2: u16 = 162;
const GROW_LIGHT: u8 = 9;
const SPREAD_LIGHT: u8 = 4;
const DARK_OPACITY: u8 = 2;
const SAPLING_STAGE: u8 = 8;
const RIPE: u8 = 7;
const FULL_AGE: u8 = 15;
const MAX_STALK: i32 = 3;
const WATER_RANGE: i32 = 4;
const GRASS_TRIES: usize = 4;
const SAPLING_ODDS: u32 = 7;
const CROP_BASE: f32 = 25.0;

pub(super) fn grows(id: u16) -> bool {
    matches!(
        id,
        GRASS | SAPLING | FARMLAND | CACTUS | CANE | 59 | 141 | 142
    )
}

fn is_crop(id: u16) -> bool {
    matches!(id, 59 | 141 | 142)
}

fn is_planted(id: u16) -> bool {
    is_crop(id) || matches!(id, 104 | 105)
}

fn above(at: Pos) -> Pos {
    [at[0], at[1] + 1, at[2]]
}

fn is_water(state: Option<BlockState>) -> bool {
    state.is_some_and(|s| matches!(s.id(), 8 | 9))
}

impl BlockTicks {
    pub(super) fn growth_tick(&mut self, world: &mut World, at: Pos, state: BlockState, dim: u8) {
        match state.id() {
            GRASS => self.grass_tick(world, at, dim),
            SAPLING => self.sapling_tick(world, at, state, dim),
            FARMLAND => self.farmland_tick(world, at, state),
            CACTUS | CANE => self.stalk_tick(world, at, state),
            _ => self.crop_tick(world, at, state, dim),
        }
    }

    fn crop_tick(&mut self, world: &mut World, at: Pos, state: BlockState, dim: u8) {
        if state.meta() >= RIPE || light_at(world, above(at), dim) < GROW_LIGHT {
            return;
        }
        let rate = growth_rate(world, at, state.id());
        let odds = (CROP_BASE / rate) as u32 + 1;
        if self.rng.below(odds) == 0 {
            self.put(world, at, BlockState::new(state.id(), state.meta() + 1));
        }
    }

    fn farmland_tick(&mut self, world: &mut World, at: Pos, state: BlockState) {
        let wet = (-WATER_RANGE..=WATER_RANGE).any(|dx| {
            (-WATER_RANGE..=WATER_RANGE).any(|dz| {
                (0..=1).any(|dy| is_water(state_at(world, [at[0] + dx, at[1] + dy, at[2] + dz])))
            })
        });
        if wet {
            if state.meta() < RIPE {
                self.put(world, at, BlockState::new(FARMLAND, RIPE));
            }
        } else if state.meta() > 0 {
            self.put(world, at, BlockState::new(FARMLAND, state.meta() - 1));
        } else if !state_at(world, above(at)).is_some_and(|s| is_planted(s.id())) {
            self.put(world, at, BlockState::new(DIRT, 0));
        }
    }

    fn stalk_tick(&mut self, world: &mut World, at: Pos, state: BlockState) {
        if !state_at(world, above(at)).is_some_and(|s| s.is_air()) {
            return;
        }
        let mut height = 1;
        while state_at(world, [at[0], at[1] - height, at[2]]).is_some_and(|s| s.id() == state.id())
        {
            height += 1;
        }
        if height >= MAX_STALK {
            return;
        }
        if state.meta() >= FULL_AGE {
            self.put(world, above(at), BlockState::new(state.id(), 0));
            self.put(world, at, BlockState::new(state.id(), 0));
        } else {
            self.put(world, at, BlockState::new(state.id(), state.meta() + 1));
        }
    }

    fn grass_tick(&mut self, world: &mut World, at: Pos, dim: u8) {
        let cover = above(at);
        let covered = state_at(world, cover).map_or(0, |s| light_tables().opacity(s));
        let light = light_at(world, cover, dim);
        if light < SPREAD_LIGHT && covered > DARK_OPACITY {
            self.put(world, at, BlockState::new(DIRT, 0));
            return;
        }
        if light < GROW_LIGHT {
            return;
        }
        for _ in 0..GRASS_TRIES {
            let target = [
                at[0] + self.rng.below(3) as i32 - 1,
                at[1] + self.rng.below(5) as i32 - 3,
                at[2] + self.rng.below(3) as i32 - 1,
            ];
            if state_at(world, target) != Some(BlockState::new(DIRT, 0)) {
                continue;
            }
            let roof = above(target);
            let open =
                state_at(world, roof).is_some_and(|s| light_tables().opacity(s) <= DARK_OPACITY);
            if open && light_at(world, roof, dim) >= SPREAD_LIGHT {
                self.put(world, target, BlockState::new(GRASS, 0));
            }
        }
    }

    fn sapling_tick(&mut self, world: &mut World, at: Pos, state: BlockState, dim: u8) {
        if light_at(world, above(at), dim) < GROW_LIGHT || !self.rng.one_in(SAPLING_ODDS) {
            return;
        }
        if state.meta() & SAPLING_STAGE == 0 {
            self.put(
                world,
                at,
                BlockState::new(SAPLING, state.meta() | SAPLING_STAGE),
            );
        } else {
            self.grow_tree(world, at, state.meta() & 7);
        }
    }

    fn grow_tree(&mut self, world: &mut World, at: Pos, species: u8) {
        if self.generator >= 2 {
            self.grow_modern_tree(world, at, species);
            return;
        }
        let ground = at[1] - 1;
        let mut clear = true;
        tree_shape(|[dx, dy, dz], part| {
            if part == TreePart::Log(AXIS_Y) {
                let cell = [at[0] + dx, ground + dy, at[2] + dz];
                clear &= state_at(world, cell)
                    .is_some_and(|s| s.is_air() || s.id() == SAPLING || is_leaves(s.id()));
            }
        });
        if !clear {
            return;
        }
        let (log, leaves, variant) = if species < 4 {
            (LOG, LEAVES, species)
        } else {
            (LOG_2, LEAVES_2, species - 4)
        };
        tree_shape(|[dx, dy, dz], part| {
            let cell = [at[0] + dx, ground + dy, at[2] + dz];
            match part {
                TreePart::Log(_) => {
                    self.put(world, cell, BlockState::new(log, variant));
                }
                _ => {
                    if state_at(world, cell).is_some_and(|s| s.is_air()) {
                        self.put(world, cell, BlockState::new(leaves, variant));
                    }
                }
            }
        });
    }

    fn grow_modern_tree(&mut self, world: &mut World, at: Pos, species: u8) {
        let same = |cell: Pos| {
            state_at(world, cell).is_some_and(|s| s.id() == SAPLING && s.meta() & 7 == species)
        };
        let grove = [[0, 0], [-1, 0], [0, -1], [-1, -1]]
            .into_iter()
            .find(|[ox, oz]| {
                [[0, 0], [1, 0], [0, 1], [1, 1]]
                    .iter()
                    .all(|[dx, dz]| same([at[0] + ox + dx, at[1], at[2] + oz + dz]))
            });
        let roll = self.rng.below(10);
        let shape = match (species, grove) {
            (0, _) if roll == 0 => TreeShape::FancyOak,
            (0, _) => TreeShape::SmallOak,
            (1, _) => TreeShape::Spruce,
            (2, _) => TreeShape::Birch,
            (3, Some(_)) => TreeShape::BigJungle,
            (3, None) => TreeShape::SmallJungle,
            (4, _) => TreeShape::Acacia,
            (5, Some(_)) => TreeShape::DarkOak,
            _ => return,
        };
        let anchor = match (shape.trunk_width(), grove) {
            (2, Some([ox, oz])) => [at[0] + ox, at[1] - 1, at[2] + oz],
            (2, None) => return,
            _ => [at[0], at[1] - 1, at[2]],
        };
        let mut clear = true;
        let seed = u64::from(self.rng.next_u32()) << 32 | u64::from(self.rng.next_u32());
        grow_tree(shape, seed, |[dx, dy, dz], part| {
            if matches!(part, TreePart::Log(_)) {
                let cell = [anchor[0] + dx, anchor[1] + dy, anchor[2] + dz];
                clear &= state_at(world, cell)
                    .is_some_and(|s| s.is_air() || s.id() == SAPLING || is_leaves(s.id()));
            }
        });
        if !clear {
            return;
        }
        grow_tree(shape, seed, |[dx, dy, dz], part| {
            let cell = [anchor[0] + dx, anchor[1] + dy, anchor[2] + dz];
            let state = shape.state(part);
            let block = BlockState::new(state_id(state), state_meta(state));
            let free = state_at(world, cell).is_some_and(|s| {
                s.is_air()
                    || (matches!(part, TreePart::Log(_))
                        && (s.id() == SAPLING || is_leaves(s.id())))
            });
            if free {
                self.put(world, cell, block);
            }
        });
    }
}

fn is_leaves(id: u16) -> bool {
    matches!(id, LEAVES | LEAVES_2)
}

fn growth_rate(world: &World, at: Pos, crop: u16) -> f32 {
    let mut rate = 1.0;
    for dx in -1..=1 {
        for dz in -1..=1 {
            let soil = state_at(world, [at[0] + dx, at[1] - 1, at[2] + dz]);
            let mut share = match soil {
                Some(s) if s.id() == FARMLAND && s.meta() > 0 => 3.0,
                Some(s) if s.id() == FARMLAND => 1.0,
                _ => 0.0,
            };
            if dx != 0 || dz != 0 {
                share /= 4.0;
            }
            rate += share;
        }
    }
    let same = |dx: i32, dz: i32| {
        state_at(world, [at[0] + dx, at[1], at[2] + dz]).is_some_and(|s| s.id() == crop)
    };
    let along_x = same(-1, 0) || same(1, 0);
    let along_z = same(0, -1) || same(0, 1);
    let diagonal = same(-1, -1) || same(1, -1) || same(-1, 1) || same(1, 1);
    if (along_x && along_z) || diagonal {
        rate /= 2.0;
    }
    rate
}

#[cfg(test)]
mod tests {
    use super::super::tests::{flat_world, ticks, ticks_for};
    use super::*;

    const WET_FARMLAND: BlockState = BlockState::new(FARMLAND, 7);
    const DAY: u8 = 0;
    const NIGHT: u8 = 11;

    fn hammer(ticks: &mut BlockTicks, world: &mut World, at: Pos, dim: u8, times: u32) {
        for _ in 0..times {
            ticks.random_tick(world, at, dim);
        }
    }

    fn field(world: &mut World, crop: BlockState) {
        for x in -2..=2 {
            for z in -2..=2 {
                world.set_block(x, 60, z, WET_FARMLAND);
            }
        }
        world.set_block(0, 61, 0, crop);
    }

    #[test]
    fn wheat_grows_to_ripe_in_daylight_and_never_beyond() {
        let mut world = flat_world(60, 1);
        let mut ticks = ticks(&mut world);
        field(&mut world, BlockState::new(59, 0));
        hammer(&mut ticks, &mut world, [0, 61, 0], DAY, 4000);
        assert_eq!(world.block(0, 61, 0), BlockState::new(59, 7));
    }

    #[test]
    fn carrots_and_potatoes_grow_the_same_way() {
        for id in [141, 142] {
            let mut world = flat_world(60, 1);
            let mut ticks = ticks(&mut world);
            field(&mut world, BlockState::new(id, 0));
            hammer(&mut ticks, &mut world, [0, 61, 0], DAY, 4000);
            assert_eq!(world.block(0, 61, 0), BlockState::new(id, 7));
        }
    }

    #[test]
    fn crops_do_not_grow_in_the_dark() {
        let mut world = flat_world(60, 1);
        let mut ticks = ticks(&mut world);
        field(&mut world, BlockState::new(59, 2));
        hammer(&mut ticks, &mut world, [0, 61, 0], NIGHT, 4000);
        assert_eq!(world.block(0, 61, 0), BlockState::new(59, 2));
    }

    #[test]
    fn the_growth_rate_follows_the_soil_and_halves_in_crowded_rows() {
        let mut world = flat_world(60, 1);
        field(&mut world, BlockState::new(59, 0));
        assert_eq!(growth_rate(&world, [0, 61, 0], 59), 10.0);
        for x in -2..=2 {
            for z in -2..=2 {
                world.set_block(x, 60, z, BlockState::new(FARMLAND, 0));
            }
        }
        assert_eq!(growth_rate(&world, [0, 61, 0], 59), 4.0);
        world.set_block(1, 61, 0, BlockState::new(59, 0));
        assert_eq!(growth_rate(&world, [0, 61, 0], 59), 4.0);
        world.set_block(0, 61, 1, BlockState::new(59, 0));
        assert_eq!(growth_rate(&world, [0, 61, 0], 59), 2.0);
        assert_eq!(growth_rate(&world, [0, 61, 0], 141), 4.0);
    }

    #[test]
    fn farmland_dries_without_water_and_turns_to_dirt_unless_planted() {
        let mut world = flat_world(60, 1);
        let mut ticks = ticks(&mut world);
        world.set_block(0, 60, 0, WET_FARMLAND);
        world.set_block(5, 60, 5, WET_FARMLAND);
        world.set_block(5, 61, 5, BlockState::new(59, 0));
        hammer(&mut ticks, &mut world, [0, 60, 0], DAY, 8);
        assert_eq!(world.block(0, 60, 0), BlockState::new(DIRT, 0));
        hammer(&mut ticks, &mut world, [5, 60, 5], DAY, 20);
        assert_eq!(world.block(5, 60, 5), BlockState::new(FARMLAND, 0));
    }

    #[test]
    fn farmland_next_to_water_becomes_fully_wet() {
        let mut world = flat_world(60, 1);
        let mut ticks = ticks(&mut world);
        world.set_block(0, 60, 0, BlockState::new(FARMLAND, 1));
        world.set_block(3, 61, 3, BlockState::new(9, 0));
        hammer(&mut ticks, &mut world, [0, 60, 0], DAY, 1);
        assert_eq!(world.block(0, 60, 0), WET_FARMLAND);
    }

    #[test]
    fn a_sapling_grows_a_tree_after_two_stages_and_only_in_light() {
        let mut world = flat_world(60, 2);
        let mut ticks = ticks(&mut world);
        world.set_block(0, 60, 0, BlockState::new(DIRT, 0));
        world.set_block(0, 61, 0, BlockState::new(SAPLING, 2));
        hammer(&mut ticks, &mut world, [0, 61, 0], NIGHT, 3000);
        assert_eq!(world.block(0, 61, 0), BlockState::new(SAPLING, 2));
        hammer(&mut ticks, &mut world, [0, 61, 0], DAY, 3000);
        for y in 61..65 {
            assert_eq!(world.block(0, y, 0), BlockState::new(LOG, 2));
        }
        assert_eq!(world.block(1, 64, 1), BlockState::new(LEAVES, 2));
        assert_eq!(world.block(0, 65, 0), BlockState::new(LEAVES, 2));
        assert!(world.block(0, 66, 0).is_air());
    }

    #[test]
    fn a_version_two_sapling_grows_the_species_shape() {
        let mut world = flat_world(60, 2);
        let mut ticks = ticks_for(&mut world, 2);
        world.set_block(0, 60, 0, BlockState::new(DIRT, 0));
        world.set_block(0, 61, 0, BlockState::new(SAPLING, 2));
        hammer(&mut ticks, &mut world, [0, 61, 0], DAY, 6000);
        let mut logs = 0;
        let mut leaves = 0;
        for y in 61..70 {
            for x in -3..=3 {
                for z in -3..=3 {
                    let block = world.block(x, y, z);
                    logs += i32::from(block == BlockState::new(LOG, 2));
                    leaves += i32::from(block == BlockState::new(LEAVES, 2));
                }
            }
        }
        assert!((5..=7).contains(&logs), "{logs} birch logs");
        assert!(leaves >= 25, "{leaves} birch leaves");
    }

    #[test]
    fn four_dark_oak_saplings_grow_one_two_by_two_tree() {
        let mut world = flat_world(60, 2);
        let mut ticks = ticks_for(&mut world, 2);
        for (x, z) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            world.set_block(x, 60, z, BlockState::new(DIRT, 0));
            world.set_block(x, 61, z, BlockState::new(SAPLING, 5));
        }
        for (x, z) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            hammer(&mut ticks, &mut world, [x, 61, z], DAY, 4000);
        }
        for (x, z) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            assert_eq!(world.block(x, 61, z), BlockState::new(LOG_2, 1));
        }
        assert_eq!(world.block(0, 70, 0).id(), 0);
    }

    #[test]
    fn a_lone_dark_oak_sapling_does_not_grow() {
        let mut world = flat_world(60, 2);
        let mut ticks = ticks_for(&mut world, 2);
        world.set_block(0, 61, 0, BlockState::new(SAPLING, 5));
        hammer(&mut ticks, &mut world, [0, 61, 0], DAY, 6000);
        assert_eq!(world.block(0, 61, 0).id(), SAPLING);
    }

    #[test]
    fn a_blocked_sapling_does_not_grow_into_a_tree() {
        let mut world = flat_world(60, 2);
        let mut ticks = ticks(&mut world);
        world.set_block(0, 61, 0, BlockState::new(SAPLING, 0));
        world.set_block(0, 64, 0, BlockState::new(1, 0));
        hammer(&mut ticks, &mut world, [0, 61, 0], DAY, 3000);
        assert_eq!(world.block(0, 61, 0).id(), SAPLING);
    }

    #[test]
    fn grass_spreads_to_lit_dirt_and_dies_under_a_roof() {
        let mut world = flat_world(60, 2);
        let mut ticks = ticks(&mut world);
        for x in -2..=2 {
            for z in -2..=2 {
                world.set_block(x, 60, z, BlockState::new(DIRT, 0));
            }
        }
        world.set_block(0, 60, 0, BlockState::new(GRASS, 0));
        hammer(&mut ticks, &mut world, [0, 60, 0], DAY, 300);
        assert_eq!(world.block(1, 60, 1), BlockState::new(GRASS, 0));
        assert_eq!(world.block(-1, 60, 0), BlockState::new(GRASS, 0));
        assert_eq!(world.block(2, 60, 2), BlockState::new(DIRT, 0));

        let mut dirty = Vec::new();
        world.set_block_lit(-1, 61, 0, BlockState::new(1, 0), &mut dirty);
        hammer(&mut ticks, &mut world, [-1, 60, 0], DAY, 1);
        assert_eq!(world.block(-1, 60, 0), BlockState::new(DIRT, 0));
    }

    #[test]
    fn sugar_cane_and_cactus_stop_at_three_blocks() {
        for id in [CANE, CACTUS] {
            let mut world = flat_world(60, 1);
            let mut ticks = ticks(&mut world);
            world.set_block(0, 61, 0, BlockState::new(id, 0));
            for _ in 0..8 {
                for y in 61..64 {
                    hammer(&mut ticks, &mut world, [0, y, 0], DAY, 40);
                }
            }
            assert_eq!(world.block(0, 63, 0).id(), id);
            assert!(world.block(0, 64, 0).is_air());
        }
    }

    #[test]
    fn a_stalk_waits_for_free_air_above() {
        let mut world = flat_world(60, 1);
        let mut ticks = ticks(&mut world);
        world.set_block(0, 61, 0, BlockState::new(CANE, 15));
        world.set_block(0, 62, 0, BlockState::new(1, 0));
        hammer(&mut ticks, &mut world, [0, 61, 0], DAY, 10);
        assert_eq!(world.block(0, 61, 0), BlockState::new(CANE, 15));
    }
}
