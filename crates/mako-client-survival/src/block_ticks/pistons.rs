use mako_world::pistons::{Mobility, PUSH_LIMIT, mobility};
use mako_world::{BlockState, World};

use super::redstone::{PISTON, PISTON_HEAD, STICKY_PISTON, block, step};
use super::{BlockTicks, Pos, state_at};

impl BlockTicks {
    pub(super) fn piston_events(&mut self, world: &mut World) {
        let pistons = std::mem::take(&mut self.redstone.pistons);
        for at in pistons {
            let Some(state) = state_at(world, at) else {
                continue;
            };
            let meta = state.meta();
            let facing = usize::from(meta & 7);
            if !matches!(state.id(), PISTON | STICKY_PISTON) || facing > 5 {
                continue;
            }
            let wants = self.redstone.piston_wants(world, at, facing);
            let extended = meta & 8 != 0;
            if wants && !extended {
                if self.extend(world, at, state, facing) {
                    self.piston_sound(at, "tile.piston.out");
                }
            } else if !wants && extended {
                self.retract(world, at, state, facing);
                self.piston_sound(at, "tile.piston.in");
            }
        }
    }

    fn piston_sound(&mut self, at: Pos, name: &'static str) {
        let pitch = self.rng.unit() as f32 * 0.25 + 0.6;
        let centre = [
            f64::from(at[0]) + 0.5,
            f64::from(at[1]) + 0.5,
            f64::from(at[2]) + 0.5,
        ];
        self.sound(name, centre, 0.5, pitch);
    }

    fn extend(&mut self, world: &mut World, at: Pos, state: BlockState, facing: usize) -> bool {
        let mut line = Vec::new();
        let mut cursor = step(at, facing);
        let end = loop {
            let Some(here) = state_at(world, cursor) else {
                return false;
            };
            if here.is_air() {
                break None;
            }
            match mobility(here) {
                Mobility::Blocked => return false,
                Mobility::Destroy | Mobility::Breaks => break Some((cursor, here)),
                Mobility::Normal => {
                    if line.len() == PUSH_LIMIT {
                        return false;
                    }
                    line.push((cursor, here));
                }
            }
            cursor = step(cursor, facing);
        };
        if let Some((spot, here)) = end {
            if mobility(here) == Mobility::Breaks {
                self.put(world, spot, BlockState::AIR);
            } else {
                self.replace(world, spot, here, BlockState::AIR);
            }
            self.redstone_around(spot);
        }
        for &(from, moved) in line.iter().rev() {
            let to = step(from, facing);
            self.put(world, to, moved);
            self.redstone_around(to);
        }
        let head = step(at, facing);
        let sticky = if state.id() == STICKY_PISTON { 8 } else { 0 };
        self.put(world, at, BlockState::new(state.id(), state.meta() | 8));
        self.put(
            world,
            head,
            BlockState::new(PISTON_HEAD, facing as u8 | sticky),
        );
        self.redstone_around(head);
        self.redstone_around(at);
        true
    }

    fn retract(&mut self, world: &mut World, at: Pos, state: BlockState, facing: usize) {
        self.put(world, at, BlockState::new(state.id(), state.meta() & 7));
        let head = step(at, facing);
        let here = block(world, head);
        if here.id() == PISTON_HEAD && usize::from(here.meta() & 7) == facing {
            let pulled = step(head, facing);
            let next = block(world, pulled);
            if state.id() == STICKY_PISTON && !next.is_air() && mobility(next) == Mobility::Normal {
                self.put(world, head, next);
                self.put(world, pulled, BlockState::AIR);
                self.redstone_around(pulled);
            } else {
                self.put(world, head, BlockState::AIR);
            }
        }
        self.redstone_around(head);
        self.redstone_around(at);
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{STONE, flat_world, run, ticks};
    use super::*;

    const Y: i32 = 61;
    const LEVER_ON: BlockState = BlockState::new(69, 5 | 8);

    fn rig(id: u16, line: &[BlockState]) -> (World, BlockTicks) {
        let mut world = flat_world(60, 1);
        let mut ticks = ticks(&mut world);
        world.set_block(0, Y, 0, BlockState::new(id, 5));
        for (i, &state) in line.iter().enumerate() {
            world.set_block(1 + i as i32, Y, 0, state);
        }
        run(&mut ticks, &mut world, 2);
        world.set_block(-1, Y, 0, LEVER_ON);
        run(&mut ticks, &mut world, 2);
        (world, ticks)
    }

    #[test]
    fn a_piston_pushes_up_to_twelve_blocks() {
        let (world, _) = rig(PISTON, &[STONE; 12]);
        assert_eq!(world.block(0, Y, 0), BlockState::new(PISTON, 5 | 8));
        assert_eq!(world.block(1, Y, 0), BlockState::new(PISTON_HEAD, 5));
        assert!((2..=13).all(|x| world.block(x, Y, 0) == STONE));
        let (world, _) = rig(PISTON, &[STONE; 13]);
        assert_eq!(world.block(0, Y, 0), BlockState::new(PISTON, 5));
        assert!((1..=13).all(|x| world.block(x, Y, 0) == STONE));
    }

    #[test]
    fn obsidian_and_block_entities_stop_a_piston() {
        for blocker in [
            BlockState::new(49, 0),
            BlockState::new(54, 2),
            BlockState::new(7, 0),
        ] {
            let (world, _) = rig(PISTON, &[STONE, blocker]);
            assert_eq!(world.block(0, Y, 0), BlockState::new(PISTON, 5));
            assert_eq!(world.block(2, Y, 0), blocker);
        }
    }

    #[test]
    fn fragile_blocks_end_the_line_and_drop() {
        let (world, mut ticks) = rig(PISTON, &[STONE, BlockState::new(38, 0), STONE]);
        assert_eq!(world.block(2, Y, 0), STONE);
        assert_eq!(world.block(3, Y, 0), STONE);
        assert_eq!(
            ticks.output().broken,
            vec![([2, Y, 0], BlockState::new(38, 0))]
        );
        let (world, mut ticks) = rig(PISTON, &[BlockState::new(9, 0)]);
        assert_eq!(world.block(1, Y, 0), BlockState::new(PISTON_HEAD, 5));
        assert!(ticks.output().broken.is_empty());
    }

    #[test]
    fn sticky_pistons_pull_one_block_and_plain_ones_do_not() {
        for (id, pulled) in [(STICKY_PISTON, true), (PISTON, false)] {
            let (mut world, mut ticks) = rig(id, &[STONE, STONE]);
            world.set_block(-1, Y, 0, BlockState::new(69, 5));
            run(&mut ticks, &mut world, 2);
            assert_eq!(world.block(0, Y, 0), BlockState::new(id, 5));
            assert_eq!(world.block(1, Y, 0) == STONE, pulled);
            assert_eq!(world.block(2, Y, 0) == STONE, !pulled);
            assert_eq!(world.block(3, Y, 0), STONE);
        }
    }

    #[test]
    fn a_sticky_piston_leaves_immovable_blocks_behind() {
        let (mut world, mut ticks) = rig(STICKY_PISTON, &[BlockState::AIR, BlockState::new(49, 0)]);
        world.set_block(-1, Y, 0, BlockState::new(69, 5));
        run(&mut ticks, &mut world, 2);
        assert!(world.block(1, Y, 0).is_air());
        assert_eq!(world.block(2, Y, 0), BlockState::new(49, 0));
    }

    #[test]
    fn a_piston_powered_from_above_its_side_extends() {
        let mut world = flat_world(60, 1);
        let mut ticks = ticks(&mut world);
        world.set_block(0, Y, 0, BlockState::new(PISTON, 5));
        world.set_block(-1, Y + 1, 0, BlockState::new(152, 0));
        run(&mut ticks, &mut world, 2);
        assert_eq!(world.block(0, Y, 0), BlockState::new(PISTON, 5 | 8));
    }

    #[test]
    fn a_piston_cannot_push_out_of_the_world() {
        let mut world = flat_world(60, 1);
        let mut ticks = ticks(&mut world);
        world.set_block(0, 254, 0, BlockState::new(PISTON, 1));
        world.set_block(0, 255, 0, STONE);
        world.set_block(1, 254, 0, BlockState::new(152, 0));
        run(&mut ticks, &mut world, 2);
        assert_eq!(world.block(0, 254, 0), BlockState::new(PISTON, 1));
    }

    #[test]
    fn breaking_the_head_resets_the_base() {
        let (mut world, mut ticks) = rig(PISTON, &[]);
        assert_eq!(world.block(0, Y, 0), BlockState::new(PISTON, 5 | 8));
        world.set_block(-1, Y, 0, BlockState::new(69, 5));
        world.set_block(1, Y, 0, BlockState::AIR);
        run(&mut ticks, &mut world, 2);
        assert_eq!(world.block(0, Y, 0), BlockState::new(PISTON, 5));
    }
}
