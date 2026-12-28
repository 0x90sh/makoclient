//! A* over the block shapes a mob walks on: slabs, stairs, fences, walls and full blocks.
//!
//! A node is a column cell plus the height of the floor in it (a half slab makes a floor at .5).
//! Moves go one cell sideways (or diagonally when both cells beside are open), up at most one
//! block (the mob jumps) and down at most three. A cell with a fence, a wall or a lone block in
//! the mob's way is closed. Nothing here allocates per node beyond the open set and the two maps.

use std::cmp::Ordering;
use std::collections::BinaryHeap;
use std::collections::hash_map::Entry;

use mako_physics_v774::collision::push_block_boxes;
use mako_physics_v774::{Aabb, BlockPhysicsTable};
use mako_world_v774::BlockRegistry;
use rustc_hash::FxHashMap;

use super::world::ServerWorld;

/// Most nodes one search opens; vanilla paths are limited the same way.
const MAX_NODES: usize = 700;
const MAX_STEP_UP: f64 = 1.0;
const MAX_DROP: f64 = 3.0;
/// Headroom a walking mob needs (a zombie is 1.95 tall).
const HEADROOM: f64 = 1.95;

pub struct Shapes<'a> {
    pub world: &'a mut ServerWorld,
    pub blocks: &'a BlockRegistry,
    pub table: &'a BlockPhysicsTable,
}

impl Shapes<'_> {
    fn boxes(&mut self, x: i32, y: i32, z: i32, out: &mut Vec<Aabb>) {
        if let Some(state) = self.world.block(x, y, z)
            && state != 0
        {
            push_block_boxes(self.table.get(self.blocks, state), x, y, z, out);
        }
    }

    /// The highest floor in column (x, z) at or below `from_y` + 1 that a mob can stand on, within
    /// the drop limit.
    fn floor(&mut self, x: i32, z: i32, from_y: i32, scratch: &mut Vec<Aabb>) -> Option<f64> {
        for cy in (from_y - MAX_DROP as i32 - 1..=from_y + 1).rev() {
            scratch.clear();
            self.boxes(x, cy, z, scratch);
            let Some(top) = scratch
                .iter()
                .filter(|b| b.max_y > f64::from(cy) && b.max_y <= f64::from(cy) + 1.5)
                .map(|b| b.max_y)
                .reduce(f64::max)
            else {
                continue;
            };
            if self.clear(x, z, top, scratch) {
                return Some(top);
            }
        }
        None
    }

    /// Whether a mob fits above `floor` in column (x, z).
    fn clear(&mut self, x: i32, z: i32, floor: f64, scratch: &mut Vec<Aabb>) -> bool {
        let lowest = floor.floor() as i32;
        let highest = (floor + HEADROOM).floor() as i32;
        for cy in lowest..=highest {
            scratch.clear();
            self.boxes(x, cy, z, scratch);
            if scratch
                .iter()
                .any(|b| b.max_y > floor + 1.0e-4 && b.min_y < floor + HEADROOM)
            {
                return false;
            }
        }
        true
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Open {
    score: f64,
    key: (i32, i32, i32),
}

impl Eq for Open {}

impl Ord for Open {
    fn cmp(&self, other: &Self) -> Ordering {
        other.score.total_cmp(&self.score)
    }
}

impl PartialOrd for Open {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// A reached cell: its floor, the cost to get there and where it was reached from.
#[derive(Clone, Copy)]
struct Node {
    floor: f64,
    cost: f64,
    came: (i32, i32, i32),
}

const SIDES: [(i32, i32); 8] = [
    (1, 0),
    (-1, 0),
    (0, 1),
    (0, -1),
    (1, 1),
    (1, -1),
    (-1, 1),
    (-1, -1),
];

/// Waypoints (cell centres, in walking order) from `start` to `goal`, or toward the closest cell
/// the search reached when the goal cannot be reached. Empty when already there.
pub fn find(shapes: &mut Shapes, start: [f64; 3], goal: [f64; 2]) -> Vec<[f64; 2]> {
    let mut scratch = Vec::with_capacity(4);
    let (sx, sz) = (start[0].floor() as i32, start[2].floor() as i32);
    let (gx, gz) = (goal[0].floor() as i32, goal[1].floor() as i32);
    if (sx, sz) == (gx, gz) {
        return Vec::new();
    }
    let level = |f: f64| (f * 2.0).round() as i32;
    let start_key = (sx, sz, level(start[1]));
    let mut nodes: FxHashMap<(i32, i32, i32), Node> = FxHashMap::default();
    nodes.insert(
        start_key,
        Node {
            floor: start[1],
            cost: 0.0,
            came: start_key,
        },
    );
    // A column is looked at from up to eight neighbours; the world does not change meanwhile.
    let mut floors: FxHashMap<(i32, i32, i32), Option<f64>> = FxHashMap::default();
    let heuristic = |x: i32, z: i32| f64::from(x - gx).hypot(f64::from(z - gz));
    let mut open = BinaryHeap::new();
    open.push(Open {
        score: heuristic(sx, sz),
        key: start_key,
    });
    let mut best = (heuristic(sx, sz), start_key);
    let mut opened = 0;
    let mut reached = None;
    while let Some(Open { key, .. }) = open.pop() {
        let (x, z, _) = key;
        if (x, z) == (gx, gz) {
            reached = Some(key);
            break;
        }
        opened += 1;
        if opened > MAX_NODES {
            break;
        }
        let Node {
            floor: here,
            cost: here_cost,
            ..
        } = nodes[&key];
        let mut side_open = [false; 4];
        for (index, (dx, dz)) in SIDES.iter().enumerate() {
            let (nx, nz) = (x + dx, z + dz);
            let from_y = here.floor() as i32;
            let found = *floors
                .entry((nx, nz, from_y))
                .or_insert_with(|| shapes.floor(nx, nz, from_y, &mut scratch));
            let Some(floor) = found else {
                continue;
            };
            if floor > here + MAX_STEP_UP + 1.0e-6 || floor < here - MAX_DROP {
                continue;
            }
            if index < 4 {
                side_open[index] = floor <= here + 0.6;
            } else {
                // A corner is cut only when both cells beside it are open and about level.
                let (a, b) = match index {
                    4 => (0, 2),
                    5 => (0, 3),
                    6 => (1, 2),
                    _ => (1, 3),
                };
                if !(side_open[a] && side_open[b]) || (floor - here).abs() > 0.6 {
                    continue;
                }
            }
            let next = (nx, nz, level(floor));
            let step = if index < 4 {
                1.0
            } else {
                std::f64::consts::SQRT_2
            };
            let climb = if floor > here + 0.6 { 0.5 } else { 0.0 };
            let new_cost = here_cost + step + climb;
            let node = Node {
                floor,
                cost: new_cost,
                came: key,
            };
            match nodes.entry(next) {
                Entry::Occupied(entry) if entry.get().cost <= new_cost => continue,
                Entry::Occupied(mut entry) => {
                    entry.insert(node);
                }
                Entry::Vacant(entry) => {
                    entry.insert(node);
                }
            }
            let h = heuristic(nx, nz);
            if h < best.0 {
                best = (h, next);
            }
            open.push(Open {
                score: new_cost + h,
                key: next,
            });
        }
    }
    let end = reached.unwrap_or(best.1);
    let mut path = Vec::new();
    let mut at = end;
    while at != start_key {
        path.push([f64::from(at.0) + 0.5, f64::from(at.1) + 0.5]);
        let Some(node) = nodes.get(&at) else {
            break;
        };
        at = node.came;
    }
    path.reverse();
    // The last waypoint of a complete path is the goal itself, not its cell's middle.
    if reached.is_some()
        && let Some(last) = path.last_mut()
    {
        *last = goal;
    }
    path
}
