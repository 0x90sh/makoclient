//! Mobs the local player rides and steers in 1.21.11: saddled horses, donkeys, mules and
//! camels (keys and a charged jump), pigs with a carrot on a stick and striders with a warped
//! fungus on a stick (always forward, the rider's look turns them, the item boosts them), and
//! nautiluses (keys that follow the look up and down, and a charged dash).
//!
//! The mount moves on the client like a boat does: it ticks before its rider, reads the rider's
//! keys from the tick before, and its new place goes to the server in Move Vehicle. Every
//! number below is fitted to the real client's recordings in
//! `crates/mako-difftest/traces/1.21.11-ride-mobs` and `1.21.11-ride-mobs-more`
//! (`tests/riding_mobs_1211.rs`); where the Minecraft Wiki has the same number (horse jump
//! `0.4 + 0.4 * power / 90`, the jump bar charge, the strider's lava floor at half a block) it
//! agrees.

use mako_protocol::v774::play::serverbound::MoveVehicle;
use mako_world_v774::Walk;

use crate::aabb::Aabb;
use crate::collision::{
    BlockKind, BlockPhysics, CollisionResult, CollisionWorld, collide_swept, has_collision,
};
use crate::footing;
use crate::math::{cos, floor_double, sin, wrap_degrees_f32};
use crate::player::{Input, MIN_MOVE_SQ, fluid_height_of, water_depth};
use crate::projectile::{FLOW_PUSH, water_touch};
use crate::vehicle::Glide;

const DEG_TO_RAD: f32 = std::f32::consts::PI / 180.0;
const GRAVITY: f64 = 0.08;
/// A float 0.91 widened to double, like the player's drag.
const AIR_DRAG: f32 = 0.91;
/// The block friction `0.21600002 / friction^3` is relative to.
const FRICTION_CUBE_BASE: f32 = 0.21600002;
const FLYING_SPEED_FACTOR: f32 = 0.1;
/// A horse that runs forward while it jumps gets this much push along its heading per unit of
/// jump scale.
const JUMP_PUSH: f32 = 0.4;
/// Camel dash: horizontal push `22.2222 * scale * speed`, vertical `1.4285 * scale * jump`.
const DASH_HORIZONTAL: f32 = 22.2222;
const DASH_VERTICAL: f32 = 1.4285;
/// Ticks until a camel can dash again.
pub const DASH_COOLDOWN_TICKS: u32 = 55;
/// A nautilus (`1.21.11-ride-nautilus`): what a key adds to its speed in a tick in water, what is
/// left of the speed after each, and the same key on land.
const NAUTILUS_SWIM: f32 = 0.0325;
const NAUTILUS_WATER_DRAG: f64 = 0.9;
const NAUTILUS_LAND: f32 = 0.02;
/// Its dash along the rider's look with a full charge, in water and out of it.
const NAUTILUS_DASH: f32 = 1.2;
const NAUTILUS_LAND_DASH: f32 = 0.5;
/// Ticks until it can dash again (`nautilus_rest`: with 40 the charge bar and all six commands
/// come out as recorded, with 39 and 41 they do not; the Minecraft Wiki says 2 seconds).
pub const NAUTILUS_DASH_TICKS: u32 = 40;
/// The share of the way to the rider's yaw that it turns in a tick.
const NAUTILUS_TURN: f32 = 0.5;
const PIG_SPEED_FACTOR: f64 = 0.225;
/// A float, unlike the pig's: only so all 89 boosted ticks of `server_strider_boost` come out.
const STRIDER_SPEED_FACTOR: f64 = 0.55f32 as f64;
const STRIDER_COLD_SPEED_FACTOR: f64 = 0.35f32 as f64;
/// How far above its feet a lava cell holds a strider up.
const LAVA_FLOOR: f64 = 0.5;
const MIN_MOTION: f64 = 0.003;
/// How deep a swimming mob stands in the water before it is pushed up, and the push (a float
/// 0.04).
const WATER_SWIM_THRESHOLD: f64 = 0.4;
const WATER_SWIM_PUSH: f64 = 0.03999999910593033;

/// The entity data index of the boost time of a pig and of a strider.
pub const BOOST_DATA_INDEX: u8 = 17;
/// The entity data index of a strider's "cold" flag (on land it is slower).
pub const STRIDER_COLD_INDEX: u8 = 18;

/// The Player Command action for a charged riding jump (Minecraft Wiki, Java Edition protocol:
/// "Start jump with horse").
pub const COMMAND_START_RIDING_JUMP: i32 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MountKind {
    /// Horse, donkey, mule, skeleton horse and zombie horse.
    Horse,
    Camel,
    Pig,
    Strider,
    /// Flies where the rider looks, with a harness instead of a saddle.
    HappyGhast,
    /// Swims where the rider looks once it is tamed, and dashes.
    Nautilus,
}

impl MountKind {
    pub fn of(entity_type: &str) -> Option<Self> {
        let name = entity_type
            .strip_prefix("minecraft:")
            .unwrap_or(entity_type);
        Some(match name {
            "horse" | "donkey" | "mule" | "skeleton_horse" | "zombie_horse" => Self::Horse,
            "camel" | "camel_husk" => Self::Camel,
            "happy_ghast" => Self::HappyGhast,
            "nautilus" | "zombie_nautilus" => Self::Nautilus,
            "pig" => Self::Pig,
            "strider" => Self::Strider,
            _ => return None,
        })
    }

    /// The item the rider has to hold for the mob to follow them, if any.
    pub fn steering_item(self) -> Option<&'static str> {
        match self {
            Self::Pig => Some("minecraft:carrot_on_a_stick"),
            Self::Strider => Some("minecraft:warped_fungus_on_a_stick"),
            _ => None,
        }
    }

    /// Whether the rider charges a jump (and the jump bar replaces the experience bar).
    pub fn jumps(self) -> bool {
        matches!(self, Self::Horse | Self::Camel | Self::Nautilus)
    }

    /// Where the rider's feet sit above the mob's feet, from the real client (the player's
    /// feet are `attachment - 0.6` above the mount's); the camel seats the rider half a block
    /// forward.
    pub fn seat(self, entity_type: &str) -> (f64, f64) {
        let name = entity_type
            .strip_prefix("minecraft:")
            .unwrap_or(entity_type);
        // The real client keeps these as floats, so the rider's height has their rounding.
        let (up, forward) = match (self, name) {
            (Self::Horse, "donkey") => (1.1125f32, 0.0),
            (Self::Horse, "mule") => (1.2125, 0.0),
            (Self::Horse, "skeleton_horse" | "zombie_horse") => (1.31875, 0.0),
            (Self::HappyGhast, _) => (4.0, 1.7),
            (Self::Horse, _) => (1.44375, 0.0),
            (Self::Camel, _) => (2.0, 0.5),
            (Self::Pig, _) => (0.86875, 0.0),
            (Self::Strider, _) => (1.7, 0.0),
            (Self::Nautilus, _) => (1.1375, 0.0),
        };
        (f64::from(up), forward)
    }
}

/// Where the passenger at `index` of `count` sits on a mob: height over its feet, distance
/// along its heading and to its side (`1.21.11-ride-finish`). `None` for a mob not measured.
pub fn mob_seat(entity_type: &str, index: usize, count: usize) -> Option<(f64, f64, f64)> {
    let name = entity_type
        .strip_prefix("minecraft:")
        .unwrap_or(entity_type);
    match name {
        "llama" | "trader_llama" => return Some((1.37, -0.3, 0.0)),
        _ => {}
    }
    let kind = MountKind::of(name)?;
    let (up, forward) = kind.seat(name);
    Some(match (kind, index) {
        (MountKind::HappyGhast, 1) => (up, 0.0, -forward),
        (MountKind::HappyGhast, 2) => (up, -forward, 0.0),
        (MountKind::HappyGhast, 3) => (up, 0.0, forward),
        (MountKind::Camel, 1) if count > 1 => (up, -0.7, 0.0),
        _ => (up, forward, 0.0),
    })
}

/// The seat of a sitting camel, as the recordings have it.
const CAMEL_SITTING_SEAT: f32 = 0.770_000_1;

/// The server's flag for a horse standing on its hind legs, in entity data index 17.
pub const HORSE_STANDING: u8 = 0x20;
/// The tick after the rider's jump on which the client takes the stand back.
const REAR_TICKS: u32 = 20;

/// A horse standing on its hind legs, which lifts the rider's seat and moves it back
/// (`skeleton_horse_ride`, `zombie_horse_ride`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Rear {
    standing: bool,
    /// Ticks since the rider's own jump stood the horse up.
    since_jump: Option<u32>,
    amount: f32,
    /// What the seat shows: the amount of the tick before.
    shown: f32,
}

impl Rear {
    /// The server changed the standing flag.
    pub fn set(&mut self, standing: bool) {
        self.standing = standing;
    }

    /// Whether the horse stands because the server said so.
    pub fn ordered(&self) -> bool {
        self.standing && self.since_jump.is_none()
    }

    /// The rider let a jump go.
    pub fn jump(&mut self) {
        self.standing = true;
        self.since_jump = Some(0);
    }

    pub fn tick(&mut self) {
        if let Some(ticks) = &mut self.since_jump {
            *ticks += 1;
            if *ticks >= REAR_TICKS {
                self.standing = false;
                self.since_jump = None;
            }
        }
        self.shown = self.amount;
        let s = self.amount;
        self.amount = if self.standing {
            (s + (1.0 - s) * 0.4 + 0.05).min(1.0)
        } else {
            (s + (0.8 * s * s * s - s) * 0.6 - 0.05).max(0.0)
        };
    }

    /// How far the seat is lifted and moved back.
    pub fn seat(&self) -> (f64, f64) {
        let s = f64::from(self.shown);
        (0.15 * s, -0.7 * s)
    }
}

/// Ticks a camel takes to stand up and to sit down.
pub const CAMEL_STAND_TICKS: u32 = 52;
pub const CAMEL_SIT_TICKS: u32 = 40;

/// Whether a camel sits and for how many ticks it has been getting there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Posture {
    pub sitting: bool,
    pub age: u32,
}

impl Posture {
    /// Already `sitting` (or standing) for longer than a change takes.
    pub fn settled(sitting: bool) -> Self {
        Self {
            sitting,
            age: CAMEL_STAND_TICKS + 1,
        }
    }

    pub fn holds_still(self) -> bool {
        self.sitting || self.age < CAMEL_STAND_TICKS
    }

    /// The seat height over the camel's feet on the way up or down (`ride_camel_sit` and the
    /// Minecraft Wiki's timings).
    pub fn seat_up(self) -> f64 {
        // The seat shows the tick before the mount's last one.
        let step = self.age.saturating_sub(1);
        let age = step as f32;
        let part = |from: f32, to: f32, done: f32| from + (to - from) * done.min(1.0);
        let sat = CAMEL_SITTING_SEAT;
        f64::from(match (self.sitting, step) {
            (false, 0..24) => part(sat, 1.508, age / 24.0),
            (false, _) => part(1.508, 2.0, (age - 24.0) / 28.0),
            (true, 0..28) => part(2.0, 1.385, age / 28.0),
            (true, _) => part(1.385, sat, (age - 28.0) / 12.0),
        })
    }
}

/// The attribute values a mob has when the server sends none: the real client's own entity
/// defaults, read from the recordings (`ride_horse_*`, `ride_donkey_*`, `ride_mule_walk`,
/// `ride_camel_*`, `ride_pig_*`, `ride_strider_*`: movement speed, jump strength and the health
/// in entity data 9, which is the full health of a fresh client side mob). A real server only
/// sends the attributes it changed (a saddled horse arrived with the movement speed alone).
/// `None` for a mob not measured (skeleton and zombie horses).
pub fn default_stats(entity_type: &str) -> Option<(MountStats, f32)> {
    let name = entity_type
        .strip_prefix("minecraft:")
        .unwrap_or(entity_type);
    // The client keeps most of these as floats.
    let (float, tall) = (f64::from(0.42f32), 1.5);
    let (speed, jump, step, health) = match name {
        "horse" => (f64::from(0.225f32), 0.7, 1.0, 53.0),
        "donkey" | "mule" => (f64::from(0.175f32), 0.5, 1.0, 53.0),
        "skeleton_horse" => (f64::from(0.2f32), 0.7, 1.0, 15.0),
        "zombie_horse" => (f64::from(0.225f32), 0.7, 1.0, 24.0),
        "camel" | "camel_husk" => (f64::from(0.09f32), float, tall, 32.0),
        "happy_ghast" => (0.05, float, 0.6, 20.0),
        "pig" => (0.25, float, 0.6, 10.0),
        "strider" => (f64::from(0.175f32), float, 0.6, 20.0),
        "nautilus" => (1.0, float, 0.6, 15.0),
        "zombie_nautilus" => (f64::from(1.1f32), float, 0.6, 15.0),
        _ => return None,
    };
    Some((
        MountStats {
            speed,
            jump_strength: jump,
            step_height: step,
        },
        health,
    ))
}

/// The attribute values the mount moves with.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MountStats {
    pub speed: f64,
    pub jump_strength: f64,
    pub step_height: f64,
}

/// What the rider's keys say, from the tick before: the impulses after the 0.98 scaling and the
/// square-movement correction.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct RiderKeys {
    pub forward: f32,
    pub strafe: f32,
    pub jump: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Boost {
    time: i32,
    total: i32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Mount {
    pub kind: MountKind,
    pub position: [f64; 3],
    pub velocity: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub on_ground: bool,
    pub horizontal_collision: bool,
    /// The block it rests on: with a corner still on stone it is not slowed by the honey under its
    /// middle (`horse_honey`, ticks 27 to 29).
    support: Option<[i32; 3]>,
    /// The walk the mount still has to finish toward the place the server gave it before the
    /// rider sat down.
    pub glide: Glide,
    in_lava_at_start: bool,
    /// What a block the mount is stuck in leaves of its next move (`1.21.11-ride-webs`).
    stuck: Option<[f64; 3]>,
    pub width: f32,
    pub height: f32,
    pub stats: MountStats,
    /// The jump scale the rider's last charged jump asked for; it waits for the mount to be
    /// on the ground.
    pending_jump: f32,
    jumping: bool,
    pub rear: Rear,
    /// Ticks until the camel or nautilus can dash again.
    pub dash_cooldown: u32,
    /// The rider sprints: a camel runs.
    pub sprinting: bool,
    /// Set for camels only.
    pub posture: Option<Posture>,
    pub walk: Walk,
    boost: Option<Boost>,
    cold: bool,
    keys: RiderKeys,
    boxes: Vec<Aabb>,
}

impl Mount {
    pub fn new(
        kind: MountKind,
        position: [f64; 3],
        velocity: [f64; 3],
        yaw: f32,
        pitch: f32,
        size: (f32, f32),
        stats: MountStats,
    ) -> Self {
        Self {
            kind,
            position,
            velocity,
            yaw,
            pitch,
            on_ground: false,
            horizontal_collision: false,
            support: None,
            glide: Glide::NONE,
            in_lava_at_start: false,
            stuck: None,
            width: size.0,
            height: size.1,
            stats,
            pending_jump: 0.0,
            jumping: false,
            rear: Rear::default(),
            dash_cooldown: 0,
            sprinting: false,
            posture: None,
            walk: Walk::default(),
            boost: None,
            cold: false,
            keys: RiderKeys::default(),
            boxes: Vec::new(),
        }
    }

    pub fn aabb(&self) -> Aabb {
        let [x, y, z] = self.position;
        Aabb::from_feet(x, y, z, self.width, self.height)
    }

    /// The rider's keys, read when the mount ticks next.
    pub fn set_keys(&mut self, keys: RiderKeys) {
        self.keys = keys;
    }

    pub fn report(&self) -> String {
        format!(
            "{:?} pos {:?} vel {:?} yaw {} on_ground {} cold {} boost {:?} speed {} ridden {}",
            self.kind,
            self.position,
            self.velocity,
            self.yaw,
            self.on_ground,
            self.cold,
            self.boost.map(|boost| (boost.time, boost.total)),
            self.stats.speed,
            self.ridden_speed()
        )
    }

    pub fn move_packet(&self) -> MoveVehicle {
        MoveVehicle {
            position: self.glide.reported(self.position),
            yaw: self.glide.reported_yaw(self.yaw),
            pitch: self.glide.reported_pitch(self.pitch),
            on_ground: self.on_ground,
        }
    }

    /// The rider let go of a charged jump (`power` is the percentage sent to the server).
    pub fn rider_jumped(&mut self, power: i32) {
        if self.kind == MountKind::Horse {
            self.rear.jump();
        }
        // A camel's dash has a lower end, a nautilus' has none: let go one tick after the rest it
        // gets a power of -80 and hardly moves (`nautilus_rest`, tick 206).
        let power = if self.kind == MountKind::Nautilus {
            power
        } else {
            power.max(0)
        };
        self.pending_jump = if power >= 90 {
            1.0
        } else {
            0.4 + 0.4 * power as f32 / 90.0
        };
    }

    /// Whether the rider's jump would do anything now: a camel that dashed has to rest.
    pub fn can_jump(&self) -> bool {
        match self.kind {
            MountKind::Camel => {
                self.dash_cooldown == 0 && !self.posture.is_some_and(Posture::holds_still)
            }
            MountKind::Nautilus => self.dash_cooldown == 0,
            MountKind::Horse => true,
            _ => false,
        }
    }

    /// The server's boost time for a pig or a strider (entity data 17).
    pub fn boost(&mut self, total: i32) {
        self.boost = Some(Boost { time: 0, total });
    }

    /// The strider's cold flag (entity data 18).
    pub fn set_cold(&mut self, cold: bool) {
        self.cold = cold;
    }

    /// The speed the mob walks with: its attribute for horses, scaled for the item-steered ones.
    fn ridden_speed(&self) -> f32 {
        let speed = self.stats.speed;
        let factor = match self.kind {
            MountKind::Camel if self.sprinting && self.dash_cooldown == 0 => {
                return (speed + f64::from(0.1f32)) as f32;
            }
            MountKind::Horse | MountKind::Camel | MountKind::HappyGhast => {
                return speed as f32;
            }
            MountKind::Pig => PIG_SPEED_FACTOR,
            MountKind::Strider if self.cold => STRIDER_COLD_SPEED_FACTOR,
            MountKind::Strider => STRIDER_SPEED_FACTOR,
            MountKind::Nautilus => return NAUTILUS_LAND * speed as f32,
        };
        (speed * factor * f64::from(self.boost_factor())) as f32
    }

    /// All in single precision (every tick of `server_pig_boost` and `server_strider_boost`).
    fn boost_factor(&self) -> f32 {
        self.boost.map_or(1.0, |Boost { time, total }| {
            1.0 + 1.15 * sin(time as f32 / total as f32 * std::f32::consts::PI)
        })
    }

    fn input(&self) -> (f32, f32) {
        match self.kind {
            MountKind::Horse | MountKind::Camel => {
                let mut forward = self.keys.forward;
                if forward <= 0.0 {
                    forward *= 0.25;
                }
                (self.keys.strafe * 0.5, forward)
            }
            MountKind::Pig | MountKind::Strider => (0.0, 1.0),
            MountKind::HappyGhast | MountKind::Nautilus => (self.keys.strafe, self.keys.forward),
        }
    }

    /// One tick. `yaw` and `pitch` are the rider's look; most mounts turn to it at once, and all
    /// hold half the pitch.
    pub fn tick(&mut self, world: &impl CollisionWorld, yaw: f32, pitch: f32) {
        let from = self.position;
        self.rear.tick();
        // A rider who presses forward gets a sitting camel up without waiting for the server.
        if let Some(posture) = &mut self.posture
            && posture.sitting
            && posture.age >= CAMEL_SIT_TICKS
            && self.keys.forward > 0.0
        {
            *posture = Posture {
                sitting: false,
                age: 0,
            };
        }
        let still = self.posture.is_some_and(Posture::holds_still);
        // A horse the server stood up takes no keys until it is down (`horse_hurt`).
        let reared = self.rear.ordered() && self.on_ground && self.pending_jump <= 0.0;
        let (strafe, forward) = if still || reared {
            (0.0, 0.0)
        } else {
            self.input()
        };
        self.in_lava_at_start = self.kind == MountKind::Strider && self.lava_at(world);
        let (width, height) = (self.width, self.height);
        self.glide.step(
            &mut self.position,
            &mut self.yaw,
            &mut self.pitch,
            |[x, y, z]| !has_collision(&Aabb::from_feet(x, y, z, width, height), world),
        );
        // A slow drift stops dead: each part of the motion below 0.003 is dropped before the
        // mob moves (`ride_horse_walk`: the slide after the keys are let go ends at tick 77).
        for part in &mut self.velocity {
            if part.abs() < MIN_MOTION {
                *part = 0.0;
            }
        }
        if let Some(boost) = &mut self.boost {
            let over = boost.time > boost.total;
            boost.time += 1;
            if over {
                self.boost = None;
            }
        }
        if self.kind == MountKind::HappyGhast {
            self.yaw += wrap_degrees_f32(yaw - self.yaw) * 0.08f32;
            self.pitch = pitch * 0.5;
        } else if self.kind == MountKind::Nautilus {
            // Half a turn from -270 ends at 0 and not at -360 (`nautilus_rest`, tick 187).
            self.yaw = (self.yaw + wrap_degrees_f32(yaw - self.yaw) * NAUTILUS_TURN) % 360.0;
            self.pitch = pitch * 0.5;
        } else if !still {
            self.yaw = yaw;
            self.pitch = pitch * 0.5;
        }
        if still && self.on_ground {
            self.velocity[0] = 0.0;
            self.velocity[2] = 0.0;
        }
        if matches!(self.kind, MountKind::Horse | MountKind::Camel) && self.on_ground {
            self.jumping = false;
            if self.pending_jump > 0.0 {
                self.run_jump(world, forward);
            }
            self.pending_jump = 0.0;
        }
        let start = self.aabb();
        match self.kind {
            MountKind::HappyGhast => self.fly(world, pitch),
            MountKind::Nautilus => self.swim(world, yaw, pitch),
            _ => self.travel(world, [strafe, 0.0, forward]),
        }
        let down = self.position[1] < start.min_y;
        self.velocity[1] =
            footing::pushed_by_columns(self.velocity[1], &self.aabb(), &start, down, world);
        self.stuck = footing::grip(&self.aabb(), &start, self.position, false, world);
        self.walk.step(from, self.position);
        // The rest counts down in the tick of the dash too: 54 after it, 0 in the 54th tick
        // after (`getJumpCooldown` in `1.21.11-ride-camel`).
        self.dash_cooldown = self.dash_cooldown.saturating_sub(1);
        if let Some(posture) = &mut self.posture {
            posture.age = posture.age.saturating_add(1);
        }
    }

    /// The motion of this tick's move: what a block the mount is stuck in leaves of it.
    fn held_motion(&mut self) -> [f64; 3] {
        if let Some(grip) = self.stuck {
            for (part, left) in self.velocity.iter_mut().zip(grip) {
                *part *= left;
            }
        }
        self.velocity
    }

    /// How far this mob's walk lifts its rider over the seat.
    pub fn walk_lift(&self) -> f64 {
        if self.kind == MountKind::Strider {
            self.walk.strider_lift()
        } else {
            0.0
        }
    }

    /// The keys as a flying or swimming mount reads them: forward follows the rider's look up
    /// and down, back goes the other way at half strength.
    fn look_input(&self, pitch: f32) -> [f32; 3] {
        let rad = pitch * DEG_TO_RAD;
        let (mut forward, mut up) = (0.0, 0.0);
        if self.keys.forward != 0.0 {
            (forward, up) = (cos(rad), -sin(rad));
            if self.keys.forward < 0.0 {
                forward *= -0.5;
                up *= -0.5;
            }
        }
        [self.keys.strafe, up, forward]
    }

    /// A happy ghast: no gravity, all three axes slow alike.
    fn fly(&mut self, world: &impl CollisionWorld, pitch: f32) {
        let [strafe, mut up, forward] = self.look_input(pitch);
        if self.keys.jump {
            up += 0.5;
        }
        let flying = self.stats.speed as f32;
        let scale = f64::from(3.9f32 * flying);
        let input = [strafe, up, forward].map(|part| f64::from(part) * scale);
        self.move_looking(f64::from(flying * 5.0 / 3.0), input);
        self.glide_through(world, self.step_height().max(1.0), f64::from(0.91f32));
    }

    /// A nautilus: it dashes, then the keys push it along the rider's look. In water it does not
    /// sink; out of it, it falls and walks like any other mob.
    fn swim(&mut self, world: &impl CollisionWorld, yaw: f32, pitch: f32) {
        let wet = water_depth(world, &self.aabb()) > 0.0;
        let speed = self.stats.speed as f32;
        if self.pending_jump > 0.0 && self.dash_cooldown == 0 {
            let full = if wet {
                NAUTILUS_DASH
            } else {
                NAUTILUS_LAND_DASH
            };
            // Only the first product is a float (`zombie_nautilus_swim`, tick 89, speed 1.1).
            let push = f64::from(full * self.pending_jump) * f64::from(speed);
            let look = crate::math::view_vector(yaw, pitch);
            for (v, l) in self.velocity.iter_mut().zip(look) {
                *v += l * push;
            }
            self.dash_cooldown = NAUTILUS_DASH_TICKS;
        }
        self.pending_jump = 0.0;
        let input = self.look_input(pitch);
        if wet {
            self.move_looking(f64::from(NAUTILUS_SWIM * speed), input.map(f64::from));
            self.glide_through(world, self.step_height(), NAUTILUS_WATER_DRAG);
        } else {
            self.travel(world, input);
        }
    }

    fn move_looking(&mut self, speed: f64, input: [f64; 3]) {
        let sq = input.iter().map(|part| part * part).sum::<f64>();
        if sq < 1.0e-7 {
            return;
        }
        // Down to length 1 first and then the speed: the other way round the last bit of the place
        // differs (`nautilus_surface`, tick 123).
        let long = if sq > 1.0 { sq.sqrt() } else { 1.0 };
        let [x, y, z] = input.map(|part| part / long * speed);
        let rad = self.yaw * DEG_TO_RAD;
        let (s, c) = (f64::from(sin(rad)), f64::from(cos(rad)));
        self.velocity[0] += x * c - z * s;
        self.velocity[1] += y;
        self.velocity[2] += z * c + x * s;
    }

    /// Like a player's, a move that is too short leaves it where it is (`nautilus_dash_again`, tick
    /// 153: 3.1e-6 along a wall do not count).
    fn go(&mut self, res: &CollisionResult, wanted: [f64; 3], world: &impl CollisionWorld) {
        let wanted_down = wanted[1] < 0.0;
        let moved = res.dx * res.dx + res.dy * res.dy + res.dz * res.dz;
        let wanted = wanted.iter().map(|part| part * part).sum::<f64>();
        if moved > MIN_MOVE_SQ || wanted - moved < MIN_MOVE_SQ {
            self.position[0] += res.dx;
            self.position[1] += res.dy;
            self.position[2] += res.dz;
        }
        self.horizontal_collision = res.horizontal_collision;
        self.on_ground = res.collided_y && wanted_down;
        if res.collided_x {
            self.velocity[0] = 0.0;
        }
        if res.collided_y {
            self.velocity[1] = 0.0;
        }
        if res.collided_z {
            self.velocity[2] = 0.0;
        }
        // The move out of a block that holds the mount leaves no motion behind.
        if self.stuck.take().is_some() {
            self.velocity = [0.0; 3];
        }
        self.support = footing::support(
            self.support,
            (&self.aabb(), self.position),
            (self.on_ground, self.horizontal_collision),
            [res.dx, res.dz],
            world,
        );
    }

    fn glide_through(&mut self, world: &impl CollisionWorld, step: f64, drag: f64) {
        let [dx, dy, dz] = self.held_motion();
        let start = self.aabb();
        let res = collide_swept(&start, dx, dy, dz, step, self.on_ground, world);
        self.go(&res, [dx, dy, dz], world);
        self.velocity = self.velocity.map(|part| part * drag);
    }

    fn run_jump(&mut self, world: &impl CollisionWorld, forward: f32) {
        let scale = self.pending_jump;
        let jump_factor = self.jump_factor(world);
        // The real client multiplies these in single precision.
        let jump = self.stats.jump_strength as f32;
        match self.kind {
            MountKind::Camel => {
                if self.dash_cooldown > 0 {
                    return;
                }
                let [lx, _, lz] = crate::math::view_vector(self.yaw, self.pitch);
                let len = libm::hypot(lx, lz);
                let push = f64::from(DASH_HORIZONTAL * scale)
                    * self.stats.speed
                    * f64::from(self.speed_factor(world));
                if len >= 1.0e-5 {
                    self.velocity[0] += lx / len * push;
                    self.velocity[2] += lz / len * push;
                }
                self.velocity[1] += f64::from(DASH_VERTICAL * scale)
                    * self.stats.jump_strength
                    * f64::from(jump_factor);
                self.dash_cooldown = DASH_COOLDOWN_TICKS;
                self.jumping = true;
            }
            _ => {
                self.velocity[1] = f64::from(jump * scale * jump_factor);
                self.jumping = true;
                if forward > 0.0 {
                    let rad = self.yaw * DEG_TO_RAD;
                    self.velocity[0] += f64::from(-JUMP_PUSH * sin(rad) * scale);
                    self.velocity[2] += f64::from(JUMP_PUSH * cos(rad) * scale);
                }
            }
        }
    }

    fn block_below(&self, world: &impl CollisionWorld) -> BlockPhysics {
        let [x, y, z] = footing::block_below(self.support, self.position, world);
        world.block_physics(x, y, z)
    }

    fn jump_factor(&self, world: &impl CollisionWorld) -> f32 {
        let here = world.block_physics(
            floor_double(self.position[0]),
            floor_double(self.position[1]),
            floor_double(self.position[2]),
        );
        if here.jump_factor == 1.0 {
            self.block_below(world).jump_factor
        } else {
            here.jump_factor
        }
    }

    fn speed_factor(&self, world: &impl CollisionWorld) -> f32 {
        let here = world.block_physics(
            floor_double(self.position[0]),
            floor_double(self.position[1]),
            floor_double(self.position[2]),
        );
        if here.speed_factor != 1.0 || here.is_liquid() {
            here.speed_factor
        } else {
            self.block_below(world).speed_factor
        }
    }

    /// A pig climbs a whole block under a rider although its attribute says 0.6
    /// (`ride_pig_block`: it steps from y 4 to 5).
    fn step_height(&self) -> f64 {
        if self.kind == MountKind::Pig {
            self.stats.step_height.max(1.0)
        } else {
            self.stats.step_height
        }
    }

    /// A horse or camel with its legs in water swims the way a mob does: the keys push with a
    /// fixed 0.02, the water slows every axis by 0.8 and sinks it a sixteenth of gravity, and
    /// a mob that stands deeper than 0.4 in the water is pushed up by 0.04 after the move
    /// (the depth from where it stood at the start of the tick). Fitted to `1.21.11-ride-water`.
    fn travel_in_water(
        &mut self,
        world: &impl CollisionWorld,
        depth: f64,
        strafe: f32,
        forward: f32,
    ) {
        // Flowing water under the mob pushes it before the keys do (a 3 wide channel, every
        // mount: the steady speed rises by 0.014 / 0.25).
        let (_, flow) = water_touch(world, &self.aabb());
        for (v, f) in self.velocity.iter_mut().zip(flow) {
            *v += f * FLOW_PUSH;
        }
        self.move_relative(f64::from(0.02f32), strafe, forward);
        let falling = self.velocity[1] <= 0.0;
        let [dx, dy, dz] = self.held_motion();
        let start = self.aabb();
        let res = collide_swept(
            &start,
            dx,
            dy,
            dz,
            self.step_height(),
            self.on_ground,
            world,
        );
        self.go(&res, [dx, dy, dz], world);
        let factor = f64::from(self.speed_factor(world));
        self.velocity[0] *= factor;
        self.velocity[2] *= factor;
        let drag = f64::from(0.8f32);
        self.velocity[0] *= drag;
        self.velocity[1] *= drag;
        self.velocity[2] *= drag;
        let sink = GRAVITY / 16.0;
        self.velocity[1] = if falling
            && (self.velocity[1] - 0.005).abs() >= 0.003
            && (self.velocity[1] - sink).abs() < 0.003
        {
            -0.003
        } else {
            self.velocity[1] - sink
        };
        // Horses and camels float up (the real ones kept bobbing at the surface); a pig or a
        // strider only sinks to the bottom and walks along it (`1.21.11-ride-water-more`).
        if depth > WATER_SWIM_THRESHOLD && matches!(self.kind, MountKind::Horse | MountKind::Camel)
        {
            self.velocity[1] += WATER_SWIM_PUSH;
        }
    }

    /// `input` is to the side, up and forward.
    fn travel(&mut self, world: &impl CollisionWorld, input: [f32; 3]) {
        let [strafe, _, forward] = input;
        let depth = water_depth(world, &self.aabb());
        if depth > 0.0 {
            self.travel_in_water(world, depth, strafe, forward);
            return;
        }
        let speed = self.ridden_speed();
        let floor = LavaFloor {
            world,
            feet: self.position[1],
            walks_on_lava: self.kind == MountKind::Strider,
        };
        let friction = if self.on_ground {
            self.block_below(&floor).friction
        } else {
            1.0
        };
        let drag = f64::from(friction * AIR_DRAG);
        let factor = if self.on_ground {
            FRICTION_CUBE_BASE / (friction * friction * friction)
        } else {
            FLYING_SPEED_FACTOR
        };
        let accel = f64::from(speed * factor);
        if self.kind == MountKind::Nautilus {
            self.move_looking(accel, input.map(f64::from));
        } else {
            self.move_relative(accel, strafe, forward);
        }

        let [dx, dy, dz] = self.held_motion();
        let start = self.aabb();
        // With nothing in the way the move goes through whole, even a part of it shorter
        // than the collision epsilon (a camel's dash along an axis, `camel_husk_ride`).
        let tiny = [dx, dy, dz].iter().any(|d| *d != 0.0 && d.abs() < 1.0e-7);
        let res = if tiny && nothing_in(&start.expand_towards(dx, dy, dz), &floor) {
            CollisionResult {
                dx,
                dy,
                dz,
                collided_x: false,
                collided_y: false,
                collided_z: false,
                horizontal_collision: false,
            }
        } else {
            collide_swept(
                &start,
                dx,
                dy,
                dz,
                self.step_height(),
                self.on_ground,
                &floor,
            )
        };
        self.go(&res, [dx, dy, dz], &floor);
        // A mob that was out of the water at the start and ends the move in flowing water is
        // pushed once, after the move and before the tick's drag (`1.21.11-ride-flow`: the
        // horse falling back into the channel on the tick after it left it).
        let (_, flow) = water_touch(world, &self.aabb());
        for (v, f) in self.velocity.iter_mut().zip(flow) {
            *v += f * FLOW_PUSH;
        }
        let factor = f64::from(self.speed_factor(&floor));
        self.velocity[0] *= factor;
        self.velocity[2] *= factor;
        self.velocity[1] -= GRAVITY;
        self.velocity[0] *= drag;
        self.velocity[1] *= 0.9800000190734863;
        self.velocity[2] *= drag;
        if self.kind == MountKind::Strider {
            self.float_on_lava(world);
        }
    }

    /// A strider in lava stands on the half block floor when its feet are above it, and is
    /// pushed up when it sank below.
    fn float_on_lava(&mut self, world: &impl CollisionWorld) {
        if !self.in_lava_at_start {
            return;
        }
        let (x, y, z) = (
            floor_double(self.position[0]),
            floor_double(self.position[1]),
            floor_double(self.position[2]),
        );
        if world.block_physics(x, y, z).kind != BlockKind::Lava {
            return;
        }
        if self.position[1] > f64::from(y) + LAVA_FLOOR - 1.0e-5
            && world.block_physics(x, y + 1, z).kind != BlockKind::Lava
        {
            self.on_ground = true;
        } else {
            for part in &mut self.velocity {
                *part *= 0.5;
            }
            self.velocity[1] += 0.05;
        }
    }

    fn lava_at(&self, world: &impl CollisionWorld) -> bool {
        let (x, y, z) = (
            floor_double(self.position[0]),
            floor_double(self.position[1]),
            floor_double(self.position[2]),
        );
        world.block_physics(x, y, z).kind == BlockKind::Lava
            && f64::from(y) + f64::from(fluid_height_of(world, true, x, y, z))
                >= self.position[1] + 0.001
    }

    fn move_relative(&mut self, speed: f64, strafe: f32, forward: f32) {
        let (mut vx, mut vz) = (f64::from(strafe), f64::from(forward));
        let sq = vx * vx + vz * vz;
        if sq < 1.0e-7 {
            return;
        }
        if sq > 1.0 {
            let len = sq.sqrt();
            vx /= len;
            vz /= len;
        }
        let scale = speed;
        vx *= scale;
        vz *= scale;
        let rad = self.yaw * DEG_TO_RAD;
        let s = f64::from(sin(rad));
        let c = f64::from(cos(rad));
        self.velocity[0] += vx * c - vz * s;
        self.velocity[2] += vz * c + vx * s;
    }
}

/// The world as a strider sees it: a lava source with no lava above holds it up at half a block,
/// as long as its feet are above that.
struct LavaFloor<'a, W> {
    world: &'a W,
    feet: f64,
    walks_on_lava: bool,
}

impl<W: CollisionWorld> CollisionWorld for LavaFloor<'_, W> {
    fn border_walls(&self, body: &Aabb, motion: [f64; 3], out: &mut Vec<Aabb>) {
        self.world.border_walls(body, motion, out);
    }

    fn block_physics(&self, x: i32, y: i32, z: i32) -> BlockPhysics {
        self.world.block_physics(x, y, z)
    }

    fn block_boxes(&self, x: i32, y: i32, z: i32, out: &mut Vec<Aabb>) {
        self.world.block_boxes(x, y, z, out);
        if self.walks_on_lava
            && self.world.block_physics(x, y, z).kind == BlockKind::Lava
            && self.world.block_physics(x, y + 1, z).kind != BlockKind::Lava
            && self.feet > f64::from(y) + LAVA_FLOOR - 1.0e-5
        {
            out.push(Aabb::new(
                f64::from(x),
                f64::from(y),
                f64::from(z),
                f64::from(x) + 1.0,
                f64::from(y) + LAVA_FLOOR,
                f64::from(z) + 1.0,
            ));
        }
    }

    fn is_loaded(&self, chunk_x: i32, chunk_z: i32) -> bool {
        self.world.is_loaded(chunk_x, chunk_z)
    }

    fn fluid_state(&self, x: i32, y: i32, z: i32) -> crate::collision::FluidState {
        self.world.fluid_state(x, y, z)
    }
}

/// The charge of a held jump key, and the commands it sends: pressing starts the count, each
/// tick held raises the scale (`ticks / 10` up to nine, then `0.8 + 0.2 / (ticks - 9)`), and
/// letting go sends the scale as a percentage and starts a ten tick rest. Fitted to
/// `ride_horse_jump` and `ride_horse_full_jump` (held 2, 5, 10, 11, 15, 30 and 40 ticks sent
/// 10, 40, 90, 100, 84, 81 and 80).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct JumpCharge {
    ticks: i32,
    scale: f32,
    was_jumping: bool,
}

impl JumpCharge {
    /// The bar's fill (0 to 1) while charging and during the rest after a jump.
    pub fn scale(&self) -> f32 {
        self.scale
    }

    pub fn charging(&self) -> bool {
        self.was_jumping
    }

    /// One rider tick. Returns the percentage to send when the key was just let go.
    ///
    /// While the mount cannot jump (a camel resting from its dash, or not yet saddled on the
    /// client) the charge is held at its post-release state: the count stays at -10, the bar
    /// at 0, nothing is sent, and a key pressed in that time still counts as held. The tick
    /// the rest ends the count starts from -10 and rises by two (the rest and the held
    /// charge both count): a key held through the end of the rest charges -0.8, -0.6, ... 0.0,
    /// 0.1 ..., a key released at the first free tick sends 0, one released a tick later -80
    /// (`1.21.11-ride-camel`: `ride_camel_cd3`, `cd4`, `cd5`, `cd7`, `hold`, `taps`, `tap1`,
    /// `edge`, the jump bar every tick).
    pub fn tick(&mut self, jump_held: bool, can_jump: bool) -> Option<i32> {
        if !can_jump {
            self.ticks = -10;
            self.scale = 0.0;
            self.was_jumping = jump_held;
            return None;
        }
        let mut sent = None;
        if self.ticks < 0 {
            self.ticks += 1;
            if self.ticks == 0 {
                self.scale = 0.0;
            }
        }
        if self.was_jumping && !jump_held {
            self.ticks = -10;
            sent = Some((self.scale * 100.0).floor() as i32);
        } else if !self.was_jumping && jump_held {
            self.ticks = 0;
            self.scale = 0.0;
        } else if self.was_jumping {
            self.ticks += 1;
            self.scale = if self.ticks < 10 {
                self.ticks as f32 * 0.1
            } else {
                0.8 + 2.0 / (self.ticks - 9) as f32 * 0.1
            };
        }
        self.was_jumping = jump_held;
        sent
    }
}

/// The keys a rider's mount reads: the 0.98 scaling and the square-movement correction a walking
/// player gets, from the keys held.
pub fn rider_keys(input: Input) -> RiderKeys {
    let (forward, strafe) = crate::player::move_impulses(input);
    RiderKeys {
        forward,
        strafe,
        jump: input.jump,
    }
}

/// Whether no block shape reaches into `area`.
fn nothing_in(area: &Aabb, world: &impl CollisionWorld) -> bool {
    if !area.is_searchable() {
        return false;
    }
    let cells = |low: f64, high: f64| floor_double(low) - 1..=floor_double(high) + 1;
    let mut boxes = Vec::new();
    for x in cells(area.min_x, area.max_x) {
        for y in cells(area.min_y, area.max_y) {
            for z in cells(area.min_z, area.max_z) {
                world.block_boxes(x, y, z, &mut boxes);
            }
        }
    }
    !boxes.iter().any(|block| block.intersects(area))
}
