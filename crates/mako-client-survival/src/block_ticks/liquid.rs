use mako_physics::blocks_movement;
use mako_world::{BlockState, World};

use super::{BlockTicks, Pos, state_at};

const STONE: u16 = 1;
const COBBLESTONE: u16 = 4;
const OBSIDIAN: u16 = 49;
const WATER_FLOWING: u16 = 8;
const LAVA_FLOWING: u16 = 10;
const FALLING: i32 = 8;
const FLOW_AGE_MAX: i32 = 8;
const SOURCES_FOR_INFINITE: u32 = 2;
const COBBLESTONE_MAX_LEVEL: u8 = 4;
const LAVA_SLOWDOWN: u64 = 4;
const NO_DROP: i32 = 1000;
const SIDES: [[i32; 2]; 4] = [[0, -1], [1, 0], [0, 1], [-1, 0]];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Liquid {
    Water,
    Lava,
}

pub(super) fn kind(id: u16) -> Option<Liquid> {
    match id {
        8 | 9 => Some(Liquid::Water),
        10 | 11 => Some(Liquid::Lava),
        _ => None,
    }
}

impl Liquid {
    fn flowing(self) -> u16 {
        match self {
            Self::Water => WATER_FLOWING,
            Self::Lava => LAVA_FLOWING,
        }
    }

    fn decay(self) -> i32 {
        match self {
            Self::Water => 1,
            Self::Lava => 2,
        }
    }

    fn delay(self) -> u64 {
        match self {
            Self::Water => 5,
            Self::Lava => 30,
        }
    }

    fn reach(self) -> i32 {
        match self {
            Self::Water => 4,
            Self::Lava => 2,
        }
    }
}

fn level_of(state: Option<BlockState>, liquid: Liquid) -> Option<i32> {
    let state = state?;
    (kind(state.id()) == Some(liquid)).then(|| i32::from(state.meta()))
}

fn blocks_flow(state: Option<BlockState>) -> bool {
    let Some(state) = state else {
        return true;
    };
    let id = state.id();
    matches!(id, 63 | 64 | 65 | 68 | 71 | 83 | 90 | 193..=197) || blocks_movement(id)
}

fn can_flow_into(liquid: Liquid, state: Option<BlockState>) -> bool {
    let Some(target) = state else {
        return false;
    };
    let material = kind(target.id());
    material != Some(liquid)
        && !(liquid == Liquid::Water && material == Some(Liquid::Lava))
        && !blocks_flow(state)
}

fn offset(at: Pos, side: usize) -> Pos {
    [at[0] + SIDES[side][0], at[1], at[2] + SIDES[side][1]]
}

fn below(at: Pos) -> Pos {
    [at[0], at[1] - 1, at[2]]
}

impl BlockTicks {
    pub(super) fn liquid_changed(&mut self, world: &mut World, at: Pos, state: BlockState) {
        let Some(liquid) = kind(state.id()) else {
            return;
        };
        if liquid == Liquid::Lava && self.harden(world, at, state) {
            return;
        }
        self.schedule(at, liquid.delay());
    }

    fn harden(&mut self, world: &mut World, at: Pos, state: BlockState) -> bool {
        let touches_water = [[0, 1, 0], [1, 0, 0], [-1, 0, 0], [0, 0, 1], [0, 0, -1]]
            .iter()
            .any(|d| {
                let near = state_at(world, [at[0] + d[0], at[1] + d[1], at[2] + d[2]]);
                near.is_some_and(|n| kind(n.id()) == Some(Liquid::Water))
            });
        if !touches_water {
            return false;
        }
        let hardened = if state.meta() == 0 {
            OBSIDIAN
        } else if state.meta() <= COBBLESTONE_MAX_LEVEL {
            COBBLESTONE
        } else {
            return false;
        };
        self.put(world, at, BlockState::new(hardened, 0))
    }

    pub(super) fn liquid_tick(&mut self, world: &mut World, at: Pos, state: BlockState) {
        let Some(liquid) = kind(state.id()) else {
            return;
        };
        let mut level = i32::from(state.meta());
        let mut delay = liquid.delay();
        if level > 0 {
            let next = self.settled_level(world, at, liquid);
            if liquid == Liquid::Lava
                && level < FLOW_AGE_MAX
                && next < FLOW_AGE_MAX
                && next > level
                && self.rng.below(4) != 0
            {
                delay *= LAVA_SLOWDOWN;
            }
            if next != level {
                level = next;
                if level < 0 {
                    self.put(world, at, BlockState::AIR);
                    return;
                }
                self.put(world, at, BlockState::new(liquid.flowing(), level as u8));
                self.schedule(at, delay);
            }
        }
        let floor = state_at(world, below(at));
        if can_flow_into(liquid, floor) {
            let falling = if level >= FALLING {
                level
            } else {
                level + FALLING
            };
            self.flow_into(world, below(at), liquid, falling);
        } else if level == 0 || blocks_flow(floor) {
            let spread = if level >= FALLING {
                1
            } else {
                level + liquid.decay()
            };
            if spread >= FLOW_AGE_MAX {
                return;
            }
            let wanted = self.flow_sides(world, at, liquid);
            for (side, allowed) in wanted.into_iter().enumerate() {
                if allowed {
                    self.flow_into(world, offset(at, side), liquid, spread);
                }
            }
        }
    }

    fn settled_level(&self, world: &World, at: Pos, liquid: Liquid) -> i32 {
        let mut lowest = -100;
        let mut sources = 0;
        for side in 0..4 {
            let Some(level) = level_of(state_at(world, offset(at, side)), liquid) else {
                continue;
            };
            if level == 0 {
                sources += 1;
            }
            let level = if level >= FALLING { 0 } else { level };
            if lowest < 0 || level < lowest {
                lowest = level;
            }
        }
        let mut next = lowest + liquid.decay();
        if next >= FLOW_AGE_MAX || lowest < 0 {
            next = -1;
        }
        if let Some(above) = level_of(state_at(world, [at[0], at[1] + 1, at[2]]), liquid) {
            next = if above >= FALLING {
                above
            } else {
                above + FALLING
            };
        }
        if sources >= SOURCES_FOR_INFINITE && liquid == Liquid::Water {
            let floor = state_at(world, below(at));
            let solid_floor = floor.is_some_and(|f| blocks_movement(f.id()));
            let water_source = level_of(floor, liquid) == Some(0);
            if solid_floor || water_source {
                next = 0;
            }
        }
        next
    }

    fn flow_into(&mut self, world: &mut World, at: Pos, liquid: Liquid, level: i32) {
        let target = state_at(world, at);
        if !can_flow_into(liquid, target) {
            return;
        }
        let Some(target) = target else {
            return;
        };
        if liquid == Liquid::Lava && kind(target.id()) == Some(Liquid::Water) {
            self.put(world, at, BlockState::new(STONE, 0));
            return;
        }
        if self.replace(
            world,
            at,
            target,
            BlockState::new(liquid.flowing(), level as u8),
        ) {
            self.schedule(at, liquid.delay());
        }
    }

    fn flow_sides(&self, world: &World, at: Pos, liquid: Liquid) -> [bool; 4] {
        let mut cost = [NO_DROP; 4];
        for (side, slot) in cost.iter_mut().enumerate() {
            let next = offset(at, side);
            if !self.can_enter(world, next, liquid) {
                continue;
            }
            *slot = if blocks_flow(state_at(world, below(next))) {
                self.drop_cost(world, next, liquid, 1, (side + 2) % 4)
            } else {
                0
            };
        }
        let best = cost.into_iter().min().unwrap_or(NO_DROP);
        cost.map(|c| c == best)
    }

    fn can_enter(&self, world: &World, at: Pos, liquid: Liquid) -> bool {
        let state = state_at(world, at);
        !blocks_flow(state) && level_of(state, liquid).is_none_or(|level| level > 0)
    }

    fn drop_cost(&self, world: &World, at: Pos, liquid: Liquid, depth: i32, from: usize) -> i32 {
        let mut best = NO_DROP;
        for side in 0..4 {
            if side == from {
                continue;
            }
            let next = offset(at, side);
            if !self.can_enter(world, next, liquid) {
                continue;
            }
            if !blocks_flow(state_at(world, below(next))) {
                return depth;
            }
            if depth < liquid.reach() {
                best = best.min(self.drop_cost(world, next, liquid, depth + 1, (side + 2) % 4));
            }
        }
        best
    }
}

#[cfg(test)]
mod tests {
    use mako_world::World;

    use super::super::tests::{STONE, flat_world, run, ticks};
    use super::*;

    const SOURCE: BlockState = BlockState::new(9, 0);

    fn at(world: &World, x: i32, y: i32, z: i32) -> BlockState {
        world.block(x, y, z)
    }

    fn level(world: &World, x: i32, y: i32, z: i32) -> Option<u8> {
        let state = at(world, x, y, z);
        kind(state.id()).map(|_| state.meta())
    }

    #[test]
    fn water_on_a_flat_floor_spreads_in_a_diamond_of_seven_levels() {
        let mut world = flat_world(60, 2);
        let mut ticks = ticks(&mut world);
        world.set_block(0, 61, 0, SOURCE);
        run(&mut ticks, &mut world, 120);
        for x in -10i32..=10 {
            for z in -10i32..=10 {
                let distance = x.abs() + z.abs();
                let expected = (distance < 8).then_some(distance as u8);
                assert_eq!(level(&world, x, 61, z), expected, "at {x},{z}");
            }
        }
    }

    #[test]
    fn a_source_between_two_sources_becomes_a_source_and_stays_when_one_is_removed() {
        let mut world = flat_world(60, 2);
        let mut ticks = ticks(&mut world);
        world.set_block(0, 61, 0, SOURCE);
        world.set_block(2, 61, 0, SOURCE);
        run(&mut ticks, &mut world, 40);
        assert_eq!(level(&world, 1, 61, 0), Some(0));
        world.set_block(0, 61, 0, BlockState::AIR);
        run(&mut ticks, &mut world, 200);
        assert_eq!(level(&world, 1, 61, 0), Some(0));
        assert_eq!(level(&world, 2, 61, 0), Some(0));
    }

    #[test]
    fn two_sources_do_not_make_a_new_source_over_air() {
        let mut world = flat_world(60, 2);
        let mut ticks = ticks(&mut world);
        world.set_block(0, 62, 0, SOURCE);
        world.set_block(2, 62, 0, SOURCE);
        world.set_block(0, 61, 0, STONE);
        world.set_block(2, 61, 0, STONE);
        run(&mut ticks, &mut world, 40);
        assert_ne!(level(&world, 1, 62, 0), Some(0));
    }

    #[test]
    fn removing_the_source_drains_the_flow() {
        let mut world = flat_world(60, 2);
        let mut ticks = ticks(&mut world);
        world.set_block(0, 61, 0, SOURCE);
        run(&mut ticks, &mut world, 120);
        world.set_block(0, 61, 0, BlockState::AIR);
        run(&mut ticks, &mut world, 600);
        for x in -9..=9 {
            for z in -9..=9 {
                assert_eq!(level(&world, x, 61, z), None, "at {x},{z}");
            }
        }
    }

    #[test]
    fn water_falls_in_columns_and_spreads_where_it_lands() {
        let mut world = flat_world(60, 2);
        let mut ticks = ticks(&mut world);
        world.set_block(0, 65, 0, SOURCE);
        run(&mut ticks, &mut world, 80);
        for y in 61..65 {
            assert!(level(&world, 0, y, 0).is_some_and(|l| l >= 8), "at {y}");
        }
        assert_eq!(level(&world, -1, 61, 0), Some(9));
        assert_eq!(level(&world, 2, 61, 0), Some(1));
        assert_eq!(level(&world, 3, 61, 0), Some(2));
        assert_eq!(level(&world, 2, 62, 0), None);
    }

    #[test]
    fn water_heads_for_a_drop_within_reach_and_ignores_a_farther_one() {
        let mut near = flat_world(60, 2);
        let mut ticks_near = ticks(&mut near);
        near.set_block(5, 60, 0, BlockState::AIR);
        near.set_block(0, 61, 0, SOURCE);
        run(&mut ticks_near, &mut near, 80);
        assert!(level(&near, 5, 60, 0).is_some());
        assert_eq!(level(&near, -1, 61, 0), None);
        assert_eq!(level(&near, 0, 61, 1), None);

        let mut far = flat_world(60, 2);
        let mut ticks_far = ticks(&mut far);
        far.set_block(6, 60, 0, BlockState::AIR);
        far.set_block(0, 61, 0, SOURCE);
        run(&mut ticks_far, &mut far, 80);
        assert_eq!(level(&far, -1, 61, 0), Some(1));
        assert_eq!(level(&far, 0, 61, 1), Some(1));
    }

    #[test]
    fn lava_looks_for_a_drop_two_blocks_ahead_and_spreads_three_blocks() {
        let mut flat = flat_world(60, 2);
        let mut flat_ticks = ticks(&mut flat);
        flat.set_block(0, 61, 0, BlockState::new(11, 0));
        run(&mut flat_ticks, &mut flat, 600);
        assert_eq!(level(&flat, 3, 61, 0), Some(6));
        assert_eq!(level(&flat, 4, 61, 0), None);
        assert_eq!(level(&flat, 3, 61, 1), None);

        let mut near = flat_world(60, 2);
        let mut near_ticks = ticks(&mut near);
        near.set_block(3, 60, 0, BlockState::AIR);
        near.set_block(0, 61, 0, BlockState::new(11, 0));
        run(&mut near_ticks, &mut near, 300);
        assert!(level(&near, 3, 60, 0).is_some());
        assert_eq!(level(&near, -1, 61, 0), None);

        let mut far = flat_world(60, 2);
        let mut far_ticks = ticks(&mut far);
        far.set_block(4, 60, 0, BlockState::AIR);
        far.set_block(0, 61, 0, BlockState::new(11, 0));
        run(&mut far_ticks, &mut far, 300);
        assert_eq!(level(&far, -1, 61, 0), Some(2));
    }

    #[test]
    fn lava_flows_slower_than_water() {
        let mut world = flat_world(60, 2);
        let mut ticks = ticks(&mut world);
        world.set_block(0, 61, 0, SOURCE);
        world.set_block(0, 61, 8, BlockState::new(11, 0));
        run(&mut ticks, &mut world, 12);
        assert_eq!(level(&world, 2, 61, 0), Some(2));
        assert_eq!(level(&world, 1, 61, 8), None);
    }

    #[test]
    fn water_next_to_a_lava_source_makes_obsidian() {
        let mut world = flat_world(60, 2);
        let mut ticks = ticks(&mut world);
        world.set_block(0, 61, 0, BlockState::new(11, 0));
        world.set_block(1, 61, 0, SOURCE);
        run(&mut ticks, &mut world, 2);
        assert_eq!(at(&world, 0, 61, 0), BlockState::new(OBSIDIAN, 0));
    }

    #[test]
    fn water_next_to_flowing_lava_makes_cobblestone() {
        let mut world = flat_world(60, 2);
        let mut ticks = ticks(&mut world);
        world.set_block(0, 61, 0, BlockState::new(11, 0));
        run(&mut ticks, &mut world, 200);
        assert_eq!(level(&world, 1, 61, 0), Some(2));
        world.set_block(1, 61, 1, SOURCE);
        run(&mut ticks, &mut world, 3);
        assert_eq!(at(&world, 1, 61, 0), BlockState::new(COBBLESTONE, 0));
        assert_eq!(level(&world, 0, 61, 0), Some(0));
    }

    #[test]
    fn lava_pouring_into_water_makes_stone() {
        let mut world = flat_world(60, 2);
        let mut ticks = ticks(&mut world);
        world.set_block(0, 61, 0, SOURCE);
        world.set_block(0, 63, 0, BlockState::new(11, 0));
        run(&mut ticks, &mut world, 120);
        assert_eq!(at(&world, 0, 61, 0), STONE);
    }

    #[test]
    fn water_washes_away_a_torch_and_reports_it_for_drops() {
        let mut world = flat_world(60, 2);
        let mut ticks = ticks(&mut world);
        let torch = BlockState::new(50, 5);
        world.set_block(1, 61, 0, torch);
        world.set_block(0, 61, 0, SOURCE);
        run(&mut ticks, &mut world, 20);
        assert_eq!(level(&world, 1, 61, 0), Some(1));
        assert!(ticks.output().broken.contains(&([1, 61, 0], torch)));
    }

    #[test]
    fn water_does_not_enter_unloaded_columns_or_solid_blocks() {
        let mut world = flat_world(60, 0);
        let mut ticks = ticks(&mut world);
        world.set_block(1, 61, 0, STONE);
        world.set_block(15, 61, 0, SOURCE);
        run(&mut ticks, &mut world, 60);
        assert_eq!(level(&world, 16, 61, 0), None);
        assert_eq!(level(&world, 14, 61, 0), Some(1));
    }
}
