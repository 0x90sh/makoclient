use mako_physics::blocks_movement;
use mako_world::{BlockState, World};

use super::liquid;
use super::{BlockTicks, Pos, state_at};

const FIRE: u16 = 51;
const REST_DELAY: u64 = 2;
const FALL_DELAY: u64 = 1;

pub(super) fn falls(id: u16) -> bool {
    matches!(id, 12 | 13)
}

fn open_below(id: u16) -> bool {
    id == 0 || id == FIRE || liquid::kind(id).is_some()
}

fn replaceable(id: u16) -> bool {
    matches!(id, 31 | 32 | 78 | 106)
}

impl BlockTicks {
    pub(super) fn falling_changed(&mut self, at: Pos) {
        if !self.moving.contains(&at) {
            self.schedule(at, REST_DELAY);
        }
    }

    pub(super) fn falling_tick(&mut self, world: &mut World, at: Pos, state: BlockState) {
        let moving = self.moving.remove(&at);
        let down = [at[0], at[1] - 1, at[2]];
        let Some(floor) = state_at(world, down) else {
            return;
        };
        if open_below(floor.id()) {
            if self.put(world, at, BlockState::AIR) && self.put(world, down, state) {
                self.moving.insert(down);
                self.schedule(down, FALL_DELAY);
            }
        } else if moving && !blocks_movement(floor.id()) {
            self.put(world, at, BlockState::AIR);
            if replaceable(floor.id()) {
                self.put(world, down, state);
            } else {
                self.out.broken.push((at, state));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{STONE, flat_world, run, ticks};
    use super::*;

    const SAND: BlockState = BlockState::new(12, 0);
    const GRAVEL: BlockState = BlockState::new(13, 0);

    #[test]
    fn sand_falls_through_air_and_lands_on_the_floor() {
        let mut world = flat_world(60, 1);
        let mut ticks = ticks(&mut world);
        world.set_block(3, 70, 3, SAND);
        run(&mut ticks, &mut world, 4);
        assert!(world.block(3, 70, 3).is_air());
        assert!((62..70).any(|y| world.block(3, y, 3) == SAND));
        assert!(world.block(3, 61, 3).is_air());
        run(&mut ticks, &mut world, 20);
        assert_eq!(world.block(3, 61, 3), SAND);
        assert!(world.block(3, 62, 3).is_air());
        assert!(ticks.moving.is_empty());
    }

    #[test]
    fn a_resting_stack_falls_when_its_support_is_removed() {
        let mut world = flat_world(60, 1);
        let mut ticks = ticks(&mut world);
        world.set_block(1, 61, 1, STONE);
        world.set_block(1, 62, 1, SAND);
        world.set_block(1, 63, 1, GRAVEL);
        run(&mut ticks, &mut world, 10);
        assert_eq!(world.block(1, 62, 1), SAND);
        assert_eq!(world.block(1, 63, 1), GRAVEL);
        world.set_block(1, 61, 1, BlockState::AIR);
        run(&mut ticks, &mut world, 20);
        assert_eq!(world.block(1, 61, 1), SAND);
        assert_eq!(world.block(1, 62, 1), GRAVEL);
        assert!(world.block(1, 63, 1).is_air());
    }

    #[test]
    fn sand_sinks_through_water() {
        let mut world = flat_world(60, 1);
        let mut ticks = ticks(&mut world);
        for y in 61..65 {
            world.set_block(2, y, 2, BlockState::new(9, 0));
        }
        world.set_block(2, 66, 2, SAND);
        run(&mut ticks, &mut world, 12);
        assert_eq!(world.block(2, 61, 2), SAND);
    }

    #[test]
    fn falling_sand_breaks_into_an_item_on_a_torch_and_leaves_the_torch() {
        let mut world = flat_world(60, 1);
        let mut ticks = ticks(&mut world);
        let torch = BlockState::new(50, 5);
        world.set_block(2, 61, 2, torch);
        world.set_block(2, 64, 2, SAND);
        run(&mut ticks, &mut world, 12);
        assert_eq!(world.block(2, 61, 2), torch);
        assert!(world.block(2, 62, 2).is_air());
        assert!(ticks.output().broken.contains(&([2, 62, 2], SAND)));
    }

    #[test]
    fn falling_sand_replaces_tall_grass_and_sand_on_a_torch_stays() {
        let mut world = flat_world(60, 1);
        let mut ticks = ticks(&mut world);
        world.set_block(2, 61, 2, BlockState::new(31, 1));
        world.set_block(2, 64, 2, SAND);
        world.set_block(4, 61, 4, BlockState::new(50, 5));
        world.set_block(4, 62, 4, SAND);
        run(&mut ticks, &mut world, 12);
        assert_eq!(world.block(2, 61, 2), SAND);
        assert_eq!(world.block(4, 62, 4), SAND);
        assert!(ticks.output().broken.is_empty());
    }
}
