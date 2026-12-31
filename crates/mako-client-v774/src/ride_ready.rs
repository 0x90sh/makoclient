use mako_physics_v774::mount;
use mako_physics_v774::{Boat, CollisionWorld, Glide, Mount, Posture, Rear};
use mako_protocol::v774::metadata::EntityDataValue;
use mako_world_v774::Entity;
use mako_world_v774::motion::wrap_degrees;

pub(crate) const WALK_STEPS: u32 = 3;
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
    places: u32,
    turns: u32,
    motions: u32,
    /// Where it stood when the rider sat down: what the server says of it after that counts for
    /// nothing (`ground_3_2`, `lifted_0` in `1.21.11-ride-late`).
    on_ground: bool,
    boat: Option<Boat>,
    yaw: f32,
    pitch: f32,
    /// A camel's sitting down or standing up, seen from the server's posture changes.
    posture: Posture,
    last_pose: Option<i64>,
    /// A horse the server stood up before the rider sat down.
    rear: Rear,
    last_standing: bool,
}

impl Waiting {
    pub fn new(entity: &Entity, boat: bool, aboard: bool) -> Self {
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
            glide: if entity.places > 0 {
                Glide::new(entity.position, WALK_STEPS)
                    .turning(entity.yaw)
                    .nodding(entity.pitch)
            } else {
                Glide::NONE
            },
            moves: entity.moves,
            places: entity.places,
            turns: entity.turns,
            motions: entity.motions,
            on_ground: ground(entity, aboard),
            boat: boat.then(|| Boat::new(entity.position, entity.yaw)),
            yaw: entity.yaw,
            pitch: entity.pitch,
            posture: Posture::settled(false),
            last_pose: None,
            rear: Rear::default(),
            last_standing: false,
        }
    }

    /// It came into view at `place` and has moved since: it walks there from `place`
    /// (`boat_along_0` in `1.21.11-border-rule`).
    pub fn start_at(&mut self, place: [f64; 3]) {
        self.position = place;
    }

    /// `aboard` once the local player is on it: a move that came after that is not walked to.
    /// `moves` stops counting when anybody sits down, so it holds the ones that came before.
    pub fn observe(&mut self, entity: &Entity, aboard: bool) {
        self.seen = true;
        let standing = horse_standing(entity);
        if standing != self.last_standing {
            self.last_standing = standing;
            self.rear.set(standing);
        }
        let pose = camel_pose(entity);
        if pose != self.last_pose {
            self.last_pose = pose;
            let sitting = pose.is_some_and(|at| at < 0);
            if self.posture.sitting != sitting {
                self.posture = Posture { sitting, age: 0 };
            }
        }
        if entity.moves != self.moves || (entity.places != self.places && !aboard) {
            self.moves = entity.moves;
            self.places = entity.places;
            // A move with a turn goes to the yaw as the server wrote it, and so does one without that
            // comes while it still turns. Once it has turned, it keeps the turns it made on the way
            // (`turned_moved_1`, `nautilus_pushed_up_1`, `turned_before_1`).
            let now = self.yaw();
            let yaw = if entity.turns == self.turns && !self.glide.active() {
                now + wrap_degrees(entity.yaw - now)
            } else {
                entity.yaw
            };
            self.turns = entity.turns;
            self.glide = Glide::new(entity.position, WALK_STEPS)
                .turning(yaw)
                .nodding(entity.pitch);
        }
        self.on_ground = ground(entity, aboard);
        if entity.motions != self.motions {
            self.motions = entity.motions;
            self.velocity = entity.velocity;
        }
    }

    /// The player pushes back at a boat that pushes it, and whoever sits down in the next tick
    /// drives off with that (`boat_along_4` in `1.21.11-border-rule`).
    pub fn push_boat(&mut self, [x, z]: [f64; 2]) {
        if self.boat.is_some() {
            self.velocity[0] += x;
            self.velocity[2] += z;
        }
    }

    pub fn tick(&mut self, world: &impl CollisionWorld) {
        self.posture.age = self.posture.age.saturating_add(1);
        self.rear.tick();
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
            let mut yaw = self.boat.as_ref().map_or(self.yaw, |boat| boat.yaw);
            self.glide
                .step(&mut self.position, &mut yaw, &mut self.pitch, |_| true);
            self.yaw = yaw;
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

    pub fn posture(&self) -> Posture {
        self.posture
    }

    pub fn rear(&self) -> Rear {
        self.rear
    }

    pub fn yaw(&self) -> f32 {
        self.yaw
    }

    pub fn places(&self) -> u32 {
        self.places
    }

    pub fn glide(&self) -> Glide {
        self.glide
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
        mount.yaw = self.yaw;
        mount.pitch = self.pitch;
        mount.velocity = self.velocity;
        mount.on_ground = self.on_ground;
        mount.glide = self.glide;
        mount.rear = self.rear;
    }
}

fn ground(entity: &Entity, aboard: bool) -> bool {
    if aboard {
        entity.seated_on_ground
    } else {
        entity.on_ground
    }
}

/// Entity data index of a camel's last change of posture: negative while it sits.
const CAMEL_LAST_POSE: u8 = 19;

pub(crate) fn camel_pose(entity: &Entity) -> Option<i64> {
    match entity.metadata.get(&CAMEL_LAST_POSE) {
        Some(EntityDataValue::Long(at)) => Some(*at),
        _ => None,
    }
}

/// Entity data index of a horse's flags.
const HORSE_FLAGS: u8 = 17;

/// Whether a horse's flags say it stands on its hind legs. Other mobs keep a number there.
pub(crate) fn horse_standing(entity: &Entity) -> bool {
    matches!(entity.metadata.get(&HORSE_FLAGS),
        Some(EntityDataValue::Byte(flags)) if *flags as u8 & mount::HORSE_STANDING != 0)
}
