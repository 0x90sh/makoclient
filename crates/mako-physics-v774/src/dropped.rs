//! A dropped item the player rides. The real client lets it fall between two server updates, and
//! a limbo that seats the player on one can see where: a teleport is answered with the place of
//! the seat. Measured on the real 1.21.11 client (`ride_item*` and `bounce.json` in
//! `scenarios/1.21.11-network`, difftest `network_limbo_1211`).

use crate::aabb::Aabb;
use crate::collision::{CollisionWorld, collide_with};

const GRAVITY: f64 = 0.04;
const DRAG: f64 = 0.98;
/// Sideways the same number has single precision (`ride_item_moved`: 29 ticks, bit for bit).
const SIDE_DRAG: f32 = 0.98;
/// What the ground leaves of the sideways motion on top: 0.4 becomes 0.2352.
const GROUND_DRAG: f32 = 0.6;
const SIZE: f32 = 0.25;
/// On the ground an item slower than this sideways (squared) rests: it moves in every fourth tick
/// only. 0.003158 blocks a tick rest, 0.003163 do not (`slide_threshold`).
const RESTS_BELOW: f64 = 1.0e-5;
const REST_TICKS: i64 = 4;
/// A move shorter than this (squared) is none: a slide of 0.00035 blocks a tick shows, the
/// next one of 0.0002 does not (`slide_speeds`).
const SHORTEST_MOVE: f64 = 1.0e-7;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dropped {
    /// The entity id: with the age it decides in which ticks a resting item moves.
    pub id: i32,
    /// The ticks since the item came into the world.
    pub age: i64,
    pub position: [f64; 3],
    pub velocity: [f64; 3],
    pub on_ground: bool,
    pub no_gravity: bool,
}

impl Dropped {
    pub fn tick(&mut self, world: &impl CollisionWorld, scratch: &mut Vec<Aabb>) {
        self.age += 1;
        if !self.no_gravity {
            self.velocity[1] -= GRAVITY;
        }
        let [vx, _, vz] = self.velocity;
        if self.on_ground
            && vx * vx + vz * vz <= RESTS_BELOW
            && (self.age + i64::from(self.id)) % REST_TICKS != 0
        {
            return;
        }
        // A speed no server means is not worth a search through that many blocks.
        let step = self.velocity.map(|v| v.clamp(-10.0, 10.0));
        let [x, y, z] = self.position;
        let moved = if step == [0.0; 3] {
            step
        } else {
            collide_with(&Aabb::from_feet(x, y, z, SIZE, SIZE), step, world, scratch)
        };
        if moved.iter().map(|m| m * m).sum::<f64>() > SHORTEST_MOVE {
            for (at, by) in self.position.iter_mut().zip(moved) {
                *at += by;
            }
        }
        self.on_ground = step[1] < 0.0 && moved[1] != step[1];
        let side = if self.on_ground {
            f64::from(GROUND_DRAG * SIDE_DRAG)
        } else {
            f64::from(SIDE_DRAG)
        };
        for axis in [0, 2] {
            if moved[axis] != step[axis] {
                self.velocity[axis] = 0.0;
            }
            self.velocity[axis] *= side;
        }
        if step[1] > 0.0 && moved[1] != step[1] {
            self.velocity[1] = 0.0;
        }
        self.velocity[1] *= DRAG;
        // Every landing gives half the speed back.
        if self.on_ground && self.velocity[1] < 0.0 {
            self.velocity[1] *= -0.5;
        }
    }
}
