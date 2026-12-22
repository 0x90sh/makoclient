use mako_physics_v774::{Boat, CollisionWorld, Glide, Mount};
use mako_world_v774::Entity;

const WALK_STEPS: u32 = 3;
const IDLE_DRAG: f64 = 0.98;
const MIN_MOTION: f64 = 0.003;

#[derive(Debug, Clone, PartialEq)]
pub struct Waiting {
    pub id: i32,
    pub seen: bool,
    position: [f64; 3],
    velocity: [f64; 3],
    glide: Glide,
    moves: u32,
    motions: u32,
    boat: Option<Boat>,
}

impl Waiting {
    pub fn new(entity: &Entity, boat: bool) -> Self {
        let kept_motion = !boat || entity.motions == 0;
        Self {
            id: entity.id,
            seen: true,
            position: entity.position,
            velocity: if kept_motion {
                entity.velocity
            } else {
                [0.0; 3]
            },
            glide: if entity.moves > 0 {
                Glide::new(entity.position, WALK_STEPS).turning(entity.yaw)
            } else {
                Glide::NONE
            },
            moves: entity.moves,
            motions: entity.motions,
            boat: boat.then(|| Boat::new(entity.position, entity.yaw)),
        }
    }

    pub fn observe(&mut self, entity: &Entity) {
        self.seen = true;
        if entity.moves != self.moves {
            self.moves = entity.moves;
            self.glide = Glide::new(entity.position, WALK_STEPS).turning(entity.yaw);
        }
        if entity.motions != self.motions {
            self.motions = entity.motions;
            self.velocity = entity.velocity;
        }
        if let Some(boat) = &mut self.boat
            && !self.glide.active()
        {
            boat.yaw = entity.yaw;
        }
    }

    pub fn tick(&mut self, world: &impl CollisionWorld) {
        if let Some(boat) = &mut self.boat {
            boat.position = self.position;
            boat.settle(world);
        }
        if self.boat.is_none() {
            for part in &mut self.velocity {
                if part.abs() < MIN_MOTION {
                    *part = 0.0;
                }
            }
        }
        if self.glide.active() {
            let mut yaw = self.boat.as_ref().map_or(0.0, |boat| boat.yaw);
            self.glide.step(&mut self.position, &mut yaw);
            if let Some(boat) = &mut self.boat {
                boat.yaw = yaw;
            }
        } else if self.boat.is_none() {
            self.velocity = self.velocity.map(|part| part * IDLE_DRAG);
        }
        if self.boat.is_some() {
            self.velocity = [0.0; 3];
        }
    }

    pub fn position(&self) -> [f64; 3] {
        self.position
    }

    pub fn velocity(&self) -> [f64; 3] {
        self.velocity
    }

    pub fn status(&self) -> Option<mako_physics_v774::BoatStatus> {
        self.boat.as_ref().and_then(|boat| boat.status)
    }

    pub fn boat(&self) -> Boat {
        let mut boat = self
            .boat
            .clone()
            .unwrap_or_else(|| Boat::new(self.position, 0.0));
        boat.position = self.position;
        boat.velocity = self.velocity;
        boat.glide = self.glide;
        boat
    }

    pub fn carry_into(&self, mount: &mut Mount) {
        mount.position = self.position;
        mount.velocity = self.velocity;
        mount.glide = self.glide;
    }
}
