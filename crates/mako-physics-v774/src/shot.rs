//! Fireballs, wither skulls, wind charges, shulker bullets, llama spit, eyes of ender and firework
//! rockets between two server updates.
//!
//! Every number is measured on the real 1.21.11 client, whose entities `shots_1211` replays from
//! the packets of oracle runs 51203850660, 51205283107, 51206407406, 52104676347 and those of
//! `1.21.11-shots-thrown-trails`.

use mako_protocol::v774::metadata::EntityDataValue;
use mako_world_v774::Entity;
use mako_world_v774::sizes::entity_size;

use crate::aabb::Aabb;
use crate::collision::{CollisionWorld, collide_with};
use crate::projectile::{FLOW_PUSH, unwrap_towards, water_touch};
use crate::raycast::raycast_block_in;

/// How much a fireball or a skull pushes itself each tick until the server names another power; a
/// wind charge does not until then (`a_power`).
const POWER: f64 = 0.1;
const DRAG: f64 = 0.95_f32 as f64;
const CHARGED_DRAG: f64 = 0.73_f32 as f64;
const WATER_DRAG: f64 = 0.8_f32 as f64;
const ROCKET_SPREAD: f64 = 1.15;
const ROCKET_LIFT: f64 = 0.04;
const SPIT_DRAG: f64 = 0.99_f32 as f64;
const SPIT_GRAVITY: f64 = 0.06;
/// The part of the turn towards its motion an object makes each tick.
const TURN: f32 = 0.2;
const BULLET_TURN: f32 = 0.5;
const MAX_STEP: f64 = 10.0;

/// Entity data: no gravity (5), a charged wither skull (8), a rocket shot at an angle (10).
const NO_GRAVITY_INDEX: u8 = 5;
const CHARGED_INDEX: u8 = 8;
const ANGLED_INDEX: u8 = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShotKind {
    Fireball,
    SmallFireball,
    DragonFireball,
    WitherSkull,
    WindCharge,
    ShulkerBullet,
    LlamaSpit,
    EyeOfEnder,
    Rocket,
}

impl ShotKind {
    /// The kind of an entity type id such as `minecraft:fireball`.
    pub fn of_entity(name: &str) -> Option<Self> {
        Some(match name.strip_prefix("minecraft:").unwrap_or(name) {
            "fireball" => Self::Fireball,
            "small_fireball" => Self::SmallFireball,
            "dragon_fireball" => Self::DragonFireball,
            "wither_skull" => Self::WitherSkull,
            "wind_charge" | "breeze_wind_charge" => Self::WindCharge,
            "shulker_bullet" => Self::ShulkerBullet,
            "llama_spit" => Self::LlamaSpit,
            "eye_of_ender" => Self::EyeOfEnder,
            "firework_rocket" => Self::Rocket,
            _ => return None,
        })
    }

    /// Width and height of the box.
    fn size(self) -> f32 {
        let name = match self {
            Self::Fireball => "fireball",
            Self::SmallFireball => "small_fireball",
            Self::DragonFireball => "dragon_fireball",
            Self::WitherSkull => "wither_skull",
            Self::WindCharge => "wind_charge",
            Self::ShulkerBullet => "shulker_bullet",
            Self::LlamaSpit => "llama_spit",
            Self::EyeOfEnder => "eye_of_ender",
            Self::Rocket => "firework_rocket",
        };
        entity_size(name).map_or(0.25, |size| size.width)
    }
}

fn flag(entity: &Entity, index: u8) -> bool {
    matches!(
        entity.metadata.get(&index),
        Some(EntityDataValue::Boolean(true))
    )
}

/// The angles the server gave, within one turn whatever it sends.
fn angles(entity: &Entity) -> [f32; 2] {
    [entity.yaw, entity.pitch].map(|v| if v.is_finite() { v % 360.0 } else { 0.0 })
}

/// What the server last said about an object.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Seen {
    position: [f64; 3],
    angles: [f32; 2],
    places: u32,
    motions: u32,
}

impl Seen {
    fn of(entity: &Entity) -> Self {
        Self {
            position: entity.position,
            angles: angles(entity),
            places: entity.places,
            motions: entity.motions,
        }
    }
}

/// An object's place between two ticks, its angles in degrees as the entity has them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShotPose {
    pub position: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
    /// Ticks it has lived.
    pub age: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shot {
    kind: ShotKind,
    pos: [f64; 3],
    prev: [f64; 3],
    velocity: [f64; 3],
    angles: [f32; 2],
    prev_angles: [f32; 2],
    age: u32,
    wet: bool,
    seen: Seen,
}

fn finite(v: [f64; 3]) -> bool {
    v.iter().all(|v| v.is_finite())
}

fn length(v: [f64; 3]) -> f64 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

impl Shot {
    pub fn new(kind: ShotKind, entity: &Entity) -> Self {
        let angles = angles(entity);
        Self {
            kind,
            pos: entity.position,
            prev: entity.position,
            velocity: entity.velocity,
            angles,
            prev_angles: angles,
            age: 0,
            wet: false,
            seen: Seen::of(entity),
        }
    }

    pub fn kind(&self) -> ShotKind {
        self.kind
    }

    pub fn position(&self) -> [f64; 3] {
        self.pos
    }

    pub fn velocity(&self) -> [f64; 3] {
        self.velocity
    }

    /// Where the last tick moved it from.
    pub fn before(&self) -> [f64; 3] {
        self.prev
    }

    /// Whether it was in water when it last looked: at the end of a tick or at its start (see
    /// `float`).
    pub fn is_wet(&self) -> bool {
        self.wet
    }

    /// Yaw and pitch in degrees.
    pub fn angles(&self) -> [f32; 2] {
        self.angles
    }

    /// Takes in the packets since the last call. A packet with a place puts the object there even
    /// when the place is the last one the server named: the object has flown on since.
    pub fn sync(&mut self, entity: &Entity) {
        let seen = std::mem::replace(&mut self.seen, Seen::of(entity));
        let now = self.seen;
        if now.motions != seen.motions && finite(entity.velocity) {
            self.velocity = entity.velocity;
        }
        if now.places == seen.places {
            return;
        }
        let turned = now.angles != seen.angles;
        if turned {
            self.angles = now.angles;
        }
        // Moved, or neither moved nor turned: a turn alone names no place.
        if (now.position != seen.position || !turned) && finite(now.position) {
            self.pos = now.position;
        }
    }

    /// One client tick with what the server says now.
    pub fn tick(&mut self, entity: &Entity, world: &impl CollisionWorld, scratch: &mut Vec<Aabb>) {
        self.sync(entity);
        self.age = self.age.saturating_add(1);
        self.prev = self.pos;
        self.prev_angles = self.angles;
        match self.kind {
            ShotKind::Fireball
            | ShotKind::SmallFireball
            | ShotKind::DragonFireball
            | ShotKind::WitherSkull => {
                let drag = if self.wet {
                    WATER_DRAG
                } else if self.kind == ShotKind::WitherSkull && flag(entity, CHARGED_INDEX) {
                    CHARGED_DRAG
                } else {
                    DRAG
                };
                self.push(entity.power.unwrap_or(POWER), drag);
                self.advance_to_block(world, scratch);
                self.turn(TURN);
                self.float(world);
            }
            ShotKind::WindCharge => {
                self.push(entity.power.unwrap_or(0.0), 1.0);
                self.advance_to_block(world, scratch);
                self.turn(TURN);
                self.float(world);
            }
            ShotKind::ShulkerBullet => {
                self.float(world);
                self.advance();
                self.turn(BULLET_TURN);
            }
            ShotKind::EyeOfEnder => {
                self.float(world);
                self.advance();
            }
            ShotKind::LlamaSpit => {
                self.advance();
                self.turn(TURN);
                self.velocity = self.velocity.map(|v| v * SPIT_DRAG);
                if !flag(entity, NO_GRAVITY_INDEX) {
                    self.velocity[1] -= SPIT_GRAVITY;
                }
            }
            ShotKind::Rocket => {
                self.float(world);
                if !flag(entity, ANGLED_INDEX) {
                    self.velocity[0] *= ROCKET_SPREAD;
                    self.velocity[2] *= ROCKET_SPREAD;
                    self.velocity[1] += ROCKET_LIFT;
                }
                self.collide(world, scratch);
                self.turn(TURN);
            }
        }
    }

    /// Whether it is in water, and the push of water that flows. What pushes itself and the wind
    /// charges meet the water after their move, the others before it.
    fn float(&mut self, world: &impl CollisionWorld) {
        let [x, y, z] = self.pos;
        let size = self.kind.size();
        let (wet, flow) = water_touch(world, &Aabb::from_feet(x, y, z, size, size));
        self.wet = wet;
        for (v, flow) in self.velocity.iter_mut().zip(flow) {
            *v += flow * FLOW_PUSH;
        }
    }

    fn push(&mut self, power: f64, drag: f64) {
        let speed = length(self.velocity);
        if speed > 0.0 {
            self.velocity = self.velocity.map(|v| (v + v / speed * power) * drag);
        }
    }

    fn advance(&mut self) {
        for (p, v) in self.pos.iter_mut().zip(self.velocity) {
            *p += v;
        }
    }

    /// Moves on, but no further than the block in the way (`b_wall`, the charged skull). The
    /// others fly through until the server removes them (`c_fly`, the spit).
    fn advance_to_block(&mut self, world: &impl CollisionWorld, scratch: &mut Vec<Aabb>) {
        // A speed no server means is not worth a search through that many blocks.
        let near = self.velocity.iter().all(|v| v.abs() <= MAX_STEP);
        let hit = near
            .then(|| raycast_block_in(world, self.pos, self.velocity, 1.0, scratch))
            .flatten();
        match hit {
            Some(hit) => self.pos = hit.hit,
            None => self.advance(),
        }
    }

    /// A rocket's box is held by blocks; its speed stays as it was.
    fn collide(&mut self, world: &impl CollisionWorld, scratch: &mut Vec<Aabb>) {
        let step = self.velocity.map(|v| v.clamp(-MAX_STEP, MAX_STEP));
        if step == [0.0; 3] {
            return;
        }
        let [x, y, z] = self.pos;
        let size = self.kind.size();
        let moved = collide_with(&Aabb::from_feet(x, y, z, size, size), step, world, scratch);
        for (p, moved) in self.pos.iter_mut().zip(moved) {
            *p += moved;
        }
    }

    /// Turns `part` of the way towards the motion.
    fn turn(&mut self, part: f32) {
        let [x, y, z] = self.velocity;
        let sideways = (x * x + z * z).sqrt();
        let to = if matches!(self.kind, ShotKind::LlamaSpit | ShotKind::Rocket) {
            [
                libm::atan2(x, z).to_degrees(),
                libm::atan2(y, sideways).to_degrees(),
            ]
        } else if length(self.velocity) > 0.0 {
            [
                libm::atan2(z, x).to_degrees() + 90.0,
                libm::atan2(sideways, y).to_degrees() - 90.0,
            ]
        } else {
            return;
        };
        for (axis, to) in to.into_iter().enumerate() {
            let to = to as f32;
            let from = unwrap_towards(self.prev_angles[axis], to);
            self.prev_angles[axis] = from;
            self.angles[axis] = from + (to - from) * part;
        }
    }

    /// The pose `t` (0 to 1) of the way from the last tick to the next.
    pub fn sample(&self, t: f32) -> ShotPose {
        let far = f64::from(t);
        let [yaw, pitch] =
            [0, 1].map(|i| self.prev_angles[i] + (self.angles[i] - self.prev_angles[i]) * t);
        ShotPose {
            position: [0, 1, 2].map(|i| self.prev[i] + (self.pos[i] - self.prev[i]) * far),
            yaw,
            pitch,
            age: self.age as f32 + t,
        }
    }
}
