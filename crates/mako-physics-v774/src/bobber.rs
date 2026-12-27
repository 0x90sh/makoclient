//! A fishing bobber between two server updates.
//!
//! Every number is measured on the real 1.21.11 client (`bobber_1211`, oracle runs 51205283107 and
//! 52107270373). In water the real one also gets a random push each tick, which is left out: the
//! height follows the mean of 360 recorded ticks, and the server names a new place every five.

use mako_protocol::v774::metadata::EntityDataValue;
use mako_world_v774::Entity;

use crate::aabb::Aabb;
use crate::collision::{CollisionWorld, collide_with};
use crate::math::floor_double;
use crate::player::{fluid_height_of, fluid_in};

const SIZE: f32 = 0.25;
const GRAVITY: f64 = 0.03;
const DRAG: f64 = 0.92;
/// What is left of the speed in the tick after the bobber met the water, in which it rests.
const SPLASH: f64 = 0.3;
/// Sideways in water, on top of the drag.
const WATER_DRAG: f64 = 0.9;
/// Up and down in water: what stays of the speed and how much of the way to the surface is added.
const FLOAT_KEEP: f64 = 0.89;
const FLOAT_PULL: f64 = 0.124;
const MAX_STEP: f64 = 10.0;
/// Entity data: the id of the entity it hooked, plus one.
const HOOKED_INDEX: u8 = 8;

/// The entity the bobber hangs on.
pub fn hooked(entity: &Entity) -> Option<i32> {
    match entity.metadata.get(&HOOKED_INDEX) {
        Some(EntityDataValue::Int(id)) if *id > 0 => Some(id - 1),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bobber {
    pos: [f64; 3],
    prev: [f64; 3],
    velocity: [f64; 3],
    floats: bool,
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
            floats: false,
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
            self.pos = entity.position;
        }
        self.prev = self.pos;
        if hooked(entity).is_some() {
            self.velocity = [0.0; 3];
            return;
        }
        let surface = surface(world, self.pos);
        match surface {
            Some(_) if !self.floats => {
                self.floats = true;
                self.velocity = self.velocity.map(|v| v * SPLASH);
                return;
            }
            Some(surface) => {
                self.velocity[0] *= WATER_DRAG;
                self.velocity[2] *= WATER_DRAG;
                self.velocity[1] =
                    self.velocity[1] * FLOAT_KEEP - (self.pos[1] - surface) * FLOAT_PULL;
            }
            None => self.velocity[1] -= GRAVITY,
        }
        let step = self.velocity.map(|v| v.clamp(-MAX_STEP, MAX_STEP));
        let [x, y, z] = self.pos;
        let moved = collide_with(&Aabb::from_feet(x, y, z, SIZE, SIZE), step, world, scratch);
        for axis in 0..3 {
            self.pos[axis] += moved[axis];
            if moved[axis] != step[axis] {
                self.velocity[axis] = 0.0;
            }
            self.velocity[axis] *= DRAG;
        }
    }

    /// Where it is `t` (0 to 1) of the way from the last tick to the next.
    pub fn sample(&self, t: f32) -> [f64; 3] {
        let t = f64::from(t);
        [0, 1, 2].map(|i| self.prev[i] + (self.pos[i] - self.prev[i]) * t)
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
