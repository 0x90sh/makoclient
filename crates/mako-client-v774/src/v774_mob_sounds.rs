//! The sounds mobs make on the client alone, without a packet: bees, guardians, blazes, breezes,
//! phantoms, sniffers, wardens, ender dragons and what the player rides (`1.21.11-mob-noises`, run
//! 52216255206, `1.21.11-mob-sounds`, run 52305178140, `1.21.11-dragon-sounds`, run
//! 52332745507, and `1.21.11-dragon-growls`, run 52340511944).
//!
//! What a server can start is limited: a few loops of each kind, the nearest ones.

use mako_audio::{Category, LiveSound, LiveState};
use mako_protocol::v774::metadata::EntityDataValue;
use mako_render::v774::phantom_beat;
use mako_world_v774::World;
use mako_world_v774::block_sounds::{Role, group_of_state};
use mako_world_v774::entities::Entity;
use mako_world_v774::flight::dragon_sits;
use mako_world_v774::motion::Motions;
use mako_world_v774::registry::BlockRegistry;
use mako_world_v774::sizes::baby_metadata_index;
use rustc_hash::FxHashMap;

use crate::v774_block_noises::Noise;
use crate::v774_sounds::Sounds;

const SILENT_INDEX: u8 = 4;

const MAX_BEES: usize = 8;
const BEE_RANGE: f64 = 16.0;
const BEE_PITCH: f32 = 0.98;
const BABY_BEE_PITCH: f32 = 1.54;
const BEE_ANGER_INDEX: u8 = 18;
/// Slower than this a bee does not hum and a ride is quiet: 0.0074 was silent, 0.0141 was not.
const STILL: f64 = 0.01;
/// The client keeps the speed the server sent while it moves a mob to its new place, and lets it
/// fade by this much a tick after that.
const GLIDE_TICKS: u8 = 3;
const SPEED_KEPT: f64 = 0.98;
/// 298 of 6,573 ticks of ten blazes.
const BLAZE_CHANCE: f32 = 1.0 / 24.0;
/// Ticks between two whirls of a breeze: 2 to 81 in 164 pauses, evenly spread.
const WHIRL_LEAST: u32 = 2;
const WHIRL_SPREAD: f32 = 80.0;
/// A breeze is quiet for this long after an idle sound; then each tick makes the next one likelier
/// by a thousandth.
const IDLE_REST: i32 = 80;
/// The pauses of a warden's heart, calm and at its angriest, and the anger from which that is so.
const HEART_CALM: i32 = 40;
const HEART_ANGRY: i32 = 10;
const HEART_ANGER: i32 = 80;
const WARDEN_ANGER_INDEX: u8 = 16;
/// Ticks until a dragon growls: the first time, and from then on.
const GROWL_FIRST: u32 = 100;
const GROWL_LEAST: u32 = 200;
const GROWL_SPREAD: f32 = 200.0;
const SNIFFER_STATE_INDEX: u8 = 17;
const SEARCHING: i32 = 4;
const DIGGING: i32 = 5;
const SEARCH_TICKS: u32 = 20;
const DIG_TICKS: u32 = 10;
/// The ticks of its digging in which a sniffer's nose hits the ground: eight diggings of the
/// recording started it after 34 to 36 and ended it after 119 or 120.
const NOSE_DOWN: std::ops::RangeInclusive<u32> = 36..=120;
/// How far ahead the nose is: between 1.48 and 2.4 blocks by the places of eight dug up seeds.
const NOSE_AHEAD: f64 = 2.25;
/// Breezes and sniffers whose sound goes along with them.
const MAX_BOUND: usize = 16;
const MAX_BEAMS: usize = 8;
const MAX_BEAMS_EACH: usize = 4;
const GUARDIAN_TARGET_INDEX: u8 = 17;
const GUARDIAN_CHARGE: u32 = 80;
const ELDER_CHARGE: u32 = 60;
pub const GUARDIAN_ATTACK: i8 = 21;

/// How fast the client thinks a mob flies, from what the server sent.
#[derive(Debug, Clone, Copy, Default)]
pub struct Drift {
    motions: u32,
    places: u32,
    gliding: u8,
    velocity: [f64; 3],
}

impl Drift {
    fn new(entity: &Entity) -> Self {
        Self {
            motions: entity.motions,
            places: entity.places,
            gliding: 0,
            velocity: entity.velocity,
        }
    }

    /// One tick; `motions` and `places` count the packets the entity has had. Returns its motion.
    pub fn tick(&mut self, motions: u32, places: u32, sent: [f64; 3]) -> [f64; 3] {
        if motions != self.motions {
            self.motions = motions;
            self.velocity = sent;
        }
        if places != self.places {
            self.places = places;
            self.gliding = GLIDE_TICKS;
        }
        if self.gliding > 0 {
            self.gliding -= 1;
        } else {
            self.velocity = self.velocity.map(|v| v * SPEED_KEPT);
        }
        self.velocity
    }
}

/// Volume and pitch of a bee flying `speed` blocks a tick.
pub fn hum(speed: f64, baby: bool) -> (f32, f32) {
    if speed < STILL {
        return (0.0, 0.0);
    }
    let pitch = if baby { BABY_BEE_PITCH } else { BEE_PITCH };
    ((speed.min(0.5) * 1.2) as f32, pitch)
}

/// The ticks between two beats of the heart of a warden this angry.
pub fn heart_pause(anger: i32) -> u32 {
    let faster = (HEART_CALM - HEART_ANGRY) * anger.clamp(0, HEART_ANGER) / HEART_ANGER;
    (HEART_CALM - faster).unsigned_abs()
}

/// How loud the wind is on the back of a happy ghast or nautilus that moves `speed` blocks a tick.
pub fn ride_volume(speed: f64) -> f32 {
    if speed < STILL {
        return 0.0;
    }
    (speed * 5.0).min(1.0) as f32
}

/// Whether the phantom `id` beats its wings in the tick `age` of its life.
pub fn flaps(id: i32, age: u32) -> bool {
    let beat = |age: u32| phantom_beat(id, age as f32).cos();
    beat(age) <= 0.0 && beat(age + 1) > 0.0
}

/// Volume and pitch of a guardian's beam that has charged for `ticks` of `full`.
pub fn beam(ticks: u32, full: u32) -> (f32, f32) {
    let charge = ticks as f32 / full as f32;
    (charge * charge, 0.7 + 0.5 * charge)
}

/// How long a guardian has aimed at its target.
#[derive(Debug, Clone, Copy, Default)]
pub struct Charge {
    target: i32,
    ticks: u32,
}

impl Charge {
    /// One tick with the target the server named, 0 for none: the ticks charged so far.
    pub fn tick(&mut self, target: i32, full: u32) -> u32 {
        if target != self.target {
            self.target = target;
            self.ticks = 0;
        }
        if target != 0 {
            self.ticks = (self.ticks + 1).min(full);
        }
        self.ticks
    }
}

/// When a breeze whirls and murmurs.
#[derive(Debug, Clone, Copy, Default)]
pub struct Breath {
    whirl_in: u32,
    idle: i32,
}

impl Breath {
    /// One tick with two even rolls: whether it whirls and whether it murmurs.
    pub fn tick(&mut self, rolls: [f32; 2]) -> [bool; 2] {
        let first = self.whirl_in == 0;
        self.whirl_in = self.whirl_in.saturating_sub(1);
        let whirls = self.whirl_in == 0;
        if whirls {
            self.whirl_in = WHIRL_LEAST + (rolls[0] * WHIRL_SPREAD) as u32;
        }
        let murmurs = rolls[1] * 1000.0 < self.idle as f32;
        self.idle = if murmurs { -IDLE_REST } else { self.idle + 1 };
        [whirls && !first, murmurs]
    }
}

/// When a dragon growls: it counts the ticks in which it neither sits nor hovers, also while it
/// dies.
#[derive(Debug, Clone, Copy, Default)]
pub struct Growl {
    /// `None` until its first tick, which does not count.
    waited: Option<u32>,
    pause: Option<u32>,
}

impl Growl {
    /// One tick with an even roll: whether it growls.
    pub fn tick(&mut self, sits: bool, roll: f32) -> bool {
        let counts = self.waited.is_some() && !sits;
        let waited = self.waited.get_or_insert(0);
        *waited += u32::from(counts);
        let growls = counts && *waited >= self.pause.unwrap_or(GROWL_FIRST);
        if growls {
            *waited = 0;
            self.pause = Some(GROWL_LEAST + (roll * GROWL_SPREAD) as u32);
        }
        growls
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mob {
    Bee,
    Blaze,
    Breeze,
    Dragon,
    Phantom,
    Sniffer,
    Warden,
}

impl Mob {
    fn of(name: &str) -> Option<Self> {
        Some(match name.strip_prefix("minecraft:").unwrap_or(name) {
            "bee" => Self::Bee,
            "blaze" => Self::Blaze,
            "breeze" => Self::Breeze,
            "ender_dragon" => Self::Dragon,
            "phantom" => Self::Phantom,
            "sniffer" => Self::Sniffer,
            "warden" => Self::Warden,
            _ => return None,
        })
    }

    /// How far away it is still followed, a little farther than it is heard.
    fn reach(self) -> f64 {
        match self {
            Self::Bee => BEE_RANGE,
            Self::Blaze => 40.0,
            Self::Breeze | Self::Phantom | Self::Sniffer => 24.0,
            Self::Dragon | Self::Warden => 88.0,
        }
    }
}

/// What the client remembers about a mob it follows.
#[derive(Debug, Clone, Copy, Default)]
struct Life {
    age: u32,
    drift: Drift,
    breath: Breath,
    /// How long a sniffer has been digging.
    digging: u32,
    growl: Growl,
    strokes: u32,
}

struct Bee {
    angry: bool,
    sound: LiveSound,
}

#[derive(Default)]
struct Beam {
    charge: Charge,
    /// One for every attack: the real client starts another loop each time and keeps the old ones,
    /// so that a guardian gets louder with every attack.
    sounds: Vec<LiveSound>,
}

/// What the player sits on, and how it moves if the player steers it.
#[derive(Debug, Clone, Copy)]
pub struct Seat {
    pub vehicle: i32,
    pub steered: Option<[f64; 3]>,
}

pub struct Scene<'a> {
    pub world: &'a World,
    pub motions: &'a Motions,
    pub registry: &'a BlockRegistry,
    /// The ticks the server counts for its world.
    pub world_age: i64,
    pub ear: [f64; 3],
    pub seat: Option<Seat>,
}

#[derive(Default)]
pub struct MobSounds {
    lives: FxHashMap<i32, Life>,
    bees: FxHashMap<i32, Bee>,
    beams: FxHashMap<i32, Beam>,
    bound: Vec<(i32, LiveSound)>,
    ride: Option<(i32, Drift, LiveSound)>,
}

/// The server says until when a bee is angry.
fn is_angry(entity: &Entity, world_age: i64) -> bool {
    matches!(entity.metadata.get(&BEE_ANGER_INDEX), Some(EntityDataValue::Long(until)) if *until > world_age)
}

fn is_silent(entity: &Entity) -> bool {
    matches!(
        entity.metadata.get(&SILENT_INDEX),
        Some(EntityDataValue::Boolean(true))
    )
}

fn is_baby(name: &str, entity: &Entity) -> bool {
    baby_metadata_index(name).is_some_and(|index| {
        matches!(
            entity.metadata.get(&index),
            Some(EntityDataValue::Boolean(true))
        )
    })
}

fn length(v: [f64; 3]) -> f64 {
    v[0].hypot(v[1]).hypot(v[2])
}

impl MobSounds {
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// A guardian starts to shoot.
    pub fn attack(&mut self, guardian: i32, at: [f64; 3], sounds: &Sounds) {
        let playing: usize = self.beams.values().map(|beam| beam.sounds.len()).sum();
        if playing >= MAX_BEAMS {
            return;
        }
        let beam = self.beams.entry(guardian).or_default();
        if beam.sounds.len() < MAX_BEAMS_EACH {
            let (volume, pitch) = self::beam(0, GUARDIAN_CHARGE);
            let start = LiveState { volume, pitch, at };
            beam.sounds.push(sounds.follow(
                "entity.guardian.attack",
                Category::Hostile,
                None,
                true,
                start,
            ));
        }
    }

    pub fn tick(&mut self, scene: &Scene<'_>, sounds: &mut Sounds) {
        self.tick_beams(scene.world);
        self.tick_ride(scene, sounds);
        self.tick_mobs(scene, sounds);
        self.bound.retain(|(id, sound)| {
            let Some(entity) = scene.world.entities.get(*id) else {
                return false;
            };
            sound.set(LiveState {
                at: entity.position,
                ..sound.state()
            });
            !sound.ended()
        });
    }

    fn tick_beams(&mut self, world: &World) {
        self.beams.retain(|&id, beam| {
            let Some(entity) = world.entities.get(id) else {
                return false;
            };
            let elder = world
                .registries
                .entity_type_name(entity.kind)
                .is_some_and(|name| name.ends_with("elder_guardian"));
            let full = if elder { ELDER_CHARGE } else { GUARDIAN_CHARGE };
            let target = match entity.metadata.get(&GUARDIAN_TARGET_INDEX) {
                Some(EntityDataValue::Int(target)) => *target,
                _ => 0,
            };
            let (volume, pitch) = self::beam(beam.charge.tick(target, full), full);
            for sound in &beam.sounds {
                sound.set(LiveState {
                    volume,
                    pitch,
                    at: entity.position,
                });
            }
            true
        });
    }

    fn tick_ride(&mut self, scene: &Scene<'_>, sounds: &Sounds) {
        let ridden = scene.seat.and_then(|seat| {
            let entity = scene.world.entities.get(seat.vehicle)?;
            let name = scene.world.registries.entity_type_name(entity.kind)?;
            let event = match name.strip_prefix("minecraft:").unwrap_or(name) {
                "happy_ghast" => "entity.happy_ghast.riding",
                "nautilus" | "zombie_nautilus" => "entity.nautilus.riding",
                _ => return None,
            };
            Some((entity, event, seat.steered))
        });
        let Some((entity, event, steered)) = ridden else {
            self.ride = None;
            return;
        };
        let quiet = LiveState {
            volume: 0.0,
            pitch: 1.0,
            at: entity.position,
        };
        if self.ride.as_ref().is_none_or(|(id, ..)| *id != entity.id) {
            let sound = sounds.follow(event, Category::Neutral, None, true, quiet);
            self.ride = Some((entity.id, Drift::new(entity), sound));
        }
        if let Some((_, drift, sound)) = &mut self.ride {
            let sent = drift.tick(entity.motions, entity.places, entity.velocity);
            let volume = ride_volume(length(steered.unwrap_or(sent)));
            sound.set(LiveState { volume, ..quiet });
        }
    }

    fn tick_mobs(&mut self, scene: &Scene<'_>, sounds: &mut Sounds) {
        let world = scene.world;
        let mut lives = std::mem::take(&mut self.lives);
        let mut bees = Vec::new();
        for entity in world.entities.iter() {
            let Some((name, mob)) = world
                .registries
                .entity_type_name(entity.kind)
                .and_then(|name| Some((name, Mob::of(name)?)))
            else {
                continue;
            };
            let mut life = lives.remove(&entity.id).unwrap_or(Life {
                drift: Drift::new(entity),
                ..Life::default()
            });
            life.age = life.age.wrapping_add(1);
            let motion = life
                .drift
                .tick(entity.motions, entity.places, entity.velocity);
            let away = length(std::array::from_fn(|i| entity.position[i] - scene.ear[i]));
            if mob == Mob::Dragon {
                self.dragon(&mut life, entity, away, scene, sounds);
            } else if away < mob.reach() {
                if mob == Mob::Bee {
                    let baby = is_baby(name, entity);
                    let (volume, pitch) = hum(motion[0].hypot(motion[2]), baby);
                    if volume > 0.0 && !is_silent(entity) {
                        let at = entity.position;
                        bees.push((away, entity, LiveState { volume, pitch, at }));
                    }
                } else {
                    self.noises(mob, &mut life, entity, scene, sounds);
                }
            }
            self.lives.insert(entity.id, life);
        }
        self.tick_bees(bees, scene.world_age, sounds);
    }

    fn noises(
        &mut self,
        mob: Mob,
        life: &mut Life,
        entity: &Entity,
        scene: &Scene<'_>,
        sounds: &mut Sounds,
    ) {
        let at = entity.position;
        let noise = |event, volume, pitch| Noise {
            event,
            at,
            volume,
            pitch,
            category: Category::Hostile,
        };
        match mob {
            Mob::Bee | Mob::Dragon => {}
            Mob::Blaze => {
                if sounds.roll() < BLAZE_CHANCE && !is_silent(entity) {
                    let volume = 1.0 + sounds.roll();
                    let pitch = 0.3 + sounds.roll() * 0.7;
                    sounds.play_noise(&Noise {
                        at: at.map(|v| v + 0.5),
                        ..noise("entity.blaze.burn", volume, pitch)
                    });
                }
            }
            Mob::Phantom => {
                if flaps(entity.id, life.age) {
                    let volume = 0.95 + sounds.roll() * 0.05;
                    let pitch = 0.95 + sounds.roll() * 0.05;
                    sounds.play_noise(&noise("entity.phantom.flap", volume, pitch));
                }
            }
            Mob::Warden => {
                let anger = match entity.metadata.get(&WARDEN_ANGER_INDEX) {
                    Some(EntityDataValue::Int(anger)) => *anger,
                    _ => 0,
                };
                if life.age.is_multiple_of(heart_pause(anger)) && !is_silent(entity) {
                    let pitch = 1.0 + (sounds.roll() - sounds.roll()) * 0.2;
                    sounds.play_noise(&noise("entity.warden.heartbeat", 5.0, pitch));
                }
            }
            Mob::Breeze => {
                let rolls = [sounds.roll(), sounds.roll()];
                let [whirls, murmurs] = life.breath.tick(rolls);
                if whirls {
                    let volume = 0.8 + sounds.roll() * 0.2;
                    let pitch = 0.7 + sounds.roll() * 0.4;
                    self.bind(
                        entity.id,
                        &noise("entity.breeze.whirl", volume, pitch),
                        sounds,
                    );
                }
                if murmurs {
                    let event = if entity.on_ground {
                        "entity.breeze.idle_ground"
                    } else {
                        "entity.breeze.idle_air"
                    };
                    self.bind(entity.id, &noise(event, 1.0, 1.0), sounds);
                }
            }
            Mob::Sniffer => {
                let neutral = |event| Noise {
                    category: Category::Neutral,
                    ..noise(event, 1.0, 1.0)
                };
                let state = match entity.metadata.get(&SNIFFER_STATE_INDEX) {
                    Some(EntityDataValue::SnifferState(state)) => *state,
                    _ => 0,
                };
                if state == SEARCHING && life.age.is_multiple_of(SEARCH_TICKS) {
                    sounds.play_noise(&neutral("entity.sniffer.searching"));
                }
                if state != DIGGING {
                    life.digging = 0;
                    return;
                }
                if life.digging == 0 {
                    self.bind(entity.id, &neutral("entity.sniffer.digging"), sounds);
                }
                life.digging = life.digging.saturating_add(1);
                if NOSE_DOWN.contains(&life.digging) && life.age.is_multiple_of(DIG_TICKS) {
                    let (sin, cos) = f64::from(entity.yaw).to_radians().sin_cos();
                    let ground = [
                        at[0] - sin * NOSE_AHEAD,
                        at[1] - 0.8,
                        at[2] + cos * NOSE_AHEAD,
                    ];
                    let [x, y, z] = ground.map(|v| v.floor() as i32);
                    let hit = scene
                        .world
                        .block(x, y, z)
                        .and_then(|state| group_of_state(scene.registry, state))
                        .and_then(|group| Some((group, group.sound(Role::Hit)?)));
                    if let Some((group, hit)) = hit {
                        sounds.play_noise(&Noise {
                            volume: group.volume * 0.5,
                            pitch: group.pitch * 0.5,
                            ..neutral(hit.event)
                        });
                    }
                }
            }
        }
    }

    /// It is followed wherever it is, so that it keeps its time.
    fn dragon(
        &self,
        life: &mut Life,
        entity: &Entity,
        away: f64,
        scene: &Scene<'_>,
        sounds: &mut Sounds,
    ) {
        let strokes = scene
            .motions
            .flight(entity.id)
            .map_or(life.strokes, |flight| flight.strokes());
        let flaps = strokes != life.strokes;
        life.strokes = strokes;
        let growls = life.growl.tick(dragon_sits(entity), sounds.roll());
        if away >= Mob::Dragon.reach() || is_silent(entity) {
            return;
        }
        let at = scene
            .motions
            .get(entity.id)
            .map_or(entity.position, |motion| motion.sample(1.0).position);
        for (heard, event, volume) in [
            (flaps, "entity.ender_dragon.flap", 5.0),
            (growls, "entity.ender_dragon.growl", 2.5),
        ] {
            if heard {
                let pitch = 0.8 + sounds.roll() * 0.3;
                sounds.play_noise(&Noise {
                    event,
                    at,
                    volume,
                    pitch,
                    category: Category::Hostile,
                });
            }
        }
    }

    /// Plays a sound that stays with its mob and ends with it.
    fn bind(&mut self, entity: i32, noise: &Noise, sounds: &Sounds) {
        if self.bound.len() >= MAX_BOUND {
            sounds.play_noise(noise);
            return;
        }
        let start = LiveState {
            volume: noise.volume,
            pitch: noise.pitch,
            at: noise.at,
        };
        let place = Some(noise.at);
        let sound = sounds.follow(noise.event, noise.category, place, false, start);
        self.bound.push((entity, sound));
    }

    fn tick_bees(
        &mut self,
        mut near: Vec<(f64, &Entity, LiveState)>,
        world_age: i64,
        sounds: &Sounds,
    ) {
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        near.truncate(MAX_BEES);
        self.bees
            .retain(|id, _| near.iter().any(|(_, entity, _)| entity.id == *id));
        for (_, entity, now) in near {
            let angry = is_angry(entity, world_age);
            match self.bees.get(&entity.id) {
                Some(bee) if bee.angry == angry => bee.sound.set(now),
                _ => {
                    let event = if angry {
                        "entity.bee.loop_aggressive"
                    } else {
                        "entity.bee.loop"
                    };
                    let place = Some(entity.position);
                    let sound = sounds.follow(event, Category::Neutral, place, true, now);
                    self.bees.insert(entity.id, Bee { angry, sound });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use mako_protocol::v774::entities::{LpVec3, clientbound::SpawnEntity};
    use mako_protocol::v774::metadata::EntityDataEntry;
    use mako_protocol::v774::metadata::clientbound::SetEntityData;

    use super::*;

    /// The ends the server named and the world's age when the bee was seen, calm or angry
    /// (`1.21.11-shots-anger`, Oracle run 52362720135).
    #[test]
    fn a_bee_is_angry_until_the_time_the_server_names() {
        let mut world = World::new(mako_world_v774::Dimension::OVERWORLD);
        world.entities.spawn(&SpawnEntity {
            entity_id: 1,
            uuid: 1,
            kind: 0,
            position: [0.0; 3],
            velocity: LpVec3([0.0; 3]),
            pitch: 0,
            yaw: 0,
            head_yaw: 0,
            data: 0,
        });
        for (until, age, angry) in [
            (-1, 62, false),
            (5, 96, false),
            (110, 96, true),
            (110, 116, false),
            (1_000_000_000, 186, true),
        ] {
            world.entities.apply_metadata(&SetEntityData {
                entity_id: 1,
                entries: vec![EntityDataEntry {
                    index: BEE_ANGER_INDEX,
                    value: EntityDataValue::Long(until),
                }],
            });
            let bee = world.entities.get(1);
            assert_eq!(
                bee.map(|bee| is_angry(bee, age)),
                Some(angry),
                "{until} at {age}"
            );
        }
    }

    /// Ticks 72 and 75 of `own_mobs` (run 52216255206): three ticks after its last move the bee's
    /// speed starts to fade, until the server sends another.
    #[test]
    fn a_bee_hums_as_fast_as_the_client_thinks_it_flies() {
        let mut drift = Drift::default();
        let sent = [0.0932, 0.0, 0.0];
        let heard: Vec<f32> = (0..4)
            .map(|_| hum(drift.tick(1, 1, sent)[0], false).0)
            .collect();
        for (ours, real) in heard.iter().zip([0.1119, 0.1119, 0.1119, 0.1096]) {
            assert!((ours - real).abs() < 2e-4, "{heard:?}");
        }
        assert_eq!(hum(0.009, false), (0.0, 0.0));
        assert_eq!(hum(3.0, false).0, 0.6);
    }

    /// `own_guardian` (run 52216255206), the guardian's and the elder's first ticks and their middle.
    #[test]
    fn a_beam_gets_louder_and_higher_as_in_the_recording() {
        for (ticks, full, volume, pitch) in [
            (1, 80, 0.00016, 0.70625),
            (12, 80, 0.0225, 0.775),
            (72, 80, 0.81, 1.15),
            (1, 60, 0.00028, 0.70833),
            (30, 60, 0.25, 0.95),
            (60, 60, 1.0, 1.2),
        ] {
            let (v, p) = beam(ticks, full);
            assert!((v - volume).abs() < 1e-5 && (p - pitch).abs() < 1e-5);
        }
    }

    /// Flaps of three phantoms of `ms_phantoms` (run 52305178140), in ticks after they came.
    #[test]
    fn phantoms_flap_when_the_recorded_ones_did() {
        for (id, real) in [
            (57, [10, 58, 106, 155, 203, 251, 300, 348]),
            (58, [7, 55, 103, 152, 200, 248, 297, 345]),
            (60, [1, 49, 97, 146, 194, 242, 291, 339]),
        ] {
            let ours: Vec<u32> = (1..=349).filter(|&age| flaps(id, age)).collect();
            assert_eq!(ours, real, "phantom {id}");
        }
    }

    #[test]
    fn a_breeze_breathes_as_often_as_the_recorded_ones() {
        let mut seed = 1u64;
        let mut roll = || {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            (seed >> 40) as f32 / (1u64 << 24) as f32
        };
        let mut breath = Breath::default();
        let mut whirls = Vec::new();
        let mut murmurs = Vec::new();
        for tick in 0..200_000 {
            let [whirl, murmur] = breath.tick([roll(), roll()]);
            if whirl {
                whirls.push(tick);
            }
            if murmur {
                murmurs.push(tick);
            }
        }
        let pauses =
            |ticks: &[i32]| -> Vec<i32> { ticks.windows(2).map(|w| w[1] - w[0]).collect() };
        let whirls = pauses(&whirls);
        assert_eq!(whirls.iter().min(), Some(&2));
        assert_eq!(whirls.iter().max(), Some(&81));
        let murmurs = pauses(&murmurs);
        let mean = murmurs.iter().sum::<i32>() as f32 / murmurs.len() as f32;
        assert!((mean - 117.9).abs() < 5.0, "{mean}");
        assert!(murmurs.iter().all(|&pause| pause > IDLE_REST));
    }

    /// `ms_ghast_ride` (run 52305178140): the ghast's own motion and the loop's volume.
    #[test]
    fn a_ride_is_as_loud_as_its_speed() {
        for (speed, volume) in [
            (0.0074, 0.0),
            (0.01412, 0.0706),
            (0.16196, 0.8098),
            (0.3, 1.0),
        ] {
            assert!((ride_volume(speed) - volume).abs() < 1e-4, "{speed}");
        }
    }
}
