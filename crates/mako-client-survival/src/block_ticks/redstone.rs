use std::collections::VecDeque;

use mako_physics::{Aabb, Kind, is_opaque_cube, kind};
use mako_world::{BlockState, EntityKind, World};
use rustc_hash::{FxHashMap, FxHashSet};

use super::{BlockTicks, Pos, Sound, state_at};

pub(super) const DIRS: [Pos; 6] = [
    [0, -1, 0],
    [0, 1, 0],
    [0, 0, -1],
    [0, 0, 1],
    [-1, 0, 0],
    [1, 0, 0],
];
pub(super) const DOWN: usize = 0;
pub(super) const UP: usize = 1;
const HORIZONTAL: [usize; 4] = [3, 4, 2, 5];
const SIDES: [usize; 4] = [2, 3, 4, 5];

pub(super) const WIRE: u16 = 55;
const TORCH_OFF: u16 = 75;
const TORCH_ON: u16 = 76;
const REPEATER_OFF: u16 = 93;
const REPEATER_ON: u16 = 94;
const COMPARATOR_OFF: u16 = 149;
const COMPARATOR_ON: u16 = 150;
const LEVER: u16 = 69;
const STONE_BUTTON: u16 = 77;
const WOODEN_BUTTON: u16 = 143;
const STONE_PLATE: u16 = 70;
const WOODEN_PLATE: u16 = 72;
const LIGHT_PLATE: u16 = 147;
const HEAVY_PLATE: u16 = 148;
pub(super) const REDSTONE_BLOCK: u16 = 152;
const LAMP_OFF: u16 = 123;
const LAMP_ON: u16 = 124;
const GLOWSTONE: u16 = 89;
const HOPPER: u16 = 154;
const TNT: u16 = 46;
const COMMAND_BLOCK: u16 = 137;
/// Set while a command block has power, so that it runs once for each time the power comes.
const TRIGGERED: u8 = 1;
pub(super) const PISTON: u16 = 33;
pub(super) const STICKY_PISTON: u16 = 29;
pub(super) const PISTON_HEAD: u16 = 34;
const WIRE_JOINS: &[u16] = &[
    27, 28, 69, 70, 72, 75, 76, 77, 131, 143, 146, 147, 148, 149, 150, 151, 152, 178,
];
const TORCH_STANDS_ON: &[u16] = &[20, 95, 85, 113, 139, 188, 189, 190, 191, 192];
const FENCES: &[u16] = &[85, 113, 188, 189, 190, 191, 192];
const FLUSH_BUDGET: usize = 20_000;
const BURNOUT_WINDOW: u64 = 60;
const BURNOUT_TOGGLES: usize = 8;
const BURNOUT_RETRY: u64 = 160;

#[derive(Default)]
pub(super) struct Redstone {
    outputs: FxHashMap<Pos, u8>,
    turned_off: FxHashMap<Pos, Vec<u64>>,
    pending: VecDeque<Pos>,
    queued: FxHashSet<Pos>,
    pub(super) pistons: Vec<Pos>,
    player: Option<Aabb>,
    bodies: Vec<(Aabb, bool)>,
    trapdoors: FxHashSet<Pos>,
}

pub(super) fn step(at: Pos, dir: usize) -> Pos {
    let d = DIRS[dir];
    [at[0] + d[0], at[1] + d[1], at[2] + d[2]]
}

pub(super) fn block(world: &World, at: Pos) -> BlockState {
    state_at(world, at).unwrap_or(BlockState::AIR)
}

pub(super) fn is_redstone(id: u16) -> bool {
    matches!(
        id,
        WIRE | TORCH_OFF
            | TORCH_ON
            | REPEATER_OFF
            | REPEATER_ON
            | COMPARATOR_OFF
            | COMPARATOR_ON
            | LEVER
            | STONE_BUTTON
            | WOODEN_BUTTON
            | STONE_PLATE
            | WOODEN_PLATE
            | LIGHT_PLATE
            | HEAVY_PLATE
            | LAMP_OFF
            | LAMP_ON
            | PISTON
            | STICKY_PISTON
            | PISTON_HEAD
            | TNT
            | COMMAND_BLOCK
    ) || is_door(id)
        || is_trapdoor(id)
        || is_gate(id)
}

pub(super) fn ticks(id: u16) -> bool {
    matches!(
        id,
        TORCH_OFF
            | TORCH_ON
            | REPEATER_OFF
            | REPEATER_ON
            | COMPARATOR_OFF
            | COMPARATOR_ON
            | STONE_BUTTON
            | WOODEN_BUTTON
            | STONE_PLATE
            | WOODEN_PLATE
            | LIGHT_PLATE
            | HEAVY_PLATE
            | LAMP_ON
            | COMMAND_BLOCK
    )
}

fn is_door(id: u16) -> bool {
    matches!(id, 64 | 71 | 193..=197)
}

fn is_trapdoor(id: u16) -> bool {
    matches!(id, 96 | 167)
}

fn is_gate(id: u16) -> bool {
    matches!(id, 107 | 183..=187)
}

fn is_plate(id: u16) -> bool {
    matches!(id, STONE_PLATE | WOODEN_PLATE | LIGHT_PLATE | HEAVY_PLATE)
}

fn conductor(id: u16) -> bool {
    id != REDSTONE_BLOCK && is_opaque_cube(id)
}

pub(super) fn solid_top(state: BlockState) -> bool {
    let id = state.id();
    is_opaque_cube(id)
        || (kind(id) == Kind::Slab && state.meta() & 8 != 0)
        || (kind(id) == Kind::Stairs && state.meta() & 4 != 0)
        || id == HOPPER
}

fn back(state: BlockState) -> usize {
    HORIZONTAL[usize::from(state.meta() & 3)]
}

fn front(state: BlockState) -> usize {
    back(state) ^ 1
}

fn torch_attached(meta: u8) -> Option<usize> {
    match meta {
        1 => Some(4),
        2 => Some(5),
        3 => Some(2),
        4 => Some(3),
        5 => Some(DOWN),
        _ => None,
    }
}

fn switch_attached(state: BlockState) -> Option<usize> {
    let lever = state.id() == LEVER;
    match state.meta() & 7 {
        0 => Some(UP),
        1 => Some(4),
        2 => Some(5),
        3 => Some(2),
        4 => Some(3),
        5 => Some(DOWN),
        6 if lever => Some(DOWN),
        7 if lever => Some(UP),
        _ => None,
    }
}

fn plate_output(state: BlockState) -> u8 {
    match state.id() {
        STONE_PLATE | WOODEN_PLATE if state.meta() & 1 != 0 => 15,
        LIGHT_PLATE | HEAVY_PLATE => state.meta() & 15,
        _ => 0,
    }
}

fn repeater_delay(state: BlockState) -> u64 {
    (u64::from(state.meta() >> 2) + 1) * 2
}

fn wire_joins(state: BlockState, dir: usize) -> bool {
    match state.id() {
        WIRE => true,
        REPEATER_OFF | REPEATER_ON => back(state) >> 1 == dir >> 1,
        id => WIRE_JOINS.contains(&id),
    }
}

fn wire_connects(world: &World, at: Pos, dir: usize) -> bool {
    let near = step(at, dir);
    let state = block(world, near);
    if wire_joins(state, dir) {
        return true;
    }
    let solid = is_opaque_cube(state.id());
    (!solid && block(world, step(near, DOWN)).id() == WIRE)
        || (solid
            && !is_opaque_cube(block(world, step(at, UP)).id())
            && block(world, step(near, UP)).id() == WIRE)
}

fn wire_points(world: &World, at: Pos, dir: usize) -> bool {
    match dir {
        DOWN => true,
        UP => false,
        _ => {
            let links = SIDES.map(|side| wire_connects(world, at, side));
            let side = |d: usize| links[d - 2];
            match links.iter().filter(|&&l| l).count() {
                0 => true,
                1 => side(dir) || side(dir ^ 1),
                _ => side(dir),
            }
        }
    }
}

impl Redstone {
    fn comparator_output(&self, at: Pos, state: BlockState) -> u8 {
        self.outputs
            .get(&at)
            .copied()
            .unwrap_or(if state.id() == COMPARATOR_ON { 15 } else { 0 })
    }

    fn weak(&self, world: &World, from: Pos, state: BlockState, dir: usize) -> u8 {
        let meta = state.meta();
        match state.id() {
            WIRE if wire_points(world, from, dir) => meta & 15,
            TORCH_ON if torch_attached(meta) != Some(dir) => 15,
            LEVER | STONE_BUTTON | WOODEN_BUTTON if meta & 8 != 0 => 15,
            id if is_plate(id) => plate_output(state),
            REPEATER_ON if dir == front(state) => 15,
            COMPARATOR_OFF | COMPARATOR_ON if dir == front(state) => {
                self.comparator_output(from, state)
            }
            REDSTONE_BLOCK => 15,
            _ => 0,
        }
    }

    fn strong(&self, state: BlockState, dir: usize, from: Pos) -> u8 {
        let meta = state.meta();
        match state.id() {
            TORCH_ON if dir == UP => 15,
            LEVER | STONE_BUTTON | WOODEN_BUTTON
                if meta & 8 != 0 && switch_attached(state) == Some(dir) =>
            {
                15
            }
            id if is_plate(id) && dir == DOWN => plate_output(state),
            REPEATER_ON if dir == front(state) => 15,
            COMPARATOR_OFF | COMPARATOR_ON if dir == front(state) => {
                self.comparator_output(from, state)
            }
            _ => 0,
        }
    }

    fn cube_power(&self, world: &World, cube: Pos, with_dust: bool) -> u8 {
        let mut best = 0;
        for dir in 0..6 {
            let near = step(cube, dir);
            let state = block(world, near);
            let power = if state.id() == WIRE {
                if with_dust && wire_points(world, near, dir ^ 1) {
                    state.meta() & 15
                } else {
                    0
                }
            } else {
                self.strong(state, dir ^ 1, near)
            };
            best = best.max(power);
        }
        best
    }

    fn input(&self, world: &World, at: Pos, dir: usize, for_dust: bool) -> u8 {
        let near = step(at, dir);
        let state = block(world, near);
        if state.id() == WIRE {
            if for_dust {
                0
            } else {
                self.weak(world, near, state, dir ^ 1)
            }
        } else if conductor(state.id()) {
            self.cube_power(world, near, !for_dust)
        } else {
            self.weak(world, near, state, dir ^ 1)
        }
    }

    fn powered_except(&self, world: &World, at: Pos, skip: Option<usize>) -> bool {
        (0..6).any(|dir| Some(dir) != skip && self.input(world, at, dir, false) > 0)
    }

    fn powered(&self, world: &World, at: Pos) -> bool {
        self.powered_except(world, at, None)
    }

    fn dust_level(&self, world: &World, at: Pos) -> u8 {
        let mut level = (0..6)
            .map(|dir| self.input(world, at, dir, true))
            .max()
            .unwrap_or(0);
        let covered = is_opaque_cube(block(world, step(at, UP)).id());
        for dir in SIDES {
            let near = step(at, dir);
            let state = block(world, near);
            let neighbour = if state.id() == WIRE {
                state.meta() & 15
            } else if !is_opaque_cube(state.id()) {
                let below = block(world, step(near, DOWN));
                if below.id() == WIRE {
                    below.meta() & 15
                } else {
                    0
                }
            } else if !covered {
                let above = block(world, step(near, UP));
                if above.id() == WIRE {
                    above.meta() & 15
                } else {
                    0
                }
            } else {
                0
            };
            level = level.max(neighbour.saturating_sub(1));
        }
        level
    }

    fn torch_should_be_off(&self, world: &World, at: Pos, state: BlockState) -> bool {
        torch_attached(state.meta()).is_some_and(|dir| {
            let support = step(at, dir);
            conductor(block(world, support).id()) && self.cube_power(world, support, true) > 0
        })
    }

    fn locked(&self, world: &World, at: Pos, state: BlockState) -> bool {
        let axis = back(state) >> 1;
        SIDES.into_iter().filter(|dir| dir >> 1 != axis).any(|dir| {
            let near = step(at, dir);
            let side = block(world, near);
            matches!(side.id(), REPEATER_ON | COMPARATOR_ON) && front(side) == dir ^ 1
        })
    }

    fn side_input(&self, world: &World, at: Pos, dir: usize) -> u8 {
        let near = step(at, dir);
        let state = block(world, near);
        match state.id() {
            WIRE => state.meta() & 15,
            REPEATER_ON | COMPARATOR_OFF | COMPARATOR_ON if front(state) == dir ^ 1 => {
                self.weak(world, near, state, dir ^ 1)
            }
            _ => 0,
        }
    }

    fn comparator_target(&self, world: &World, at: Pos, state: BlockState) -> u8 {
        let rear = self.input(world, at, back(state), false);
        let axis = back(state) >> 1;
        let side = SIDES
            .into_iter()
            .filter(|dir| dir >> 1 != axis)
            .map(|dir| self.side_input(world, at, dir))
            .max()
            .unwrap_or(0);
        if state.meta() & 4 != 0 {
            rear.saturating_sub(side)
        } else if side > rear {
            0
        } else {
            rear
        }
    }

    pub(super) fn piston_wants(&self, world: &World, at: Pos, facing: usize) -> bool {
        let above = step(at, UP);
        self.powered_except(world, at, Some(facing))
            || (1..6).any(|dir| self.input(world, above, dir, false) > 0)
    }

    fn burnt_out(&mut self, at: Pos, now: u64) -> bool {
        let Some(times) = self.turned_off.get_mut(&at) else {
            return false;
        };
        times.retain(|&t| t + BURNOUT_WINDOW > now);
        if times.is_empty() {
            self.turned_off.remove(&at);
            return false;
        }
        times.len() >= BURNOUT_TOGGLES
    }

    fn plate_target(&self, at: Pos, id: u16) -> u8 {
        let zone = Aabb {
            min_x: f64::from(at[0]) + 0.125,
            min_y: f64::from(at[1]),
            min_z: f64::from(at[2]) + 0.125,
            max_x: f64::from(at[0]) + 0.875,
            max_y: f64::from(at[1]) + 0.25,
            max_z: f64::from(at[2]) + 0.875,
        };
        let count = self
            .bodies
            .iter()
            .filter(|(body, living)| (id != STONE_PLATE || *living) && overlaps(body, &zone))
            .count();
        let count = u8::try_from(count).unwrap_or(u8::MAX);
        match id {
            STONE_PLATE | WOODEN_PLATE => u8::from(count > 0),
            LIGHT_PLATE => count.min(15),
            _ => count.div_ceil(10).min(15),
        }
    }
}

fn overlaps(a: &Aabb, b: &Aabb) -> bool {
    a.max_x > b.min_x
        && a.min_x < b.max_x
        && a.max_y > b.min_y
        && a.min_y < b.max_y
        && a.max_z > b.min_z
        && a.min_z < b.max_z
}

fn centre(at: Pos) -> [f64; 3] {
    [
        f64::from(at[0]) + 0.5,
        f64::from(at[1]) + 0.5,
        f64::from(at[2]) + 0.5,
    ]
}

impl BlockTicks {
    pub fn set_player_box(&mut self, bb: Option<Aabb>) {
        self.redstone.player = bb;
    }

    pub fn use_block(&mut self, world: &mut World, at: Pos) -> bool {
        let Some(state) = state_at(world, at) else {
            return false;
        };
        if state.id() != LEVER {
            return false;
        }
        let on = state.meta() & 8 == 0;
        self.put(world, at, BlockState::new(LEVER, state.meta() ^ 8));
        self.sound("random.click", centre(at), 0.3, if on { 0.6 } else { 0.5 });
        self.redstone_around(at);
        self.redstone_flush(world);
        true
    }

    pub(super) fn sound(&mut self, name: &'static str, at: [f64; 3], volume: f32, pitch: f32) {
        self.out.sounds.push(Sound {
            name,
            at,
            volume,
            pitch,
        });
    }

    pub(super) fn redstone_around(&mut self, at: Pos) {
        for dx in -2i32..=2 {
            for dy in -2i32..=2 {
                for dz in -2i32..=2 {
                    if dx.abs() + dy.abs() + dz.abs() > 2 {
                        continue;
                    }
                    let near = [at[0] + dx, at[1] + dy, at[2] + dz];
                    if self.redstone.queued.insert(near) {
                        self.redstone.pending.push_back(near);
                    }
                }
            }
        }
    }

    pub(super) fn redstone_flush(&mut self, world: &mut World) {
        let mut budget = FLUSH_BUDGET;
        loop {
            while let Some(at) = self.redstone.pending.pop_front() {
                self.redstone.queued.remove(&at);
                if budget == 0 {
                    continue;
                }
                budget -= 1;
                self.redstone_update(world, at);
            }
            if self.redstone.pistons.is_empty() || budget == 0 {
                break;
            }
            self.piston_events(world);
        }
        self.redstone.pending.clear();
        self.redstone.queued.clear();
    }

    fn supported(&self, world: &World, at: Pos, state: BlockState) -> bool {
        let below = block(world, step(at, DOWN));
        match state.id() {
            WIRE => solid_top(below) || below.id() == GLOWSTONE,
            REPEATER_OFF | REPEATER_ON | COMPARATOR_OFF | COMPARATOR_ON => solid_top(below),
            id if is_plate(id) => solid_top(below) || FENCES.contains(&below.id()),
            TORCH_OFF | TORCH_ON => match torch_attached(state.meta()) {
                Some(DOWN) => solid_top(below) || TORCH_STANDS_ON.contains(&below.id()),
                Some(dir) => is_opaque_cube(block(world, step(at, dir)).id()),
                None => true,
            },
            LEVER | STONE_BUTTON | WOODEN_BUTTON => switch_attached(state)
                .is_none_or(|dir| is_opaque_cube(block(world, step(at, dir)).id())),
            _ => true,
        }
    }

    fn redstone_update(&mut self, world: &mut World, at: Pos) {
        let Some(state) = state_at(world, at) else {
            return;
        };
        let id = state.id();
        if !is_redstone(id) {
            return;
        }
        if !self.supported(world, at, state) {
            self.replace(world, at, state, BlockState::AIR);
            self.redstone_around(at);
            return;
        }
        let meta = state.meta();
        match id {
            WIRE => {
                let level = self.redstone.dust_level(world, at);
                if level != meta & 15 {
                    self.put(world, at, BlockState::new(WIRE, level));
                    self.redstone_around(at);
                }
            }
            TORCH_OFF | TORCH_ON => {
                if (id == TORCH_ON) == self.redstone.torch_should_be_off(world, at, state) {
                    self.schedule(at, 2);
                }
            }
            REPEATER_OFF | REPEATER_ON => {
                let r = &self.redstone;
                if !r.locked(world, at, state)
                    && (r.input(world, at, back(state), false) > 0) != (id == REPEATER_ON)
                {
                    self.schedule(at, repeater_delay(state));
                }
            }
            COMPARATOR_OFF | COMPARATOR_ON => {
                let r = &self.redstone;
                if r.comparator_target(world, at, state) != r.comparator_output(at, state) {
                    self.schedule(at, 2);
                }
            }
            TNT => {
                if self.redstone.powered(world, at) {
                    self.light_tnt(world, at);
                    self.redstone_around(at);
                }
            }
            COMMAND_BLOCK => {
                let powered = self.redstone.powered(world, at);
                if powered != (meta & TRIGGERED != 0) {
                    self.put(world, at, BlockState::new(id, meta ^ TRIGGERED));
                    if powered {
                        self.schedule(at, 1);
                    }
                }
            }
            LAMP_OFF => {
                if self.redstone.powered(world, at) {
                    self.put(world, at, BlockState::new(LAMP_ON, 0));
                }
            }
            LAMP_ON => {
                if !self.redstone.powered(world, at) {
                    self.schedule(at, 4);
                }
            }
            STONE_BUTTON | WOODEN_BUTTON if meta & 8 != 0 => {
                self.schedule(at, if id == WOODEN_BUTTON { 30 } else { 20 });
            }
            id if is_plate(id) && plate_output(state) > 0 => {
                self.schedule(at, plate_interval(id));
            }
            id if is_door(id) => self.door_update(world, at, state),
            id if is_trapdoor(id) => {
                let powered = self.redstone.powered(world, at);
                let known = if powered {
                    !self.redstone.trapdoors.insert(at)
                } else {
                    !self.redstone.trapdoors.remove(&at)
                };
                if !known && (meta & 4 != 0) != powered {
                    self.put(world, at, BlockState::new(id, meta ^ 4));
                    self.door_sound(at, powered);
                }
            }
            id if is_gate(id) => {
                let powered = self.redstone.powered(world, at);
                if (meta & 8 != 0) != powered {
                    let mut next = meta ^ 8;
                    if (next & 4 != 0) != powered {
                        next ^= 4;
                        self.door_sound(at, powered);
                    }
                    self.put(world, at, BlockState::new(id, next));
                }
            }
            PISTON | STICKY_PISTON => {
                if meta & 8 != 0 {
                    let head = block(world, step(at, usize::from(meta & 7).min(5)));
                    if head.id() != PISTON_HEAD || head.meta() & 7 != meta & 7 {
                        self.put(world, at, BlockState::new(id, meta & 7));
                        return;
                    }
                }
                let facing = usize::from(meta & 7);
                if facing < 6
                    && self.redstone.piston_wants(world, at, facing) != (meta & 8 != 0)
                    && !self.redstone.pistons.contains(&at)
                {
                    self.redstone.pistons.push(at);
                }
            }
            PISTON_HEAD => {
                let facing = usize::from(meta & 7);
                let base = if facing < 6 {
                    block(world, step(at, facing ^ 1))
                } else {
                    BlockState::AIR
                };
                let sticky = meta & 8 != 0;
                let expected = if sticky { STICKY_PISTON } else { PISTON };
                if base.id() != expected || base.meta() != (meta & 7) | 8 {
                    self.put(world, at, BlockState::AIR);
                }
            }
            _ => {}
        }
    }

    fn door_update(&mut self, world: &mut World, at: Pos, state: BlockState) {
        let id = state.id();
        let (low, high) = if state.meta() & 8 != 0 {
            (step(at, DOWN), at)
        } else {
            (at, step(at, UP))
        };
        let lower = block(world, low);
        let upper = block(world, high);
        if lower.id() != id || upper.id() != id || lower.meta() & 8 != 0 || upper.meta() & 8 == 0 {
            return;
        }
        let powered = self.redstone.powered(world, low) || self.redstone.powered(world, high);
        if (upper.meta() & 2 != 0) == powered {
            return;
        }
        self.put(world, high, BlockState::new(id, upper.meta() ^ 2));
        if (lower.meta() & 4 != 0) != powered {
            self.put(world, low, BlockState::new(id, lower.meta() ^ 4));
            self.door_sound(low, powered);
        }
    }

    fn door_sound(&mut self, at: Pos, open: bool) {
        let pitch = self.rng.unit() as f32 * 0.1 + 0.9;
        let name = if open {
            "random.door_open"
        } else {
            "random.door_close"
        };
        self.sound(name, centre(at), 1.0, pitch);
    }

    pub(super) fn redstone_tick(&mut self, world: &mut World, at: Pos, state: BlockState) {
        let id = state.id();
        let meta = state.meta();
        match id {
            TORCH_OFF | TORCH_ON => {
                let off = self.redstone.torch_should_be_off(world, at, state);
                if id == TORCH_ON && off {
                    self.redstone
                        .turned_off
                        .entry(at)
                        .or_default()
                        .push(self.now);
                    self.put(world, at, BlockState::new(TORCH_OFF, meta));
                    self.redstone_around(at);
                    if self.redstone.burnt_out(at, self.now) {
                        let pitch = 2.6 + (self.rng.unit() - self.rng.unit()) as f32 * 0.8;
                        self.sound("random.fizz", centre(at), 0.5, pitch);
                        self.schedule(at, BURNOUT_RETRY);
                    }
                } else if id == TORCH_OFF && !off {
                    if self.redstone.burnt_out(at, self.now) {
                        self.schedule(at, BURNOUT_RETRY);
                    } else {
                        self.put(world, at, BlockState::new(TORCH_ON, meta));
                        self.redstone_around(at);
                    }
                }
            }
            REPEATER_OFF | REPEATER_ON => {
                if self.redstone.locked(world, at, state) {
                    return;
                }
                let want = self.redstone.input(world, at, back(state), false) > 0;
                if id == REPEATER_ON && !want {
                    self.put(world, at, BlockState::new(REPEATER_OFF, meta));
                    self.redstone_around(at);
                } else if id == REPEATER_OFF {
                    self.put(world, at, BlockState::new(REPEATER_ON, meta));
                    self.redstone_around(at);
                    if !want {
                        self.schedule(at, repeater_delay(state));
                    }
                }
            }
            COMPARATOR_OFF | COMPARATOR_ON => {
                let out = self.redstone.comparator_target(world, at, state);
                let before = self.redstone.comparator_output(at, state);
                self.redstone.outputs.insert(at, out);
                let next = if out > 0 {
                    BlockState::new(COMPARATOR_ON, meta | 8)
                } else {
                    BlockState::new(COMPARATOR_OFF, meta & 7)
                };
                if next != state {
                    self.put(world, at, next);
                }
                if out != before || next != state {
                    self.redstone_around(at);
                }
            }
            COMMAND_BLOCK => self.out.commands.push(at),
            LAMP_ON => {
                if !self.redstone.powered(world, at) {
                    self.put(world, at, BlockState::new(LAMP_OFF, 0));
                }
            }
            STONE_BUTTON | WOODEN_BUTTON if meta & 8 != 0 => {
                self.put(world, at, BlockState::new(id, meta & 7));
                self.sound("random.click", centre(at), 0.3, 0.5);
                self.redstone_around(at);
                if let Some(dir) = switch_attached(state) {
                    self.redstone_around(step(at, dir));
                }
            }
            id if is_plate(id) => self.set_plate(world, at, state),
            _ => {}
        }
    }

    fn set_plate(&mut self, world: &mut World, at: Pos, state: BlockState) {
        let id = state.id();
        let power = self.redstone.plate_target(at, id);
        let old = plate_output(state);
        let was = old > 0;
        if power != old {
            let meta = match id {
                STONE_PLATE | WOODEN_PLATE => u8::from(power > 0),
                _ => power,
            };
            self.put(world, at, BlockState::new(id, meta));
            self.redstone_around(at);
            self.redstone_around(step(at, DOWN));
            if (power > 0) != was {
                let pitch = match (id, power > 0) {
                    (STONE_PLATE | WOODEN_PLATE, true) => 0.6,
                    (STONE_PLATE | WOODEN_PLATE, false) => 0.5,
                    (_, true) => 0.9,
                    (_, false) => 0.75,
                };
                self.sound("random.click", centre(at), 0.3, pitch);
            }
        }
        if power > 0 {
            self.schedule(at, plate_interval(id));
        }
    }

    pub(super) fn press_plates(&mut self, world: &mut World) {
        let mut bodies = std::mem::take(&mut self.redstone.bodies);
        bodies.clear();
        if let Some(bb) = self.redstone.player {
            bodies.push((bb, true));
        }
        for (_, entity) in world.entities.iter() {
            let Some(size) = entity.target_size() else {
                continue;
            };
            let (x, y, z) = entity.pos.to_blocks();
            let half = f64::from(size.width) / 2.0;
            let living = matches!(
                entity.kind,
                EntityKind::Player { .. } | EntityKind::Mob { .. }
            );
            bodies.push((
                Aabb {
                    min_x: x - half,
                    min_y: y,
                    min_z: z - half,
                    max_x: x + half,
                    max_y: y + f64::from(size.height),
                    max_z: z + half,
                },
                living,
            ));
        }
        let mut plates = Vec::new();
        for (bb, _) in &bodies {
            let y = mako_physics::floor_double(bb.min_y);
            for x in mako_physics::floor_double(bb.min_x)..=mako_physics::floor_double(bb.max_x) {
                for z in mako_physics::floor_double(bb.min_z)..=mako_physics::floor_double(bb.max_z)
                {
                    let at = [x, y, z];
                    if let Some(state) = state_at(world, at)
                        && is_plate(state.id())
                        && plate_output(state) == 0
                        && !plates.contains(&at)
                    {
                        plates.push(at);
                    }
                }
            }
        }
        self.redstone.bodies = bodies;
        for at in plates {
            let state = block(world, at);
            self.set_plate(world, at, state);
        }
    }
}

fn plate_interval(id: u16) -> u64 {
    if matches!(id, LIGHT_PLATE | HEAVY_PLATE) {
        10
    } else {
        20
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{STONE, flat_world, run, ticks};
    use super::*;

    const Y: i32 = 61;

    fn b(id: u16, meta: u8) -> BlockState {
        BlockState::new(id, meta)
    }

    fn set(world: &mut World, at: Pos, state: BlockState) {
        world.set_block(at[0], at[1], at[2], state);
    }

    fn get(world: &World, at: Pos) -> BlockState {
        world.block(at[0], at[1], at[2])
    }

    fn level(world: &World, at: Pos) -> u8 {
        let state = get(world, at);
        assert_eq!(state.id(), WIRE, "no dust at {at:?}");
        state.meta()
    }

    fn lit(world: &World, at: Pos) -> bool {
        get(world, at).id() == LAMP_ON
    }

    fn setup() -> (World, BlockTicks) {
        let mut world = flat_world(60, 1);
        let ticks = ticks(&mut world);
        (world, ticks)
    }

    #[test]
    fn dust_loses_one_level_per_block_and_turns_off_with_its_source() {
        let (mut world, mut ticks) = setup();
        set(&mut world, [-15, Y, 0], b(LEVER, 5 | 8));
        for x in -14..=2 {
            set(&mut world, [x, Y, 0], b(WIRE, 0));
        }
        run(&mut ticks, &mut world, 2);
        assert_eq!(level(&world, [-14, Y, 0]), 15);
        assert_eq!(level(&world, [-7, Y, 0]), 8);
        assert_eq!(level(&world, [0, Y, 0]), 1);
        assert_eq!(level(&world, [1, Y, 0]), 0);
        set(&mut world, [-15, Y, 0], b(LEVER, 5));
        run(&mut ticks, &mut world, 2);
        assert!((-14..=2).all(|x| level(&world, [x, Y, 0]) == 0));
    }

    #[test]
    fn dust_climbs_onto_blocks_and_steps_down_but_a_cover_cuts_the_climb() {
        let (mut world, mut ticks) = setup();
        set(&mut world, [0, Y, 0], b(REDSTONE_BLOCK, 0));
        set(&mut world, [1, Y, 0], b(WIRE, 0));
        set(&mut world, [2, Y, 0], STONE);
        set(&mut world, [2, Y + 1, 0], b(WIRE, 0));
        set(&mut world, [3, Y + 1, 0], STONE);
        set(&mut world, [3, Y + 2, 0], b(WIRE, 0));
        set(&mut world, [4, Y, 0], STONE);
        set(&mut world, [4, Y + 1, 0], b(WIRE, 0));
        run(&mut ticks, &mut world, 2);
        assert_eq!(level(&world, [1, Y, 0]), 15);
        assert_eq!(level(&world, [2, Y + 1, 0]), 14);
        assert_eq!(level(&world, [3, Y + 2, 0]), 13);
        assert_eq!(level(&world, [4, Y + 1, 0]), 12);
        set(&mut world, [2, Y + 2, 0], STONE);
        run(&mut ticks, &mut world, 2);
        assert_eq!(level(&world, [2, Y + 1, 0]), 14);
        assert_eq!(level(&world, [3, Y + 2, 0]), 0);
    }

    #[test]
    fn a_line_powers_what_it_points_at_but_not_what_it_passes() {
        let (mut world, mut ticks) = setup();
        set(&mut world, [0, Y, 0], b(LEVER, 5 | 8));
        for x in 1..=3 {
            set(&mut world, [x, Y, 0], b(WIRE, 0));
        }
        set(&mut world, [4, Y, 0], b(LAMP_OFF, 0));
        set(&mut world, [2, Y, 1], b(LAMP_OFF, 0));
        run(&mut ticks, &mut world, 2);
        assert!(lit(&world, [4, Y, 0]));
        assert!(!lit(&world, [2, Y, 1]));
    }

    #[test]
    fn strong_power_feeds_dust_but_weak_power_only_feeds_mechanisms() {
        let (mut world, mut ticks) = setup();
        set(&mut world, [1, Y, 0], STONE);
        set(&mut world, [0, Y, 0], b(LEVER, 2 | 8));
        set(&mut world, [2, Y, 0], b(WIRE, 0));
        set(&mut world, [2, Y, 5], b(LEVER, 5 | 8));
        set(&mut world, [3, Y, 5], b(WIRE, 0));
        set(&mut world, [4, Y, 5], b(WIRE, 0));
        set(&mut world, [5, Y, 5], STONE);
        set(&mut world, [6, Y, 5], b(WIRE, 0));
        set(&mut world, [5, Y, 6], b(LAMP_OFF, 0));
        run(&mut ticks, &mut world, 2);
        assert_eq!(level(&world, [2, Y, 0]), 15);
        assert_eq!(level(&world, [6, Y, 5]), 0);
        assert!(lit(&world, [5, Y, 6]));
    }

    #[test]
    fn a_torch_turns_off_two_ticks_after_its_block_is_powered() {
        let (mut world, mut ticks) = setup();
        set(&mut world, [0, Y, 0], STONE);
        set(&mut world, [1, Y, 0], b(TORCH_ON, 1));
        set(&mut world, [2, Y, 0], b(WIRE, 0));
        set(&mut world, [0, Y + 1, 0], b(TORCH_ON, 5));
        set(&mut world, [0, Y + 2, 0], STONE);
        set(&mut world, [0, Y + 3, 0], b(WIRE, 0));
        run(&mut ticks, &mut world, 2);
        assert_eq!(level(&world, [2, Y, 0]), 15);
        assert_eq!(level(&world, [0, Y + 3, 0]), 15);
        set(&mut world, [-1, Y, 0], b(LEVER, 2 | 8));
        run(&mut ticks, &mut world, 2);
        assert_eq!(get(&world, [1, Y, 0]).id(), TORCH_ON);
        run(&mut ticks, &mut world, 1);
        assert_eq!(get(&world, [1, Y, 0]), b(TORCH_OFF, 1));
        assert_eq!(level(&world, [2, Y, 0]), 0);
        assert_eq!(get(&world, [0, Y + 1, 0]), b(TORCH_OFF, 5));
        assert_eq!(level(&world, [0, Y + 3, 0]), 0);
    }

    #[test]
    fn a_fast_torch_loop_burns_out_and_relights_later() {
        let (mut world, mut ticks) = setup();
        set(&mut world, [0, Y, 0], STONE);
        set(&mut world, [1, Y, 0], b(TORCH_ON, 1));
        set(&mut world, [1, Y + 1, 0], STONE);
        set(&mut world, [0, Y + 1, 0], b(WIRE, 0));
        let mut offs = Vec::new();
        let mut was = true;
        for tick in 0..400 {
            run(&mut ticks, &mut world, 1);
            let on = get(&world, [1, Y, 0]).id() == TORCH_ON;
            if was && !on {
                offs.push(tick);
            }
            was = on;
            for window in offs.windows(9) {
                assert!(window[8] - window[0] >= 60, "{offs:?}");
            }
        }
        assert!(ticks.out.sounds.iter().any(|s| s.name == "random.fizz"));
        let gap = offs.windows(2).map(|w| w[1] - w[0]).max().unwrap_or(0);
        assert!(gap >= 60, "{offs:?}");
        assert!(offs.len() > 9, "{offs:?}");
    }

    #[test]
    fn repeaters_wait_one_to_four_redstone_ticks() {
        for delay in 1..=4u8 {
            let (mut world, mut ticks) = setup();
            set(
                &mut world,
                [1, Y, 0],
                b(REPEATER_OFF, 1 | ((delay - 1) << 2)),
            );
            set(&mut world, [2, Y, 0], b(LAMP_OFF, 0));
            run(&mut ticks, &mut world, 3);
            set(&mut world, [0, Y, 0], b(LEVER, 5 | 8));
            run(&mut ticks, &mut world, u32::from(delay) * 2);
            assert!(!lit(&world, [2, Y, 0]), "delay {delay}");
            run(&mut ticks, &mut world, 1);
            assert!(lit(&world, [2, Y, 0]), "delay {delay}");
            assert_eq!(get(&world, [1, Y, 0]).id(), REPEATER_ON);
        }
    }

    #[test]
    fn a_repeater_delays_both_edges_of_a_pulse() {
        let (mut world, mut ticks) = setup();
        set(&mut world, [1, Y, 0], b(REPEATER_OFF, 1 | (3 << 2)));
        set(&mut world, [2, Y, 0], b(WIRE, 0));
        set(&mut world, [-1, Y, 0], b(WIRE, 0));
        set(&mut world, [0, Y, 0], b(STONE_BUTTON, 5));
        run(&mut ticks, &mut world, 2);
        set(&mut world, [0, Y, 0], b(STONE_BUTTON, 5 | 8));
        run(&mut ticks, &mut world, 8);
        assert_eq!(level(&world, [2, Y, 0]), 0);
        run(&mut ticks, &mut world, 1);
        assert_eq!(level(&world, [2, Y, 0]), 15);
        assert_eq!(level(&world, [-1, Y, 0]), 15);
        run(&mut ticks, &mut world, 12);
        assert_eq!(get(&world, [0, Y, 0]), b(STONE_BUTTON, 5));
        assert_eq!(level(&world, [-1, Y, 0]), 0);
        run(&mut ticks, &mut world, 7);
        assert_eq!(level(&world, [2, Y, 0]), 15);
        run(&mut ticks, &mut world, 1);
        assert_eq!(level(&world, [2, Y, 0]), 0);
    }

    #[test]
    fn a_powered_side_repeater_locks_a_repeater() {
        let (mut world, mut ticks) = setup();
        set(&mut world, [1, Y, 0], b(REPEATER_OFF, 1));
        set(&mut world, [2, Y, 0], b(LAMP_OFF, 0));
        set(&mut world, [1, Y, 1], b(REPEATER_OFF, 0));
        set(&mut world, [1, Y, 2], b(LEVER, 5 | 8));
        run(&mut ticks, &mut world, 5);
        set(&mut world, [0, Y, 0], b(LEVER, 5 | 8));
        run(&mut ticks, &mut world, 10);
        assert!(!lit(&world, [2, Y, 0]));
        set(&mut world, [1, Y, 2], b(LEVER, 5));
        run(&mut ticks, &mut world, 10);
        assert!(lit(&world, [2, Y, 0]));
        set(&mut world, [1, Y, 2], b(LEVER, 5 | 8));
        run(&mut ticks, &mut world, 5);
        set(&mut world, [0, Y, 0], b(LEVER, 5));
        run(&mut ticks, &mut world, 20);
        assert!(lit(&world, [2, Y, 0]));
    }

    fn comparator_rig(mode: u8, rear_dust: i32, side_dust: i32) -> (World, BlockTicks) {
        let (mut world, mut ticks) = setup();
        set(&mut world, [1, Y, 0], b(COMPARATOR_OFF, 1 | mode));
        set(&mut world, [-rear_dust, Y, 0], b(LEVER, 5 | 8));
        for x in 1 - rear_dust..=0 {
            set(&mut world, [x, Y, 0], b(WIRE, 0));
        }
        set(&mut world, [1, Y, side_dust + 1], b(LEVER, 5 | 8));
        for z in 1..=side_dust {
            set(&mut world, [1, Y, z], b(WIRE, 0));
        }
        set(&mut world, [2, Y, 0], b(WIRE, 0));
        run(&mut ticks, &mut world, 6);
        (world, ticks)
    }

    #[test]
    fn a_comparator_compares_or_subtracts_its_side_input() {
        let (world, _) = comparator_rig(0, 1, 3);
        assert_eq!(level(&world, [2, Y, 0]), 15);
        assert_eq!(get(&world, [1, Y, 0]), b(COMPARATOR_ON, 1 | 8));
        let (world, _) = comparator_rig(4, 1, 3);
        assert_eq!(level(&world, [2, Y, 0]), 2);
        let (world, _) = comparator_rig(0, 3, 1);
        assert_eq!(level(&world, [2, Y, 0]), 0);
        assert_eq!(get(&world, [1, Y, 0]), b(COMPARATOR_OFF, 1));
        let (world, _) = comparator_rig(4, 3, 1);
        assert_eq!(level(&world, [2, Y, 0]), 0);
    }

    #[test]
    fn a_comparator_answers_two_ticks_after_its_input() {
        let (mut world, mut ticks) = setup();
        set(&mut world, [1, Y, 0], b(COMPARATOR_OFF, 1));
        set(&mut world, [2, Y, 0], b(LAMP_OFF, 0));
        run(&mut ticks, &mut world, 2);
        set(&mut world, [0, Y, 0], b(LEVER, 5 | 8));
        run(&mut ticks, &mut world, 2);
        assert!(!lit(&world, [2, Y, 0]));
        run(&mut ticks, &mut world, 1);
        assert!(lit(&world, [2, Y, 0]));
    }

    #[test]
    fn buttons_release_after_twenty_or_thirty_ticks() {
        for (id, hold) in [(STONE_BUTTON, 20), (WOODEN_BUTTON, 30)] {
            let (mut world, mut ticks) = setup();
            set(&mut world, [0, Y, 0], STONE);
            set(&mut world, [1, Y, 0], b(id, 1));
            set(&mut world, [-1, Y, 0], b(WIRE, 0));
            run(&mut ticks, &mut world, 2);
            set(&mut world, [1, Y, 0], b(id, 1 | 8));
            run(&mut ticks, &mut world, 1);
            assert_eq!(level(&world, [-1, Y, 0]), 15);
            run(&mut ticks, &mut world, hold - 1);
            assert_eq!(get(&world, [1, Y, 0]).meta() & 8, 8);
            run(&mut ticks, &mut world, 1);
            assert_eq!(get(&world, [1, Y, 0]), b(id, 1));
            assert_eq!(level(&world, [-1, Y, 0]), 0);
        }
    }

    fn player_over(at: Pos) -> Aabb {
        let x = f64::from(at[0]) + 0.5;
        let z = f64::from(at[2]) + 0.5;
        Aabb {
            min_x: x - 0.3,
            min_y: f64::from(at[1]),
            min_z: z - 0.3,
            max_x: x + 0.3,
            max_y: f64::from(at[1]) + 1.8,
            max_z: z + 0.3,
        }
    }

    #[test]
    fn pressure_plates_press_under_a_player_and_release_on_their_recheck() {
        let (mut world, mut ticks) = setup();
        set(&mut world, [0, Y, 0], b(STONE_PLATE, 0));
        set(&mut world, [1, Y, 0], b(LAMP_OFF, 0));
        set(&mut world, [2, Y, 0], b(LIGHT_PLATE, 0));
        set(&mut world, [0, Y - 1, 1], b(WIRE, 0));
        set(&mut world, [0, Y - 1, 1], STONE);
        run(&mut ticks, &mut world, 2);
        ticks.set_player_box(Some(player_over([0, Y, 0])));
        run(&mut ticks, &mut world, 1);
        assert_eq!(get(&world, [0, Y, 0]), b(STONE_PLATE, 1));
        assert!(lit(&world, [1, Y, 0]));
        ticks.set_player_box(None);
        run(&mut ticks, &mut world, 18);
        assert_eq!(get(&world, [0, Y, 0]), b(STONE_PLATE, 1));
        run(&mut ticks, &mut world, 2);
        assert_eq!(get(&world, [0, Y, 0]), b(STONE_PLATE, 0));
        run(&mut ticks, &mut world, 4);
        assert!(!lit(&world, [1, Y, 0]));
        ticks.set_player_box(Some(player_over([2, Y, 0])));
        run(&mut ticks, &mut world, 1);
        assert_eq!(get(&world, [2, Y, 0]), b(LIGHT_PLATE, 1));
    }

    #[test]
    fn weighted_plates_count_bodies() {
        let mut r = Redstone::default();
        let body = player_over([0, Y, 0]);
        r.bodies = vec![(body, false); 25];
        assert_eq!(r.plate_target([0, Y, 0], LIGHT_PLATE), 15);
        assert_eq!(r.plate_target([0, Y, 0], HEAVY_PLATE), 3);
        assert_eq!(r.plate_target([0, Y, 0], WOODEN_PLATE), 1);
        assert_eq!(r.plate_target([0, Y, 0], STONE_PLATE), 0);
        assert_eq!(r.plate_target([1, Y, 0], LIGHT_PLATE), 0);
    }

    #[test]
    fn doors_trapdoors_and_gates_follow_power() {
        let (mut world, mut ticks) = setup();
        set(&mut world, [1, Y, 0], b(71, 0));
        set(&mut world, [1, Y + 1, 0], b(71, 8));
        set(&mut world, [1, Y, 3], b(96, 0));
        set(&mut world, [1, Y, 6], b(107, 0));
        run(&mut ticks, &mut world, 2);
        for z in [0, 3, 6] {
            set(&mut world, [0, Y, z], b(LEVER, 5 | 8));
        }
        run(&mut ticks, &mut world, 1);
        assert_eq!(get(&world, [1, Y, 0]), b(71, 4));
        assert_eq!(get(&world, [1, Y + 1, 0]), b(71, 8 | 2));
        assert_eq!(get(&world, [1, Y, 3]), b(96, 4));
        assert_eq!(get(&world, [1, Y, 6]), b(107, 4 | 8));
        assert!(
            ticks
                .out
                .sounds
                .iter()
                .any(|s| s.name == "random.door_open")
        );
        for z in [0, 3, 6] {
            set(&mut world, [0, Y, z], b(LEVER, 5));
        }
        run(&mut ticks, &mut world, 1);
        assert_eq!(get(&world, [1, Y, 0]), b(71, 0));
        assert_eq!(get(&world, [1, Y + 1, 0]), b(71, 8));
        assert_eq!(get(&world, [1, Y, 3]), b(96, 0));
        assert_eq!(get(&world, [1, Y, 6]), b(107, 0));
    }

    #[test]
    fn a_hand_opened_trapdoor_stays_open_after_unrelated_updates() {
        let (mut world, mut ticks) = setup();
        set(&mut world, [1, Y, 0], b(96, 4));
        set(&mut world, [2, Y, 0], STONE);
        run(&mut ticks, &mut world, 3);
        assert_eq!(get(&world, [1, Y, 0]), b(96, 4));
    }

    #[test]
    fn lamps_light_at_once_and_go_out_four_ticks_later() {
        let (mut world, mut ticks) = setup();
        set(&mut world, [1, Y, 0], b(LAMP_OFF, 0));
        run(&mut ticks, &mut world, 2);
        set(&mut world, [0, Y, 0], b(LEVER, 5 | 8));
        run(&mut ticks, &mut world, 1);
        assert!(lit(&world, [1, Y, 0]));
        set(&mut world, [0, Y, 0], b(LEVER, 5));
        run(&mut ticks, &mut world, 4);
        assert!(lit(&world, [1, Y, 0]));
        run(&mut ticks, &mut world, 1);
        assert!(!lit(&world, [1, Y, 0]));
    }

    #[test]
    fn a_command_block_runs_once_each_time_the_power_comes() {
        let (mut world, mut ticks) = setup();
        let at = [1, Y, 0];
        set(&mut world, at, b(COMMAND_BLOCK, 0));
        run(&mut ticks, &mut world, 3);
        assert!(ticks.out.commands.is_empty());
        set(&mut world, [0, Y, 0], b(LEVER, 5 | 8));
        run(&mut ticks, &mut world, 1);
        assert_eq!(get(&world, at), b(COMMAND_BLOCK, TRIGGERED));
        assert!(ticks.out.commands.is_empty(), "a tick after the power");
        run(&mut ticks, &mut world, 20);
        assert_eq!(ticks.out.commands, [at]);
        set(&mut world, [0, Y, 0], b(LEVER, 5));
        run(&mut ticks, &mut world, 5);
        assert_eq!(get(&world, at), b(COMMAND_BLOCK, 0));
        assert_eq!(ticks.out.commands, [at]);
        set(&mut world, [0, Y, 0], b(LEVER, 5 | 8));
        run(&mut ticks, &mut world, 5);
        assert_eq!(ticks.out.commands, [at, at]);
    }

    #[test]
    fn a_pulse_of_one_tick_is_enough_for_a_command_block() {
        // `36_lan_pulse`: power in the ticks 2 and 4, none in 3, and the command ran twice.
        let (mut world, mut ticks) = setup();
        set(&mut world, [1, Y, 0], b(COMMAND_BLOCK, 0));
        run(&mut ticks, &mut world, 2);
        let mut ran = Vec::new();
        for lever in [5 | 8, 5, 5 | 8, 5, 5] {
            set(&mut world, [0, Y, 0], b(LEVER, lever));
            run(&mut ticks, &mut world, 1);
            ran.push(ticks.out.commands.drain(..).count());
        }
        assert_eq!(ran, [0, 1, 0, 1, 0]);
    }

    #[test]
    fn a_lever_flips_on_use_and_clicks() {
        let (mut world, mut ticks) = setup();
        set(&mut world, [0, Y, 0], b(LEVER, 5));
        set(&mut world, [1, Y, 0], b(LAMP_OFF, 0));
        run(&mut ticks, &mut world, 2);
        assert!(ticks.use_block(&mut world, [0, Y, 0]));
        assert_eq!(get(&world, [0, Y, 0]), b(LEVER, 5 | 8));
        assert!(lit(&world, [1, Y, 0]));
        assert!(ticks.out.sounds.iter().any(|s| s.name == "random.click"));
        assert!(!ticks.use_block(&mut world, [1, Y, 0]));
    }

    #[test]
    fn unsupported_components_pop_off() {
        let (mut world, mut ticks) = setup();
        set(&mut world, [0, Y, 0], STONE);
        set(&mut world, [0, Y + 1, 0], b(WIRE, 0));
        set(&mut world, [1, Y, 0], b(TORCH_ON, 1));
        set(&mut world, [-1, Y, 0], b(LEVER, 2));
        run(&mut ticks, &mut world, 2);
        set(&mut world, [0, Y, 0], BlockState::AIR);
        run(&mut ticks, &mut world, 2);
        assert!(get(&world, [0, Y + 1, 0]).is_air());
        assert!(get(&world, [1, Y, 0]).is_air());
        assert!(get(&world, [-1, Y, 0]).is_air());
        assert_eq!(ticks.out.broken.len(), 3);
    }

    #[test]
    fn a_torch_and_repeater_loop_is_a_steady_clock() {
        let (mut world, mut ticks) = setup();
        set(&mut world, [0, Y, 0], STONE);
        set(&mut world, [1, Y, 0], b(TORCH_ON, 1));
        for at in [[2, Y, 0], [2, Y, 1], [2, Y, 2], [1, Y, 2], [0, Y, 2]] {
            set(&mut world, at, b(WIRE, 0));
        }
        set(&mut world, [0, Y, 1], b(REPEATER_OFF, 3 << 2));
        let mut flips = Vec::new();
        let mut was = true;
        for tick in 0..200 {
            run(&mut ticks, &mut world, 1);
            let on = get(&world, [1, Y, 0]).id() == TORCH_ON;
            if on != was {
                flips.push(tick);
            }
            was = on;
        }
        assert!(flips.len() >= 18, "{flips:?}");
        assert!(flips.windows(2).all(|w| w[1] - w[0] == 10), "{flips:?}");
        assert!(!ticks.out.sounds.iter().any(|s| s.name == "random.fizz"));
    }

    #[test]
    fn a_locked_repeater_t_flip_flop_toggles_once_per_button_press() {
        let (mut world, mut ticks) = setup();
        set(&mut world, [5, Y, 0], b(REPEATER_OFF, 1));
        for at in [[6, Y, 0], [6, Y, 1], [6, Y, 2]] {
            set(&mut world, at, b(WIRE, 0));
        }
        set(&mut world, [6, Y, 3], STONE);
        set(&mut world, [5, Y, 3], b(TORCH_ON, 2));
        for x in 2..=4 {
            set(&mut world, [x, Y, 3], b(REPEATER_OFF, 3 | (3 << 2)));
        }
        for at in [
            [1, Y, 3],
            [1, Y, 2],
            [1, Y, 1],
            [1, Y, 0],
            [2, Y, 0],
            [3, Y, 0],
            [4, Y, 0],
        ] {
            set(&mut world, at, b(WIRE, 0));
        }
        set(&mut world, [5, Y, -1], b(REPEATER_OFF, 2));
        set(&mut world, [5, Y, -3], STONE);
        set(&mut world, [5, Y, -2], b(TORCH_ON, 3));
        set(&mut world, [5, Y, -4], b(STONE_BUTTON, 4));
        run(&mut ticks, &mut world, 80);
        let q = |world: &World| level(world, [6, Y, 1]) > 0;
        assert!(!q(&world));
        let mut expected = false;
        for _ in 0..4 {
            set(&mut world, [5, Y, -4], b(STONE_BUTTON, 4 | 8));
            expected = !expected;
            for _ in 0..80 {
                run(&mut ticks, &mut world, 1);
            }
            assert_eq!(q(&world), expected);
            assert_eq!(get(&world, [5, Y, -4]), b(STONE_BUTTON, 4));
        }
    }

    #[test]
    fn a_two_high_sticky_piston_door_opens_and_closes_with_a_lever() {
        let (mut world, mut ticks) = setup();
        for y in [Y, Y + 1] {
            set(&mut world, [0, y, 0], b(STICKY_PISTON, 5));
            set(&mut world, [1, y, 0], STONE);
        }
        set(&mut world, [-1, Y, 0], STONE);
        set(&mut world, [-1, Y + 1, 0], b(WIRE, 0));
        set(&mut world, [-2, Y, 0], b(LEVER, 2));
        run(&mut ticks, &mut world, 2);
        set(&mut world, [-2, Y, 0], b(LEVER, 2 | 8));
        run(&mut ticks, &mut world, 2);
        for y in [Y, Y + 1] {
            assert_eq!(get(&world, [0, y, 0]), b(STICKY_PISTON, 5 | 8));
            assert_eq!(get(&world, [1, y, 0]), b(PISTON_HEAD, 5 | 8));
            assert_eq!(get(&world, [2, y, 0]), STONE);
        }
        set(&mut world, [-2, Y, 0], b(LEVER, 2));
        run(&mut ticks, &mut world, 2);
        for y in [Y, Y + 1] {
            assert_eq!(get(&world, [0, y, 0]), b(STICKY_PISTON, 5));
            assert_eq!(get(&world, [1, y, 0]), STONE);
            assert!(get(&world, [2, y, 0]).is_air());
        }
        assert!(ticks.out.sounds.iter().any(|s| s.name == "tile.piston.in"));
    }

    #[test]
    fn redstone_lights_tnt() {
        let mut world = flat_world(60, 1);
        let mut ticks = ticks(&mut world);
        world.set_block(3, 61, 3, BlockState::new(TNT, 0));
        run(&mut ticks, &mut world, 5);
        assert_eq!(world.block(3, 61, 3).id(), TNT);
        assert!(ticks.output().lit_tnt.is_empty());
        world.set_block(4, 61, 3, BlockState::new(REDSTONE_BLOCK, 0));
        run(&mut ticks, &mut world, 2);
        assert!(world.block(3, 61, 3).is_air());
        assert_eq!(ticks.output().lit_tnt, [[3, 61, 3]]);
    }
}
