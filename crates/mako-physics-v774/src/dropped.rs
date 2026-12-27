//! A dropped item the player rides. The real client lets it fall between two server updates, and
//! a limbo that seats the player on one can see where: a teleport is answered with the place of
//! the seat. Measured on the real 1.21.11 client (`ride_item*` in `scenarios/1.21.11-network`,
//! difftest `network_limbo_1211`).

use crate::aabb::Aabb;
use crate::collision::{CollisionWorld, collide_with};

const GRAVITY: f64 = 0.04;
const DRAG: f64 = 0.98;
/// Sideways the same number has single precision (`ride_item_moved`: 29 ticks, bit for bit).
const SIDE_DRAG: f32 = 0.98;
/// What the ground leaves of the sideways motion on top: 0.4 becomes 0.2352.
const GROUND_DRAG: f32 = 0.6;
const SIZE: f32 = 0.25;
/// A landing at 0.46 blocks a tick jumps back up with half its speed, one at 0.18 stays down. The
/// limit between the two is not measured.
const BOUNCE_SPEED: f64 = 0.3;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dropped {
    pub position: [f64; 3],
    pub velocity: [f64; 3],
    pub no_gravity: bool,
}

impl Dropped {
    pub fn tick(&mut self, world: &impl CollisionWorld, scratch: &mut Vec<Aabb>) {
        if !self.no_gravity {
            self.velocity[1] -= GRAVITY;
        }
        // A speed no server means is not worth a search through that many blocks.
        let step = self.velocity.map(|v| v.clamp(-10.0, 10.0));
        if step == [0.0; 3] {
            return;
        }
        let [x, y, z] = self.position;
        let moved = collide_with(&Aabb::from_feet(x, y, z, SIZE, SIZE), step, world, scratch);
        let grounded = step[1] < 0.0 && moved[1] != step[1];
        for axis in 0..3 {
            self.position[axis] += moved[axis];
            let blocked = moved[axis] != step[axis];
            let bounces = axis == 1 && grounded && step[1] < -BOUNCE_SPEED;
            if bounces {
                self.velocity[1] *= -0.5;
            } else if blocked {
                self.velocity[axis] = 0.0;
            }
            self.velocity[axis] *= match axis {
                1 => DRAG,
                _ if grounded => f64::from(GROUND_DRAG * SIDE_DRAG),
                _ => f64::from(SIDE_DRAG),
            };
        }
    }
}
