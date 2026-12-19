//! Client-side motion smoothing for tracked entities: network updates arrive at
//! up to 20 Hz while frames render far faster, so positions and rotations are
//! stepped over three ticks (matching vanilla) and sampled with partial ticks.

use mako_protocol::v774::metadata::EntityDataValue;
use rustc_hash::FxHashMap;

use crate::entities::{Entity, EntityStore};

pub const TICK_SECONDS: f64 = 0.05;

const LERP_STEPS: u32 = 3;
const SWING_TICKS: i32 = 6;
const HURT_TICKS: i32 = 10;
/// The living-entity health entry of the entity data.
const HEALTH_INDEX: u8 = 9;
const MAX_CATCH_UP_TICKS: u32 = 10;
/// How far the head may turn from the body, and the head turn that counts as a new rest.
pub const HEAD_LIMIT: f32 = 75.0;
/// The head limit of players and mannequins.
pub const AVATAR_HEAD_LIMIT: f32 = 50.0;
const HEAD_STABLE_TURN: f32 = 15.0;
const HEAD_STABLE_TICKS: u32 = 10;
/// The squared horizontal step from which the body counts the entity as moving (single precision).
const BODY_TURN: f32 = 0.3;
const MOVING_SQ_BODY: f32 = 2.5000003e-7;
const MOVING_SQ: f64 = 0.0025;
/// The pose entity data index and the swimming pose id.
const POSE_INDEX: u8 = 6;
const POSE_SWIMMING: i32 = 3;
/// How far the swim lean moves each tick (toward 1 while swimming, toward 0 otherwise).
pub const SWIM_LEAN_STEP: f32 = 0.09;

pub fn wrap_degrees(angle: f32) -> f32 {
    let a = angle % 360.0;
    if a >= 180.0 {
        a - 360.0
    } else if a < -180.0 {
        a + 360.0
    } else {
        a
    }
}

/// Vanilla's `Mth.wrapDegrees(double)`.
fn wrap_degrees_f64(angle: f64) -> f64 {
    let mut a = angle % 360.0;
    if a >= 180.0 {
        a -= 360.0;
    }
    if a < -180.0 {
        a += 360.0;
    }
    a
}

/// One interpolation step toward `to` with `steps` left: the real client moves a double by a
/// fraction `1 / steps` of what is left and stores the result as a float (`interp_1211`).
fn step_angle(from: f32, to: f32, steps: u32) -> f32 {
    let delta = 1.0 / f64::from(steps);
    (f64::from(from) + delta * wrap_degrees_f64(f64::from(to) - f64::from(from))) as f32
}

/// Turns `value` just far enough that it is within `max` degrees of `reference`.
fn rotate_if_necessary(value: f32, reference: f32, max: f32) -> f32 {
    let diff = wrap_degrees(value - reference);
    value - (diff - diff.clamp(-max, max))
}

fn nearest_turn(mut previous: f32, now: f32) -> f32 {
    while now - previous < -180.0 {
        previous -= 360.0;
    }
    while now - previous >= 180.0 {
        previous += 360.0;
    }
    previous
}

fn lerp_angle(from: f32, to: f32, t: f32) -> f32 {
    from + wrap_degrees(to - from) * t
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EntityPose {
    pub position: [f64; 3],
    pub body_yaw: f32,
    pub head_yaw: f32,
    pub pitch: f32,
    pub limb_swing: f32,
    pub limb_amount: f32,
    pub age: f32,
    pub swing: f32,
    /// The swing uses the off hand (Animate action 3), so the other arm moves.
    pub swing_off_hand: bool,
    pub hurt: bool,
    /// The swim lean, 0 (upright) to 1 (fully leant), blended by the partial tick.
    pub swim: f32,
}

/// The tick values behind a pose, with the previous tick's: the entity's own rotation, head and body
/// yaw, as the real client keeps them (`yRot`, `yRotO`, `yHeadRot`, `yBodyRot` and so on).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RawMotion {
    pub yaw: f32,
    pub prev_yaw: f32,
    pub pitch: f32,
    pub prev_pitch: f32,
    pub head_yaw: f32,
    pub prev_head_yaw: f32,
    pub body_yaw: f32,
    pub prev_body_yaw: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MotionEvent {
    Swing,
    SwingOffHand,
    Hurt,
}

impl MotionEvent {
    /// The event an Animate action starts (0 swings the main hand, 3 the off hand).
    pub const fn from_animation(animation: u8) -> Option<Self> {
        match animation {
            0 => Some(Self::Swing),
            3 => Some(Self::SwingOffHand),
            _ => None,
        }
    }
}

/// The swing fields of one entity as the real client keeps them (`swinging`, `swingTime`,
/// `swingingArm`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SwingState {
    pub swinging: bool,
    pub ticks: i32,
    pub off_hand: bool,
}

/// What differs between entity types in how the real client moves them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MotionRules {
    /// How far the head may turn from the body.
    pub head_limit: f32,
    /// Whether the swing timer advances. The real client only counts a swing down for the
    /// entities whose per-tick update calls it (players and the hostile mobs); every other living
    /// entity keeps `swingTime` at -1 after an Animate packet and never draws the swing.
    pub ticks_swing: bool,
}

impl MotionRules {
    pub const DEFAULT: Self = Self {
        head_limit: HEAD_LIMIT,
        ticks_swing: true,
    };
}

/// The rules of an entity type by its registry name.
pub fn motion_rules(name: &str) -> MotionRules {
    MotionRules {
        head_limit: if matches!(name, "minecraft:player" | "minecraft:mannequin") {
            AVATAR_HEAD_LIMIT
        } else {
            HEAD_LIMIT
        },
        ticks_swing: !STILL_SWING_TYPES.contains(&name),
    }
}

/// Entity types whose swing the real client never counts down (measured: after an Animate
/// packet `swingTime` stays -1; `swing_types` and `swing_empty_hands` traces). All 29 hostile
/// types measured (zombie, husk, drowned, skeletons, creeper, spiders, enderman, witch, illagers,
/// vex, blaze, piglins, warden, ...) do count down, so a type missing from here does too.
const STILL_SWING_TYPES: &[&str] = &[
    "minecraft:allay",
    "minecraft:armor_stand",
    "minecraft:bat",
    "minecraft:cat",
    "minecraft:chicken",
    "minecraft:cow",
    "minecraft:ghast",
    "minecraft:hoglin",
    "minecraft:horse",
    "minecraft:iron_golem",
    "minecraft:magma_cube",
    "minecraft:mannequin",
    "minecraft:phantom",
    "minecraft:pig",
    "minecraft:rabbit",
    "minecraft:sheep",
    "minecraft:slime",
    "minecraft:snow_golem",
    "minecraft:villager",
    "minecraft:wandering_trader",
    "minecraft:wolf",
];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Motion {
    uuid: u128,
    seen: ([f64; 3], f32, f32),
    target: [f64; 3],
    target_yaw: f32,
    target_pitch: f32,
    steps: u32,
    seen_head: f32,
    target_head: f32,
    head_steps: u32,
    last_stable_head: f32,
    head_stable: u32,
    head_limit: f32,
    pos: [f64; 3],
    prev_pos: [f64; 3],
    yaw: f32,
    prev_yaw: f32,
    pitch: f32,
    prev_pitch: f32,
    head_yaw: f32,
    prev_head_yaw: f32,
    body_yaw: f32,
    prev_body_yaw: f32,
    limb_swing: f32,
    limb_amount: f32,
    prev_limb_amount: f32,
    ticks_swing: bool,
    swinging: bool,
    swing_off_hand: bool,
    swing_ticks: i32,
    swing: f32,
    prev_swing: f32,
    hurt_time: i32,
    death_time: i32,
    age: u32,
    swim: f32,
    prev_swim: f32,
}

impl Motion {
    pub fn new(entity: &Entity) -> Self {
        Self {
            uuid: entity.uuid,
            seen: (entity.position, entity.yaw, entity.pitch),
            target: entity.position,
            target_yaw: entity.yaw,
            target_pitch: entity.pitch,
            steps: 0,
            seen_head: entity.head_yaw,
            target_head: entity.head_yaw,
            head_steps: 0,
            last_stable_head: entity.head_yaw,
            head_stable: 0,
            head_limit: HEAD_LIMIT,
            pos: entity.position,
            prev_pos: entity.position,
            yaw: entity.yaw,
            prev_yaw: entity.yaw,
            pitch: entity.pitch,
            prev_pitch: entity.pitch,
            head_yaw: entity.head_yaw,
            prev_head_yaw: entity.head_yaw,
            body_yaw: entity.yaw,
            prev_body_yaw: entity.yaw,
            limb_swing: 0.0,
            limb_amount: 0.0,
            prev_limb_amount: 0.0,
            ticks_swing: true,
            swinging: false,
            swing_off_hand: false,
            swing_ticks: 0,
            swing: 0.0,
            prev_swing: 0.0,
            hurt_time: 0,
            death_time: 0,
            age: 0,
            swim: 0.0,
            prev_swim: 0.0,
        }
    }

    fn apply_rules(&mut self, rules: MotionRules) {
        self.head_limit = rules.head_limit;
        self.ticks_swing = rules.ticks_swing;
    }

    pub fn event(&mut self, event: MotionEvent) {
        match event {
            MotionEvent::Swing | MotionEvent::SwingOffHand => {
                if !self.swinging || self.swing_ticks >= SWING_TICKS / 2 || self.swing_ticks < 0 {
                    self.swing_ticks = -1;
                    self.swinging = true;
                    self.swing_off_hand = event == MotionEvent::SwingOffHand;
                }
            }
            MotionEvent::Hurt => self.hurt_time = HURT_TICKS,
        }
    }

    pub fn tick(&mut self, entity: &Entity) {
        let seen = (entity.position, entity.yaw, entity.pitch);
        if seen != self.seen {
            self.seen = seen;
            self.target = entity.position;
            self.target_yaw = entity.yaw;
            self.target_pitch = entity.pitch;
            self.steps = LERP_STEPS;
        }

        if entity.head_yaw != self.seen_head {
            self.seen_head = entity.head_yaw;
            self.target_head = entity.head_yaw;
            self.head_steps = LERP_STEPS;
        }

        self.prev_pos = self.pos;
        self.prev_yaw = self.yaw;
        self.prev_pitch = self.pitch;
        self.prev_head_yaw = self.head_yaw;
        self.prev_body_yaw = self.body_yaw;
        self.prev_limb_amount = self.limb_amount;
        self.prev_swing = self.swing;
        self.prev_swim = self.swim;
        // The lean follows the pose in entity data (index 6) only, never the flags byte.
        let swimming = matches!(
            entity.metadata.get(&POSE_INDEX),
            Some(EntityDataValue::Pose(POSE_SWIMMING))
        );
        self.swim = if swimming {
            (self.swim + SWIM_LEAN_STEP).min(1.0)
        } else {
            (self.swim - SWIM_LEAN_STEP).max(0.0)
        };

        if self.steps > 0 {
            let delta = 1.0 / f64::from(self.steps);
            for (p, t) in self.pos.iter_mut().zip(self.target) {
                *p += (t - *p) * delta;
            }
            self.yaw = step_angle(self.yaw, self.target_yaw, self.steps) % 360.0;
            self.pitch = (f64::from(self.pitch)
                + delta * (f64::from(self.target_pitch) - f64::from(self.pitch)))
                as f32;
            self.pitch %= 360.0;
            self.steps -= 1;
        }
        if self.head_steps > 0 {
            self.head_yaw = step_angle(self.head_yaw, self.target_head, self.head_steps);
            self.head_steps -= 1;
        }

        if self.ticks_swing {
            if self.swinging {
                self.swing_ticks += 1;
                if self.swing_ticks >= SWING_TICKS {
                    self.swing_ticks = 0;
                    self.swinging = false;
                }
            } else {
                self.swing_ticks = 0;
            }
            self.swing = self.swing_ticks as f32 / SWING_TICKS as f32;
        }

        let dx = self.pos[0] - self.prev_pos[0];
        let dz = self.pos[2] - self.prev_pos[2];
        let moved_sq = dx * dx + dz * dz;

        self.turn_body(moved_sq, dx, dz);
        // The previous angles are moved by whole turns to sit within half a turn of the
        // new ones, so a blend between them never spins the long way round.
        self.prev_yaw = nearest_turn(self.prev_yaw, self.yaw);
        self.prev_pitch = nearest_turn(self.prev_pitch, self.pitch);
        self.prev_head_yaw = nearest_turn(self.prev_head_yaw, self.head_yaw);
        self.prev_body_yaw = nearest_turn(self.prev_body_yaw, self.body_yaw);

        let speed = ((moved_sq.sqrt() * 4.0) as f32).min(1.0);
        self.limb_amount += (speed - self.limb_amount) * 0.4;
        self.limb_swing += self.limb_amount;

        if self.hurt_time > 0 {
            self.hurt_time -= 1;
        }
        // A living entity whose health (entity data 9) is zero or less keeps flashing red while
        // the server lets it lie there: the real client counts its death time up every tick.
        if matches!(entity.metadata.get(&HEALTH_INDEX), Some(EntityDataValue::Float(health)) if *health <= 0.0)
        {
            self.death_time = self.death_time.saturating_add(1);
        }
        self.age = self.age.wrapping_add(1);
    }

    /// The body follows the head the way the real client turns it (`interp_1211`): a moving
    /// entity faces where it looks and its head may stray 75 degrees; a standing one keeps its
    /// body until the head has turned 15 degrees from where it last rested, then lets the body
    /// trail 75 degrees behind, and after ten still ticks pulls the body round to the head over
    /// another ten.
    fn turn_body(&mut self, moved_sq: f64, dx: f64, dz: f64) {
        if self.head_limit == AVATAR_HEAD_LIMIT {
            // Players and mannequins turn the body toward where they walk and let it trail
            // the look by at most 50 degrees (`mannequin_spin`).
            let mut facing = self.body_yaw;
            if moved_sq > MOVING_SQ {
                facing = (dz.atan2(dx).to_degrees() - 90.0) as f32;
            }
            if self.swing > 0.0 {
                facing = self.yaw;
            }
            self.body_yaw += wrap_degrees(facing - self.body_yaw) * BODY_TURN;
            self.body_yaw = rotate_if_necessary(self.body_yaw, self.yaw, AVATAR_HEAD_LIMIT);
            return;
        }
        if moved_sq > f64::from(MOVING_SQ_BODY) || self.swing > 0.0 {
            self.body_yaw = self.yaw;
            self.head_yaw = rotate_if_necessary(self.head_yaw, self.body_yaw, self.head_limit);
            self.last_stable_head = self.head_yaw;
            self.head_stable = 0;
        } else if (self.head_yaw - self.last_stable_head).abs() > HEAD_STABLE_TURN {
            self.head_stable = 0;
            self.last_stable_head = self.head_yaw;
            self.body_yaw = rotate_if_necessary(self.body_yaw, self.head_yaw, self.head_limit);
        } else {
            self.head_stable += 1;
            if self.head_stable > HEAD_STABLE_TICKS {
                let ramp = ((self.head_stable - HEAD_STABLE_TICKS) as f32 / 10.0).clamp(0.0, 1.0);
                self.body_yaw = rotate_if_necessary(
                    self.body_yaw,
                    self.head_yaw,
                    self.head_limit * (1.0 - ramp),
                );
            }
        }
    }

    pub fn raw(&self) -> RawMotion {
        RawMotion {
            yaw: self.yaw,
            prev_yaw: self.prev_yaw,
            pitch: self.pitch,
            prev_pitch: self.prev_pitch,
            head_yaw: self.head_yaw,
            prev_head_yaw: self.prev_head_yaw,
            body_yaw: self.body_yaw,
            prev_body_yaw: self.prev_body_yaw,
        }
    }

    /// The swing fields and the hurt countdown the real client keeps (`swinging`, `swingTime`,
    /// `swingingArm`, `hurtTime`).
    pub fn swing_state(&self) -> SwingState {
        SwingState {
            swinging: self.swinging,
            ticks: self.swing_ticks,
            off_hand: self.swing_off_hand,
        }
    }

    pub fn hurt_time(&self) -> i32 {
        self.hurt_time
    }

    /// Ticks since the entity's health went to zero (0 while it lives).
    pub fn death_time(&self) -> i32 {
        self.death_time
    }

    pub fn sample(&self, t: f32) -> EntityPose {
        let lerp = |a: f64, b: f64| a + (b - a) * f64::from(t);
        let body_yaw = lerp_angle(self.prev_body_yaw, self.body_yaw, t);
        let head_yaw = lerp_angle(self.prev_head_yaw, self.head_yaw, t);
        let mut swing_delta = self.swing - self.prev_swing;
        if swing_delta < 0.0 {
            swing_delta += 1.0;
        }
        let limb_amount =
            (self.prev_limb_amount + (self.limb_amount - self.prev_limb_amount) * t).min(1.0);
        EntityPose {
            position: [
                lerp(self.prev_pos[0], self.pos[0]),
                lerp(self.prev_pos[1], self.pos[1]),
                lerp(self.prev_pos[2], self.pos[2]),
            ],
            body_yaw,
            head_yaw: wrap_degrees(head_yaw - body_yaw),
            pitch: self.prev_pitch + (self.pitch - self.prev_pitch) * t,
            limb_swing: self.limb_swing - self.limb_amount * (1.0 - t),
            limb_amount,
            age: self.age as f32 + t,
            swing: self.prev_swing + swing_delta * t,
            swing_off_hand: self.swing_off_hand,
            hurt: self.hurt_time > 0 || self.death_time > 0,
            swim: self.prev_swim + (self.swim - self.prev_swim) * t,
        }
    }
}

#[derive(Debug, Default)]
pub struct Motions {
    accumulator: f64,
    motions: FxHashMap<i32, Motion>,
}

impl Motions {
    pub fn clear(&mut self) {
        self.motions.clear();
        self.accumulator = 0.0;
    }

    pub fn track(&mut self, entities: &EntityStore) {
        self.track_with(entities, |_| HEAD_LIMIT);
    }

    /// Like `track`, with each entity's head limit (players and mannequins turn their heads
    /// 50 degrees from the body, everything else 75).
    pub fn track_with(&mut self, entities: &EntityStore, head_limit: impl Fn(&Entity) -> f32) {
        self.track_rules(entities, |entity| MotionRules {
            head_limit: head_limit(entity),
            ..MotionRules::DEFAULT
        });
    }

    /// Like `track`, with each entity's rules (`motion_rules` by type name).
    pub fn track_rules(&mut self, entities: &EntityStore, rules: impl Fn(&Entity) -> MotionRules) {
        self.motions.retain(|id, _| entities.get(*id).is_some());
        for entity in entities.iter() {
            let motion = self.motions.entry(entity.id).or_insert_with(|| {
                let mut motion = Motion::new(entity);
                motion.apply_rules(rules(entity));
                motion
            });
            if motion.uuid != entity.uuid {
                *motion = Motion::new(entity);
                motion.apply_rules(rules(entity));
            }
        }
    }

    pub fn event(&mut self, id: i32, event: MotionEvent) {
        if let Some(motion) = self.motions.get_mut(&id) {
            motion.event(event);
        }
    }

    pub fn advance(&mut self, dt: f32, entities: &EntityStore) {
        self.accumulator += f64::from(dt.max(0.0));
        let mut ticks = 0;
        while self.accumulator >= TICK_SECONDS {
            self.accumulator -= TICK_SECONDS;
            ticks += 1;
            if ticks > MAX_CATCH_UP_TICKS {
                self.accumulator = 0.0;
                break;
            }
            for (id, motion) in &mut self.motions {
                if let Some(entity) = entities.get(*id) {
                    motion.tick(entity);
                }
            }
        }
    }

    pub fn partial(&self) -> f32 {
        (self.accumulator / TICK_SECONDS).clamp(0.0, 1.0) as f32
    }

    pub fn get(&self, id: i32) -> Option<&Motion> {
        self.motions.get(&id)
    }

    pub fn sample(&self, id: i32) -> Option<EntityPose> {
        self.motions.get(&id).map(|m| m.sample(self.partial()))
    }

    #[cfg(test)]
    pub fn tracked_len(&self) -> usize {
        self.motions.len()
    }
}

#[cfg(test)]
mod tests {
    use mako_protocol::v774::entities::LpVec3;
    use mako_protocol::v774::entities::clientbound::{
        MoveEntityPos, MoveEntityPosRot, RemoveEntities, SpawnEntity,
    };

    use super::*;

    fn spawn(id: i32, uuid: u128, x: f64, y: f64, z: f64, yaw: i8) -> SpawnEntity {
        SpawnEntity {
            entity_id: id,
            uuid,
            kind: 55,
            position: [x, y, z],
            velocity: LpVec3([0.0; 3]),
            pitch: 0,
            yaw,
            head_yaw: yaw,
            data: 0,
        }
    }

    fn advance_ticks(motions: &mut Motions, store: &EntityStore, ticks: u32) {
        for _ in 0..ticks {
            motions.advance(TICK_SECONDS as f32, store);
        }
    }

    #[test]
    fn tracks_spawn_update_destroy_and_id_reuse() {
        let mut store = EntityStore::new();
        let mut motions = Motions::default();
        store.spawn(&spawn(5, 100, 0.0, 64.0, 0.0, 0));
        motions.track(&store);
        assert_eq!(motions.tracked_len(), 1);
        let pose = motions.sample(5).unwrap();
        assert_eq!(pose.position, [0.0, 64.0, 0.0]);

        assert!(store.move_rel(&MoveEntityPos {
            entity_id: 5,
            dx: 3 * 4096,
            dy: 0,
            dz: 0,
            on_ground: true,
        }));
        advance_ticks(&mut motions, &store, 3);
        assert_eq!(motions.get(5).unwrap().pos[0], 3.0);

        store.remove(&RemoveEntities {
            entity_ids: vec![5],
        });
        motions.track(&store);
        assert!(motions.sample(5).is_none());
        assert_eq!(motions.tracked_len(), 0);

        store.spawn(&spawn(5, 200, 10.0, 64.0, 10.0, 0));
        motions.track(&store);
        let pose = motions.sample(5).unwrap();
        assert_eq!(pose.position, [10.0, 64.0, 10.0]);
        assert!(pose.age < 1.0);
    }

    #[test]
    fn moves_to_a_new_position_in_three_ticks() {
        let mut store = EntityStore::new();
        store.spawn(&spawn(7, 1, 0.0, 64.0, 0.0, 0));
        let mut motions = Motions::default();
        motions.track(&store);

        assert!(store.move_rel(&MoveEntityPos {
            entity_id: 7,
            dx: 3 * 4096,
            dy: 0,
            dz: 0,
            on_ground: false,
        }));
        let mut xs = Vec::new();
        for _ in 0..4 {
            motions.advance(TICK_SECONDS as f32, &store);
            xs.push(motions.get(7).unwrap().pos[0]);
        }
        assert_eq!(xs, vec![1.0, 2.0, 3.0, 3.0]);
    }

    #[test]
    fn samples_between_ticks_with_partial_time() {
        let mut store = EntityStore::new();
        store.spawn(&spawn(7, 1, 0.0, 64.0, 0.0, 0));
        let mut motions = Motions::default();
        motions.track(&store);
        assert!(store.move_rel(&MoveEntityPos {
            entity_id: 7,
            dx: 6 * 4096,
            dy: 0,
            dz: 0,
            on_ground: false,
        }));
        motions.advance(TICK_SECONDS as f32, &store);
        motions.advance(TICK_SECONDS as f32 * 0.5, &store);
        let pose = motions.sample(7).unwrap();
        assert!((pose.position[0] - 1.0).abs() < 1e-9, "{pose:?}");
        assert!(pose.age > 1.0 && pose.age < 2.0, "{pose:?}");
    }

    #[test]
    fn yaw_lerp_takes_the_short_way_around() {
        assert_eq!(wrap_degrees(190.0), -170.0);
        assert_eq!(wrap_degrees(-190.0), 170.0);
        assert_eq!(wrap_degrees(180.0), -180.0);
        assert_eq!(wrap_degrees(-180.0), -180.0);
        assert_eq!(wrap_degrees(725.0), 5.0);
        assert_eq!(lerp_angle(170.0, -170.0, 0.5), 180.0);

        let mut store = EntityStore::new();
        store.spawn(&spawn(7, 1, 0.0, 64.0, 0.0, 120));
        let mut motions = Motions::default();
        motions.track(&store);
        assert!(store.move_rel_rot(&MoveEntityPosRot {
            entity_id: 7,
            dx: 0,
            dy: 0,
            dz: 0,
            yaw: -120,
            pitch: 0,
            on_ground: false,
        }));
        motions.advance(TICK_SECONDS as f32, &store);
        assert!((motions.get(7).unwrap().yaw - 176.25).abs() < 1e-4);
        advance_ticks(&mut motions, &store, 2);
        // The recorded client keeps the angle in 0..360 after the lerp (`1.21.11-interp`).
        assert!((motions.get(7).unwrap().yaw - 191.25).abs() < 1e-4);
    }

    #[test]
    fn walking_builds_up_limb_swing_and_turns_the_body() {
        let mut store = EntityStore::new();
        store.spawn(&spawn(7, 1, 0.0, 64.0, 0.0, 0));
        let mut motions = Motions::default();
        motions.track(&store);
        for _ in 0..20 {
            assert!(store.move_rel(&MoveEntityPos {
                entity_id: 7,
                dx: -7 * 4096 / 10,
                dy: 0,
                dz: 0,
                on_ground: true,
            }));
            motions.advance(TICK_SECONDS as f32, &store);
        }
        let pose = motions.get(7).unwrap().sample(1.0);
        assert!(pose.limb_amount > 0.5, "{pose:?}");
        assert!(pose.limb_swing > 2.0);
        // A moving mob's body follows its yaw (measured, `pig_walk`), here 0.
        assert!(pose.body_yaw.abs() < 1e-4, "{pose:?}");
        advance_ticks(&mut motions, &store, 40);
        assert!(motions.get(7).unwrap().sample(1.0).limb_amount < 0.01);
    }

    #[test]
    fn swing_runs_six_ticks_and_hurt_flashes_ten() {
        let mut store = EntityStore::new();
        store.spawn(&spawn(7, 1, 0.0, 64.0, 0.0, 0));
        let mut motions = Motions::default();
        motions.track(&store);
        motions.event(7, MotionEvent::Swing);
        motions.event(7, MotionEvent::Hurt);
        motions.event(999, MotionEvent::Swing);
        let expected = [0.0, 1.0 / 6.0, 2.0 / 6.0, 0.5, 4.0 / 6.0, 5.0 / 6.0, 1.0];
        for want in expected {
            motions.advance(TICK_SECONDS as f32, &store);
            let swing = motions.get(7).unwrap().sample(1.0).swing;
            assert!((swing - want).abs() < 1e-4, "{swing} vs {want}");
        }
        assert!(motions.sample(7).unwrap().hurt);
        advance_ticks(&mut motions, &store, 3);
        assert!(!motions.sample(7).unwrap().hurt);
    }

    #[test]
    fn catch_up_is_capped() {
        let mut store = EntityStore::new();
        store.spawn(&spawn(7, 1, 0.0, 64.0, 0.0, 0));
        let mut motions = Motions::default();
        motions.track(&store);
        motions.advance(10.0, &store);
        assert!(motions.partial() < 1.0);
        assert_eq!(motions.sample(7).unwrap().age, 10.0 + motions.partial());
    }

    #[test]
    fn swim_lean_moves_nine_hundredths_a_tick_by_the_pose_alone() {
        use mako_protocol::v774::metadata::{EntityDataEntry, clientbound::SetEntityData};
        let mut store = EntityStore::new();
        let mut motions = Motions::default();
        store.spawn(&spawn(5, 100, 0.0, 64.0, 0.0, 0));
        motions.track(&store);
        let pose = |id| SetEntityData {
            entity_id: 5,
            entries: vec![EntityDataEntry {
                index: 6,
                value: EntityDataValue::Pose(id),
            }],
        };
        let lean = |motions: &Motions| motions.get(5).unwrap().swim;
        advance_ticks(&mut motions, &store, 3);
        assert_eq!(lean(&motions), 0.0);
        assert!(store.apply_metadata(&pose(3)));
        advance_ticks(&mut motions, &store, 1);
        assert!((lean(&motions) - 0.09).abs() < 1e-6);
        advance_ticks(&mut motions, &store, 10);
        assert!(
            (lean(&motions) - 0.99).abs() < 1e-5,
            "11 ticks: {}",
            lean(&motions)
        );
        advance_ticks(&mut motions, &store, 1);
        assert_eq!(lean(&motions), 1.0);
        // Another pose takes it back down at the same pace.
        assert!(store.apply_metadata(&pose(5)));
        advance_ticks(&mut motions, &store, 1);
        assert!((lean(&motions) - 0.91).abs() < 1e-5);
        advance_ticks(&mut motions, &store, 11);
        assert_eq!(lean(&motions), 0.0);
    }

    #[test]
    fn tracks_entities_of_any_kind() {
        let mut store = EntityStore::new();
        store.spawn(&spawn(7, 1, 0.0, 64.0, 0.0, 0));
        let mut motions = Motions::default();
        motions.track(&store);
        store.spawn(&SpawnEntity {
            kind: 999999,
            ..spawn(8, 2, 1.0, 64.0, 1.0, 0)
        });
        motions.track(&store);
        assert!(motions.sample(8).is_some());
        assert_eq!(motions.tracked_len(), 2);
    }
}
