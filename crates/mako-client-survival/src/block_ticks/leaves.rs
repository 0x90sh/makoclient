use mako_world::{BlockState, World};

use super::{BlockTicks, Pos, state_at};

const REACH: i32 = 4;
const SPAN: usize = 2 * REACH as usize + 1;
const PLAYER_PLACED: u8 = 4;
const AXES: [Pos; 6] = [
    [1, 0, 0],
    [-1, 0, 0],
    [0, 1, 0],
    [0, -1, 0],
    [0, 0, 1],
    [0, 0, -1],
];

pub(super) fn is_leaves(id: u16) -> bool {
    matches!(id, 18 | 161)
}

fn is_log(id: u16) -> bool {
    matches!(id, 17 | 162)
}

fn cell(offset: Pos) -> usize {
    let [x, y, z] = offset.map(|v| (v + REACH) as usize);
    (y * SPAN + z) * SPAN + x
}

fn reaches_log(world: &World, at: Pos) -> bool {
    let mut seen = [false; SPAN * SPAN * SPAN];
    let mut queue = [([0i32; 3], 0i32); SPAN * SPAN * SPAN];
    let (mut head, mut tail) = (0, 1);
    seen[cell([0; 3])] = true;
    while head < tail {
        let (offset, depth) = queue[head];
        head += 1;
        if depth == REACH {
            continue;
        }
        for axis in AXES {
            let next = [
                offset[0] + axis[0],
                offset[1] + axis[1],
                offset[2] + axis[2],
            ];
            if next.iter().any(|v| v.abs() > REACH) || seen[cell(next)] {
                continue;
            }
            seen[cell(next)] = true;
            let Some(state) = state_at(world, [at[0] + next[0], at[1] + next[1], at[2] + next[2]])
            else {
                return true;
            };
            if is_log(state.id()) {
                return true;
            }
            if is_leaves(state.id()) {
                queue[tail] = (next, depth + 1);
                tail += 1;
            }
        }
    }
    false
}

impl BlockTicks {
    pub(super) fn leaves_tick(&mut self, world: &mut World, at: Pos, state: BlockState) {
        if state.meta() & PLAYER_PLACED != 0 || reaches_log(world, at) {
            return;
        }
        self.replace(world, at, state, BlockState::AIR);
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{flat_world, ticks};
    use super::*;

    const LOG: BlockState = BlockState::new(17, 0);
    const LEAVES: BlockState = BlockState::new(18, 0);

    fn tree(world: &mut World) {
        for y in 61..65 {
            world.set_block(0, y, 0, LOG);
        }
        for x in -2..=2 {
            for z in -2..=2 {
                for y in 63..66 {
                    if (x, z) != (0, 0) || y == 65 {
                        world.set_block(x, y, z, LEAVES);
                    }
                }
            }
        }
    }

    fn tick_all(ticks: &mut BlockTicks, world: &mut World, cells: &[Pos]) {
        for &cell in cells {
            ticks.random_tick(world, cell, 0);
        }
    }

    #[test]
    fn leaves_next_to_a_log_stay_and_the_tree_does_not_decay() {
        let mut world = flat_world(60, 1);
        let mut ticks = ticks(&mut world);
        tree(&mut world);
        let cells: Vec<Pos> = (-2..=2)
            .flat_map(|x| (-2..=2).flat_map(move |z| (63..65).map(move |y| [x, y, z])))
            .collect();
        tick_all(&mut ticks, &mut world, &cells);
        assert_eq!(world.block(2, 63, 2), LEAVES);
        assert_eq!(world.block(-2, 64, -2), LEAVES);
        assert!(ticks.output().broken.is_empty());
    }

    #[test]
    fn leaves_decay_once_the_log_is_gone_and_report_a_drop() {
        let mut world = flat_world(60, 1);
        let mut ticks = ticks(&mut world);
        tree(&mut world);
        for y in 61..65 {
            world.set_block(0, y, 0, BlockState::AIR);
        }
        tick_all(&mut ticks, &mut world, &[[2, 63, 2], [1, 64, 1]]);
        assert!(world.block(2, 63, 2).is_air());
        assert!(world.block(1, 64, 1).is_air());
        assert!(ticks.output().broken.contains(&([2, 63, 2], LEAVES)));
    }

    #[test]
    fn leaves_four_steps_from_a_log_stay_and_five_decay() {
        let mut world = flat_world(60, 1);
        let mut ticks = ticks(&mut world);
        world.set_block(0, 62, 0, LOG);
        for x in 1..=5 {
            world.set_block(x, 62, 0, LEAVES);
        }
        tick_all(&mut ticks, &mut world, &[[4, 62, 0], [5, 62, 0]]);
        assert_eq!(world.block(4, 62, 0), LEAVES);
        assert!(world.block(5, 62, 0).is_air());
    }

    #[test]
    fn a_leaf_cut_off_by_a_gap_decays_but_one_connected_through_leaves_stays() {
        let mut world = flat_world(60, 1);
        let mut ticks = ticks(&mut world);
        world.set_block(0, 62, 0, LOG);
        world.set_block(1, 62, 0, LEAVES);
        world.set_block(2, 62, 0, LEAVES);
        world.set_block(3, 62, 0, BlockState::new(1, 0));
        world.set_block(4, 62, 0, LEAVES);
        tick_all(&mut ticks, &mut world, &[[2, 62, 0], [4, 62, 0]]);
        assert_eq!(world.block(2, 62, 0), LEAVES);
        assert!(world.block(4, 62, 0).is_air());
    }

    #[test]
    fn player_placed_leaves_never_decay() {
        let mut world = flat_world(60, 1);
        let mut ticks = ticks(&mut world);
        let placed = BlockState::new(18, 4);
        world.set_block(3, 70, 3, placed);
        tick_all(&mut ticks, &mut world, &[[3, 70, 3]]);
        assert_eq!(world.block(3, 70, 3), placed);
    }

    #[test]
    fn leaves_near_an_unloaded_column_are_kept() {
        let mut world = flat_world(60, 0);
        let mut ticks = ticks(&mut world);
        world.set_block(15, 70, 5, LEAVES);
        tick_all(&mut ticks, &mut world, &[[15, 70, 5]]);
        assert_eq!(world.block(15, 70, 5), LEAVES);
    }
}
