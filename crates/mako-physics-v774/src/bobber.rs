//! A fishing bobber between two server updates.
//!
//! Every number is measured on the real 1.21.11 client (`shots_1211`, oracle runs 51205283107,
//! 52106719952 and 52107270373). In water the real one gets a random push each tick, ours another
//! one of the same size, and the server names a new place every five.

use mako_protocol::v774::metadata::EntityDataValue;
use mako_world_v774::Entity;
use mako_world_v774::position::JavaRandom;

use crate::aabb::Aabb;
use crate::collision::{CollisionWorld, collide_with};
use crate::math::floor_double;
use crate::player::{fluid_height_of, fluid_in};
use crate::projectile::{FLOW_PUSH, water_touch};
use crate::raycast::raycast_block_in;

const SIZE: f32 = 0.25;
const GRAVITY: f64 = 0.03;
const DRAG: f64 = 0.92;
/// What is left of the speed in the tick after the bobber met the water, in which it rests.
const SPLASH: f64 = 0.3;
/// Sideways in water, on top of the drag.
const WATER_DRAG: f64 = 0.9;
/// Up and down in water: a random share, 0 to this, of how far off the surface the next step would
/// end is taken from the speed (0.002 to 0.196 in 99 recorded ticks, spread evenly).
pub const FLOAT_SHARE: f64 = 0.2;
/// Closer to the surface than `FLOAT_NEAR`, it counts as `FLOAT_KICK` further off, so the bobber
/// never comes to rest: up to 0.0199 is taken there.
pub const FLOAT_NEAR: f64 = 0.01;
pub const FLOAT_KICK: f64 = 0.1;
const MAX_STEP: f64 = 10.0;
/// Ticks a bobber takes to where the server says it is, a third of the way in each (`c_wall`, ticks
/// 18 to 20: 1.003e-4 blocks each, exactly).
const PULLS: u8 = 3;
/// Entity data: the id of the entity it hooked, plus one.
const HOOKED_INDEX: u8 = 8;

/// The entity the bobber hangs on.
pub fn hooked(entity: &Entity) -> Option<i32> {
    match entity.metadata.get(&HOOKED_INDEX) {
        Some(EntityDataValue::Int(id)) if *id > 0 => Some(id - 1),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Bobber {
    pos: [f64; 3],
    prev: [f64; 3],
    velocity: [f64; 3],
    /// What is left to do of the way to the place the server named: this much in each of `pulls`
    /// ticks, on top of the bobber's own motion.
    pull: [f64; 3],
    pulls: u8,
    floats: bool,
    /// It has come down on a block and stays there without falling (`c_wall`, ticks 35 and 36, where
    /// the server's place holds it 7e-5 blocks above the floor).
    lies: bool,
    random: JavaRandom,
    owner: i32,
    seen: ([f64; 3], u32, u32),
}

fn seen(entity: &Entity) -> ([f64; 3], u32, u32) {
    (entity.position, entity.places, entity.motions)
}

impl Bobber {
    pub fn new(entity: &Entity) -> Self {
        Self {
            pos: entity.position,
            prev: entity.position,
            velocity: entity.velocity,
            pull: [0.0; 3],
            pulls: 0,
            floats: false,
            lies: false,
            random: JavaRandom::new(i64::from(entity.id)),
            owner: entity.data,
            seen: seen(entity),
        }
    }

    /// The entity id of the angler.
    pub fn owner(&self) -> i32 {
        self.owner
    }

    pub fn position(&self) -> [f64; 3] {
        self.pos
    }

    /// One client tick with what the server says now.
    pub fn tick(&mut self, entity: &Entity, world: &impl CollisionWorld, scratch: &mut Vec<Aabb>) {
        let (place, places, motions) = std::mem::replace(&mut self.seen, seen(entity));
        if entity.motions != motions && entity.velocity.iter().all(|v| v.is_finite()) {
            self.velocity = entity.velocity;
        }
        if entity.places != places
            && entity.position != place
            && entity.position.iter().all(|v| v.is_finite())
        {
            self.pulls = PULLS;
            self.pull = [0, 1, 2].map(|i| (entity.position[i] - self.pos[i]) / f64::from(PULLS));
        }
        self.prev = self.pos;
        // 0.0126 more a tick (0.014 of it after the drag) with the lower side below the surface, and
        // nothing above it (`g_flow_side`, `g_flow_away`, 46 ticks without a packet).
        let [x, y, z] = self.pos;
        let (_, flow) = water_touch(world, &Aabb::from_feet(x, y, z, SIZE, SIZE));
        for (v, flow) in self.velocity.iter_mut().zip(flow) {
            *v += flow * FLOW_PUSH;
        }
        if hooked(entity).is_some() {
            self.velocity = [0.0; 3];
            return;
        }
        if self.pulls > 0 {
            self.pulls -= 1;
            self.step(self.pull, world, scratch);
        }
        match surface(world, self.pos) {
            Some(_) if !self.floats => {
                self.floats = true;
                self.velocity = self.velocity.map(|v| v * SPLASH);
                return;
            }
            Some(surface) => {
                self.velocity[0] *= WATER_DRAG;
                self.velocity[2] *= WATER_DRAG;
                let share = f64::from(self.random.next_float()) * FLOAT_SHARE;
                self.velocity[1] -=
                    off_the_surface(self.pos[1] + self.velocity[1] - surface) * share;
            }
            None if self.lies && self.velocity == [0.0; 3] => return,
            None => {
                self.slow_before_a_block(world, scratch);
                self.velocity[1] -= GRAVITY;
            }
        }
        let held = self.step(self.velocity, world, scratch);
        self.lies = held[1] && self.velocity[1] < 0.0;
        // Whatever it hits takes all of its speed (`c_wall`, tick 24).
        self.velocity = if held.contains(&true) {
            [0.0; 3]
        } else {
            self.velocity.map(|v| v * DRAG)
        };
    }

    /// Moves as far as the blocks let it, and says on which axes they held it.
    fn step(
        &mut self,
        way: [f64; 3],
        world: &impl CollisionWorld,
        scratch: &mut Vec<Aabb>,
    ) -> [bool; 3] {
        let way = way.map(|v| v.clamp(-MAX_STEP, MAX_STEP));
        let [x, y, z] = self.pos;
        let moved = collide_with(&Aabb::from_feet(x, y, z, SIZE, SIZE), way, world, scratch);
        for (p, moved) in self.pos.iter_mut().zip(moved) {
            *p += moved;
        }
        [0, 1, 2].map(|i| moved[i] != way[i])
    }

    /// A block within the next step takes the speed down to the square of the distance to it: 0.1501
    /// and 0.0642 of it in two ticks of `b_floor`, where the squares give 0.1501 and 0.0642.
    fn slow_before_a_block(&mut self, world: &impl CollisionWorld, scratch: &mut Vec<Aabb>) {
        if self.velocity.iter().any(|v| v.abs() > MAX_STEP) {
            return;
        }
        let Some(hit) = raycast_block_in(world, self.pos, self.velocity, 1.0, scratch) else {
            return;
        };
        let squared = |v: [f64; 3]| v[0] * v[0] + v[1] * v[1] + v[2] * v[2];
        let way = squared([0, 1, 2].map(|i| hit.hit[i] - self.pos[i]));
        let speed = squared(self.velocity).sqrt();
        self.velocity = self.velocity.map(|v| v / speed * way);
    }

    /// Where it is `t` (0 to 1) of the way from the last tick to the next.
    pub fn sample(&self, t: f32) -> [f64; 3] {
        let t = f64::from(t);
        [0, 1, 2].map(|i| self.prev[i] + (self.pos[i] - self.prev[i]) * t)
    }
}

/// How far off the surface a bobber counts that is `way` above it.
pub fn off_the_surface(way: f64) -> f64 {
    if way.abs() < FLOAT_NEAR {
        way + FLOAT_KICK.copysign(way)
    } else {
        way
    }
}

/// The height of the water in the cell the bobber is in.
fn surface(world: &impl CollisionWorld, [x, y, z]: [f64; 3]) -> Option<f64> {
    let [x, y, z] = [x, y, z].map(floor_double);
    if fluid_in(world, false, x, y, z).is_empty() {
        return None;
    }
    Some(f64::from(y) + f64::from(fluid_height_of(world, false, x, y, z)))
}
