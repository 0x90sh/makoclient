//! What a client counts by itself for the way some animals move: how far a fox has crept down, a
//! rabbit's hop, a goat's lowered head, a parrot's flapping, a cat lying down. The server only says
//! that it begins or ends. Every step is read off the recorded render states of `1.21.11-model-mobs`
//! (oracle run 52117287179), where each value is named.

use std::f32::consts::PI;

use mako_protocol::v774::metadata::EntityDataValue;

use crate::axolotl::{Axolotl, AxolotlMood};
use crate::entities::Entity;
use crate::panda::{Panda, PandaMood};
use crate::squid::{STROKES, Swim};

const FOX_FLAGS: u8 = 18;
const FOX_CREEPS: i8 = 4;
const FOX_ASKS: i8 = 8;
const CREEP_STEP: f32 = 0.2;
const CREEP_FULL: f32 = 3.0;
const ASK_EASE: f32 = 0.4;

const HOP: i8 = 1;
/// A sheep eats grass, for this many ticks.
const SHEEP_EATS: i8 = 10;
const EATING_TICKS: u8 = 40;
const HOP_TICKS: u8 = 10;

const GOAT_LOWERS: i8 = 58;
const GOAT_LIFTS: i8 = 59;
const RAM_TICKS: f32 = 20.0;

/// An allay holds its item out within five ticks (`holdingAnimationProgress` of
/// `1.21.11-mob-items/11_turned`, oracle run 52146212719).
const HOLD_STEP: f32 = 0.2;

const AXOLOTL_PLAYS_DEAD: u8 = 18;

const CAT_LIES: u8 = 20;
const CAT_RELAXES: u8 = 21;

const HORSE_FLAGS: u8 = 17;
const HORSE_GRAZES: i8 = 16;
const HORSE_REARS: i8 = 32;
/// A horse wags its tail for so long, and starts at random: 51 times in 10990 recorded ticks of
/// horses in all our recordings, about once in 200.
const WAG_TICKS: u8 = 7;
const WAG_CHANCE: f32 = 1.0 / 200.0;
/// How far a shulker is open, in hundredths, and how much its lid moves in a tick
/// (`1.21.11-shots-zoo/near_shulker`, oracle run 52192576991).
const SHULKER_OPEN: u8 = 17;
const LID_STEP: f32 = 0.05;

const GUARDIAN_MOVES: u8 = 16;
/// The tail's swing in radians a tick: it sets off at once, then settles for the way it moves.
const TAIL_START: f32 = 4.0;
const TAIL_SWIMS: f32 = 0.5;
const TAIL_RESTS: f32 = 0.125;
const TAIL_DRY: f32 = 2.0;

const SWAY_TICKS: u32 = 80;
/// A camel begins again up to so many ticks after a sway has ended: 24 recorded pauses lie between 2
/// and 38, 19 on average (`1.21.11-model-walks/camel_idle`, oracle run 52181544347).
const SWAY_PAUSE: f32 = 40.0;
/// Entity data 18 of a camel says that it dashes. Its head goes down at once and is up again after so
/// many ticks, whether it still dashes or not; the legs begin a tick later (`1.21.11-model-dash`, oracle
/// run 52334807539).
const CAMEL_DASHES: u8 = 18;
const CAMEL_TIRED: u32 = 55;

/// `crouchAmount`, `headRollAngle` and so on: this tick's value and the last one's.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Eased {
    now: f32,
    before: f32,
}

impl Eased {
    fn set(&mut self, value: f32) {
        self.before = self.now;
        self.now = value;
    }

    /// Up by `rise` while `on`, down by `fall` while not, between 0 and `full`.
    fn walk(&mut self, on: bool, rise: f32, fall: f32, full: f32) {
        let step = if on { rise } else { -fall };
        self.set((self.now + step).clamp(0.0, full));
    }

    fn at(self, t: f32) -> f32 {
        self.before + (self.now - self.before) * t
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MoodKind {
    Fox,
    Rabbit,
    Goat,
    Sheep,
    Panda,
    Parrot,
    Cat,
    Guardian,
    /// It sways its head and tail and flicks its ears, standing, lying or walking.
    Camel,
    Allay,
    Axolotl,
    Horse,
    Shulker,
    Squid,
}

impl MoodKind {
    pub fn of(name: &str) -> Option<Self> {
        Some(match name {
            "minecraft:fox" => Self::Fox,
            "minecraft:rabbit" => Self::Rabbit,
            "minecraft:goat" => Self::Goat,
            "minecraft:sheep" => Self::Sheep,
            "minecraft:panda" => Self::Panda,
            "minecraft:parrot" | "minecraft:chicken" => Self::Parrot,
            "minecraft:cat" => Self::Cat,
            "minecraft:allay" => Self::Allay,
            "minecraft:axolotl" => Self::Axolotl,
            "minecraft:horse"
            | "minecraft:donkey"
            | "minecraft:mule"
            | "minecraft:skeleton_horse"
            | "minecraft:zombie_horse" => Self::Horse,
            "minecraft:guardian" | "minecraft:elder_guardian" => Self::Guardian,
            "minecraft:shulker" => Self::Shulker,
            "minecraft:squid" | "minecraft:glow_squid" => Self::Squid,
            "minecraft:camel" | "minecraft:camel_husk" => Self::Camel,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Moods {
    kind: MoodKind,
    creep: Eased,
    ask: Eased,
    ram: Eased,
    lowers: bool,
    hop: Option<u8>,
    eats: Option<u8>,
    flap: Eased,
    flap_speed: Eased,
    flapping: f32,
    lie: Eased,
    lie_tail: Eased,
    relax: Eased,
    holds: Eased,
    rears: Eased,
    grazes: Eased,
    wag: u8,
    lid: Eased,
    tail: Eased,
    tail_speed: f32,
    spikes: Eased,
    /// A guardian out of the water flaps its tail and shakes its spikes, a squid lies down.
    dry: bool,
    swim: Option<Box<Swim>>,
    /// The ticks since a camel began to sway, and those until it begins again.
    idle: Option<u32>,
    idle_for: u32,
    /// The ticks since a camel began to dash, while it does, and those until its head is up again.
    dash: Option<u32>,
    tired: u32,
    panda: Option<Box<Panda>>,
    axolotl: Axolotl,
    noise: u32,
}

/// The values of a frame.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Mood {
    /// How far a fox has crept down, 0 to 3 pixels.
    pub creep: f32,
    /// How far a fox tilts its head to the side, 0 to 1.
    pub ask: f32,
    /// How far a goat has lowered its head, 0 to 1.
    pub ram: f32,
    /// How far a rabbit's hop has gone; it runs past 1 for a moment before it ends.
    pub hop: f32,
    /// The seconds since a camel began to sway, 4 when it has ended.
    pub idle: f32,
    /// The seconds since a camel began to dash.
    pub dash: Option<f32>,
    /// How far its head hangs down after that, 0 to 1.
    pub tired: f32,
    /// How far a parrot or a chicken has its wings up, 0 to 2.
    pub flap: f32,
    /// How far a cat has lain down, its body and its tail, and lifted its head, 0 to 1.
    pub lie: f32,
    pub lie_tail: f32,
    pub relax: f32,
    /// How far an allay holds its item out, 0 to 1.
    pub holds: f32,
    /// How far a horse has reared up and how far its head is down in the grass, 0 to 1.
    pub rears: f32,
    pub grazes: f32,
    /// The angle of the head of a sheep that eats grass, in radians.
    pub chews: f32,
    /// Whether a horse wags its tail.
    pub wags: bool,
    /// How far a shulker is open, 0 to 1.
    pub lid: f32,
    /// How far a guardian's tail has swung, in radians, and its spikes stand out, 0 to 1.
    pub tail: f32,
    pub spikes: f32,
    /// How far a squid spreads its arms, in radians, and how it lies in the water, in degrees.
    pub arms: f32,
    pub tilt: f32,
    pub roll: f32,
    pub yaw: f32,
    pub panda: PandaMood,
    pub axolotl: AxolotlMood,
}

impl Moods {
    /// `seed` stands in for the real client's random number: every guardian's tail starts elsewhere.
    pub fn new(kind: MoodKind, seed: i32) -> Self {
        let mut noise = seed.cast_unsigned() ^ 0x9e37_79b9;
        let start = random(&mut noise);
        Self {
            kind,
            creep: Eased::default(),
            ask: Eased::default(),
            ram: Eased::default(),
            lowers: false,
            hop: None,
            eats: None,
            flap: Eased::default(),
            flap_speed: Eased::default(),
            flapping: 1.0,
            lie: Eased::default(),
            lie_tail: Eased::default(),
            relax: Eased::default(),
            holds: Eased::default(),
            rears: Eased::default(),
            grazes: Eased::default(),
            wag: 0,
            lid: Eased::default(),
            tail: Eased {
                now: start,
                before: start,
            },
            tail_speed: 0.0,
            spikes: Eased::default(),
            dry: false,
            swim: (kind == MoodKind::Squid).then(|| Box::new(Swim::new(seed))),
            idle: None,
            idle_for: 0,
            dash: None,
            tired: 0,
            panda: (kind == MoodKind::Panda).then(Box::default),
            axolotl: Axolotl::default(),
            noise,
        }
    }

    /// An Entity Event for this animal.
    pub fn event(&mut self, status: i8) {
        match (self.kind, status) {
            (MoodKind::Rabbit, HOP) => self.hop = Some(0),
            (MoodKind::Sheep, SHEEP_EATS) => self.eats = Some(0),
            (MoodKind::Goat, GOAT_LOWERS) => self.lowers = true,
            (MoodKind::Goat, GOAT_LIFTS) => self.lowers = false,
            (MoodKind::Squid, STROKES) => {
                if let Some(swim) = &mut self.swim {
                    swim.stroke();
                }
            }
            _ => {}
        }
    }

    /// `walks` tells whether its legs still swing after this tick.
    pub fn tick(&mut self, entity: &Entity, walks: bool) {
        let flag = |index: u8| {
            matches!(
                entity.metadata.get(&index),
                Some(EntityDataValue::Boolean(true))
            )
        };
        match self.kind {
            MoodKind::Fox => {
                let flags = match entity.metadata.get(&FOX_FLAGS) {
                    Some(EntityDataValue::Byte(flags)) => *flags,
                    _ => 0,
                };
                self.creep
                    .walk(flags & FOX_CREEPS != 0, CREEP_STEP, CREEP_FULL, CREEP_FULL);
                let ask = f32::from(u8::from(flags & FOX_ASKS != 0));
                self.ask.set(self.ask.now + (ask - self.ask.now) * ASK_EASE);
            }
            MoodKind::Sheep => {
                self.eats = self.eats.map(|t| t + 1).filter(|&t| t < EATING_TICKS);
            }
            MoodKind::Panda => {
                if let Some(panda) = &mut self.panda {
                    panda.tick(entity);
                }
            }
            MoodKind::Rabbit => {
                self.hop = self.hop.filter(|&t| t < HOP_TICKS).map(|t| t + 1);
            }
            MoodKind::Goat => {
                let step = 1.0 / RAM_TICKS;
                self.ram.walk(self.lowers, step, 2.0 * step, 1.0);
            }
            MoodKind::Parrot => self.tick_wings(entity.on_ground),
            MoodKind::Cat => {
                let lies = flag(CAT_LIES);
                self.lie.walk(lies, 0.15, 0.22, 1.0);
                self.lie_tail.walk(lies, 0.08, 0.13, 1.0);
                self.relax.walk(flag(CAT_RELAXES), 0.1, 0.13, 1.0);
            }
            MoodKind::Allay => {
                let item = entity.equipment.get(&0);
                let holds = item.is_some_and(|stack| !stack.is_empty());
                self.holds.walk(holds, HOLD_STEP, HOLD_STEP, 1.0);
            }
            MoodKind::Axolotl => {
                let dead = flag(AXOLOTL_PLAYS_DEAD);
                self.axolotl.tick(dead, !self.dry, entity.on_ground, walks);
            }
            MoodKind::Horse => {
                let flags = match entity.metadata.get(&HORSE_FLAGS) {
                    Some(EntityDataValue::Byte(flags)) => *flags,
                    _ => 0,
                };
                self.wag = match self.wag {
                    0 if random(&mut self.noise) < WAG_CHANCE => WAG_TICKS,
                    left => left.saturating_sub(1),
                };
                self.tick_horse(flags & HORSE_REARS != 0, flags & HORSE_GRAZES != 0);
            }
            MoodKind::Guardian => self.tick_guardian(flag(GUARDIAN_MOVES)),
            MoodKind::Shulker => {
                let open = match entity.metadata.get(&SHULKER_OPEN) {
                    Some(EntityDataValue::Byte(open)) => f32::from(*open) * 0.01,
                    _ => 0.0,
                };
                let lid = self.lid.now;
                self.lid.set(if lid < open {
                    (lid + LID_STEP).min(open.min(1.0))
                } else {
                    (lid - LID_STEP).max(open.max(0.0))
                });
            }
            MoodKind::Squid => {
                let wet = !self.dry;
                if let Some(swim) = &mut self.swim {
                    swim.tick(wet, entity.velocity, entity.yaw);
                }
            }
            MoodKind::Camel => self.tick_camel(flag(CAMEL_DASHES)),
        }
    }

    /// A camel sways from its first tick on.
    fn tick_camel(&mut self, dashes: bool) {
        self.tired = match self.dash {
            None if dashes => CAMEL_TIRED - 1,
            _ => self.tired.saturating_sub(1),
        };
        self.dash = dashes.then(|| self.dash.map_or(0, |ticks| ticks.saturating_add(1)));
        let ticks = self.idle.map_or(self.idle_for, |ticks| ticks + 1);
        self.idle = Some(if ticks < self.idle_for {
            ticks
        } else {
            let pause = random(&mut self.noise) * SWAY_PAUSE;
            self.idle_for = SWAY_TICKS + pause as u32;
            0
        });
    }

    /// Whether it moves in another way out of the water.
    pub fn minds_water(&self) -> bool {
        matches!(
            self.kind,
            MoodKind::Guardian | MoodKind::Squid | MoodKind::Axolotl
        )
    }

    pub fn set_dry(&mut self, dry: bool) {
        self.dry = dry;
    }

    /// How far a horse has reared or lowered its head after a tick, as a function of how far it had
    /// before. Eight horses were turned round at different heights (`01_rear` and `01_graze`, oracle
    /// run 52167150875), and polynomials of rising degree fitted to the recorded steps: up and the end
    /// of grazing are straight lines, the end of rearing needs the third degree (worst error 0.0002;
    /// 0.012 with the second) and has no square term.
    fn tick_horse(&mut self, rears: bool, grazes: bool) {
        let up = |now: f32| 0.6 * now + 0.45;
        let (rear, graze) = (self.rears.now, self.grazes.now);
        let rear = if rears {
            up(rear)
        } else {
            0.48 * rear.powi(3) + 0.4 * rear - 0.05
        };
        let graze = if grazes {
            up(graze)
        } else {
            graze * 0.6 - 0.05
        };
        self.rears.set(rear.clamp(0.0, 1.0));
        self.grazes.set(graze.clamp(0.0, 1.0));
    }

    fn tick_guardian(&mut self, moves: bool) {
        if self.dry {
            self.tail_speed = TAIL_DRY;
            let shake = random(&mut self.noise);
            self.spikes.set(shake);
        } else if moves {
            if self.tail_speed < TAIL_SWIMS {
                self.tail_speed = TAIL_START;
            } else {
                self.tail_speed += (TAIL_SWIMS - self.tail_speed) * 0.1;
            }
            self.spikes.set(self.spikes.now * 0.75);
        } else {
            self.tail_speed += (TAIL_RESTS - self.tail_speed) * 0.2;
            self.spikes
                .set(self.spikes.now + (1.0 - self.spikes.now) * 0.06);
        }
        self.tail.set(self.tail.now + self.tail_speed);
    }

    /// The wings of a parrot and a chicken. This rule was known before it was measured. Recordings read
    /// with every number left open give the same: in the air the beat goes on by 1.8 a tick, after
    /// landing each step is 0.9 of the one before, and the wings come down by 0.3 a tick (parrots:
    /// `1.21.11-model-mobs/b1_walk_small`, oracle run 52117287179; chickens:
    /// `1.21.11-shots-kinds4/chickens_land`, 52207162830). They are fully out after one tick in the air,
    /// so any step from 1 up looks the same.
    fn tick_wings(&mut self, on_ground: bool) {
        let step = if on_ground { -0.3 } else { 1.0 };
        self.flap_speed
            .set((self.flap_speed.now + step).clamp(0.0, 1.0));
        if !on_ground && self.flapping < 1.0 {
            self.flapping = 1.0;
        }
        self.flapping *= 0.9;
        self.flap.set(self.flap.now + self.flapping * 2.0);
    }

    /// `t` of the way from the last tick to the next.
    pub fn sample(&self, t: f32) -> Mood {
        let swim = self.swim.as_ref().map(|swim| swim.at(t));
        let swim = swim.unwrap_or_default();
        let eaten = self.eats.map(|eats| eating(f32::from(eats) + t));
        Mood {
            arms: swim.arms,
            tilt: swim.tilt,
            roll: swim.roll,
            yaw: swim.yaw,
            panda: self
                .panda
                .as_ref()
                .map(|panda| panda.at(t))
                .unwrap_or_default(),
            axolotl: self.axolotl.at(t),
            creep: self.creep.at(t),
            ask: self.ask.at(t),
            ram: self.ram.at(t),
            hop: self
                .hop
                .map_or(0.0, |hop| (f32::from(hop) + t) / f32::from(HOP_TICKS)),
            idle: self.idle.map_or(0.0, |ticks| {
                (ticks as f32 + t).min(SWAY_TICKS as f32) / 20.0
            }),
            dash: self.dash.map(|ticks| (ticks as f32 + t) / 20.0),
            tired: (self.tired as f32 - t).max(0.0) / CAMEL_TIRED as f32,
            flap: (self.flap.at(t).sin() + 1.0) * self.flap_speed.at(t),
            lie: self.lie.at(t),
            lie_tail: self.lie_tail.at(t),
            relax: self.relax.at(t),
            holds: self.holds.at(t),
            rears: self.rears.at(t),
            grazes: eaten.map_or(self.grazes.at(t), |[down, _]| down),
            chews: eaten.map_or(0.0, |[_, angle]| angle),
            wags: self.wag > 0,
            lid: self.lid.at(t),
            tail: self.tail.at(t),
            spikes: self.spikes.at(t),
        }
    }
}

/// How far the head of a sheep is down, 0 to 1, and its angle, `at` ticks after it began to eat grass. From
/// 16 meals of `1.21.11-shots-kinds4/sheep_graze` (oracle run 52212233401), within 0.0001.
fn eating(at: f32) -> [f32; 2] {
    const DOWN: f32 = 4.0;
    let left = f32::from(EATING_TICKS) - at;
    let down = (at.min(left) / DOWN).clamp(0.0, 1.0);
    let chewing = if at >= DOWN && left >= DOWN {
        0.07 * PI * ((left - DOWN) * 28.7 / 32.0).sin()
    } else {
        0.0
    };
    [down, PI / 5.0 + chewing]
}

/// 0 to 1, from the xorshift generator.
fn random(state: &mut u32) -> f32 {
    *state ^= *state << 13;
    *state ^= *state >> 17;
    *state ^= *state << 5;
    (*state >> 8) as f32 / (1u32 << 24) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sway lasts 80 ticks and holds its end until the next one.
    #[test]
    fn a_camel_sways_again_and_again() {
        let mut moods = Moods::new(MoodKind::Camel, 7);
        assert_eq!(moods.sample(0.5).idle, 0.0);
        moods.tick_camel(false);
        assert_eq!(moods.sample(0.5).idle, 0.025);
        let mut since = 0;
        let mut pauses = Vec::new();
        for _ in 0..20_000 {
            let before = moods.sample(1.0).idle;
            moods.tick_camel(false);
            since += 1;
            if moods.sample(0.0).idle < before {
                assert_eq!(before, 4.0);
                pauses.push(since - 80);
                since = 0;
            }
        }
        assert!(pauses.len() > 150);
        assert_eq!(pauses.iter().min(), Some(&0));
        assert_eq!(pauses.iter().max(), Some(&39));
    }

    /// The recorded cooldown of `cd_ride_camel` and `cd_flag` (oracle run 52334807539): 53.7 ticks are
    /// left 0.3 ticks after the legs began, and the head comes up while the flag stays.
    #[test]
    fn a_camels_head_comes_up_after_its_dash() {
        let mut moods = Moods::new(MoodKind::Camel, 7);
        moods.tick_camel(false);
        assert_eq!(
            (moods.sample(0.5).dash, moods.sample(0.5).tired),
            (None, 0.0)
        );
        moods.tick_camel(true);
        let first = moods.sample(0.3);
        assert!((first.dash.unwrap() - 0.015).abs() < 1e-6);
        assert!((first.tired - 53.7 / 55.0).abs() < 1e-6);
        for _ in 0..12 {
            moods.tick_camel(true);
        }
        assert!((moods.sample(0.9).tired - 41.1 / 55.0).abs() < 1e-6);
        let mut stays = moods.clone();
        moods.tick_camel(false);
        assert_eq!(moods.sample(0.44).dash, None);
        assert!((moods.sample(0.44).tired - 40.56 / 55.0).abs() < 1e-6);
        for _ in 0..60 {
            stays.tick_camel(true);
        }
        assert_eq!(stays.sample(0.5).tired, 0.0);
        assert!((stays.sample(0.0).dash.unwrap() - 3.6).abs() < 1e-6);
    }

    /// The recorded tail and spikes of `1.21.11-model-moves/c_guardians` (oracle run 52124889723):
    /// it rests, swims from the 28th tick on and rests again 40 ticks later.
    #[test]
    fn a_guardians_tail_and_spikes_follow_the_recording() {
        let mut moods = Moods::new(MoodKind::Guardian, 7);
        let mut speeds = Vec::new();
        for tick in 0..95 {
            moods.tick_guardian((27..67).contains(&tick));
            speeds.push((moods.tail_speed, moods.spikes.now));
        }
        assert!((speeds[25].0 - 0.125).abs() < 0.001);
        assert!((speeds[27].0 - 4.0).abs() < 1e-6);
        assert!((speeds[37].0 - 1.720).abs() < 0.01);
        assert!(speeds[66].1 < 0.001);
        assert!((speeds[94].1 - 0.823).abs() < 0.01);
    }

    /// The right wing of a chicken that lands after 30 ticks (`1.21.11-shots-kinds4/chickens_land`, oracle
    /// run 52207162830).
    #[test]
    fn a_chicken_folds_its_wings_when_it_lands() {
        let mut moods = Moods::new(MoodKind::of("minecraft:chicken").unwrap(), 5);
        for tick in 1..=36u8 {
            moods.tick_wings(tick > 30);
            for (age, real) in [
                (22.4, 1.7317),
                (30.3, 1.6187),
                (32.4, 0.3836),
                (34.04, 0.1872),
                (35.4, 0.0),
            ] {
                if (f32::from(tick)..f32::from(tick) + 1.0).contains(&age) {
                    let ours = moods.sample(age.fract()).flap;
                    assert!((ours - real).abs() < 0.002, "{age}: {ours}, {real}");
                }
            }
        }
    }

    #[test]
    fn a_sheep_eats_like_the_recorded_one() {
        for (at, down, angle) in [
            (1.70, 0.4250, 0.6283),
            (3.32, 0.8300, 0.6283),
            (4.68, 1.0000, 0.6686),
            (6.82, 1.0000, 0.8178),
            (9.50, 1.0000, 0.4130),
            (12.34, 1.0000, 0.7816),
            (16.76, 1.0000, 0.4085),
            (21.24, 1.0000, 0.7651),
            (25.72, 1.0000, 0.6731),
            (31.30, 1.0000, 0.4350),
            (37.60, 0.6000, 0.6283),
            (38.30, 0.4250, 0.6283),
            (39.00, 0.2500, 0.6283),
            (39.74, 0.0650, 0.6283),
        ] {
            let ours = eating(at);
            assert!((ours[0] - down).abs() < 0.002, "{at}: {ours:?}, {down}");
            assert!((ours[1] - angle).abs() < 0.002, "{at}: {ours:?}, {angle}");
        }
        let mut moods = Moods::new(MoodKind::Sheep, 1);
        moods.event(SHEEP_EATS);
        assert!((moods.sample(0.5).grazes - 0.125).abs() < 1e-6);
    }

    /// The recorded wings of two parrots: one starts in the air and lands after nine ticks
    /// (`1.21.11-model-mobs/b1_walk_small`, oracle run 52117287179), one stays in the air
    /// (`1.21.11-shots-kinds4/chickens_land`, 52207162830).
    #[test]
    fn a_parrot_beats_and_folds_its_wings_like_the_recorded_ones() {
        const LANDS: &[(f32, f32)] = &[
            (1.24, 0.3405),
            (1.74, 1.459),
            (2.18, 1.8509),
            (3.18, 0.2951),
            (4.58, 1.1601),
            (6.06, 1.3116),
            (7.84, 0.7483),
            (8.82, 1.9981),
            (9.22, 1.7908),
            (9.72, 1.012),
            (10.2, 0.2553),
            (10.7, 0.0012),
            (11.18, 0.1976),
            (11.9, 0.5499),
            (12.3, 0.5371),
            (12.88, 0.272),
            (13.4, 0.108),
            (13.94, 0.0077),
            (14.34, 0.0),
            (15.02, 0.0),
        ];
        const FLIES: &[(f32, f32)] = &[
            (9.78, 0.9042),
            (58.22, 1.6261),
            (72.56, 0.9972),
            (84.78, 1.0077),
            (98.38, 0.3988),
            (110.6, 1.5973),
        ];
        for (frames, lands) in [(LANDS, 9), (FLIES, u8::MAX)] {
            let mut moods = Moods::new(MoodKind::of("minecraft:parrot").unwrap(), 5);
            let mut frames = frames.iter().peekable();
            for tick in 1..=111u8 {
                moods.tick_wings(tick > lands);
                while let Some(&(age, real)) =
                    frames.next_if(|(age, _)| *age < f32::from(tick) + 1.0)
                {
                    let ours = moods.sample(age.fract()).flap;
                    assert!((ours - real).abs() < 0.001, "{age}: {ours}, {real}");
                }
            }
            assert!(frames.next().is_none());
        }
    }

    /// The recorded amounts at 11 moments of `1.21.11-model-horses/z3_horses`.
    #[test]
    fn a_horse_rears_and_grazes_like_the_recording() {
        let mut moods = Moods::new(MoodKind::Horse, 7);
        let mut ticks = vec![moods.sample(0.0)];
        for tick in 1..40 {
            moods.tick_horse(tick < 30, tick < 30);
            ticks.push(moods.sample(1.0));
        }
        let at = |time: f32| {
            let (a, b) = (ticks[time as usize], ticks[time as usize + 1]);
            let mix = |a: f32, b: f32| a + (b - a) * time.fract();
            [mix(a.rears, b.rears), mix(a.grazes, b.grazes)]
        };
        // The real one began at its 13th tick and ended at its 45th; both are moved here.
        for (time, rears, grazes) in [
            (0.26, 0.117, 0.117),
            (1.34, 0.5418, 0.5418),
            (2.48, 0.7978, 0.7978),
            (3.82, 0.9617, 0.9617),
            (5.04, 1.0, 1.0),
            (29.18, 0.9694, 0.919),
            (29.74, 0.8742, 0.667),
            (30.38, 0.7261, 0.4474),
            (30.98, 0.5619, 0.2854),
            (31.24, 0.4842, 0.2411),
        ] {
            let [rear, graze] = at(time);
            assert!((rear - rears).abs() < 1e-3, "{time}: rears {rear}, {rears}");
            assert!(
                (graze - grazes).abs() < 1e-3,
                "{time}: grazes {graze}, {grazes}"
            );
        }
    }

    /// Every recorded step of `01_rear` and `01_graze`: the amount before a tick and after it.
    #[test]
    fn a_horse_turned_round_at_any_height_follows_the_recorded_steps() {
        const RISES: &[(f32, f32)] = &[
            (0.000, 0.450),
            (0.152, 0.541),
            (0.174, 0.554),
            (0.197, 0.568),
            (0.255, 0.603),
            (0.297, 0.628),
            (0.386, 0.682),
            (0.450, 0.720),
            (0.506, 0.753),
            (0.541, 0.775),
            (0.554, 0.782),
            (0.556, 0.784),
            (0.603, 0.812),
            (0.628, 0.827),
            (0.682, 0.859),
            (0.692, 0.865),
            (0.753, 0.902),
            (0.783, 0.919),
            (0.792, 0.925),
            (0.812, 0.937),
            (0.827, 0.946),
            (0.848, 0.959),
            (0.859, 0.965),
            (0.865, 0.969),
            (0.882, 0.979),
            (0.925, 1.000),
            (0.946, 1.000),
            (0.959, 1.000),
            (0.969, 1.000),
            (0.979, 1.000),
        ];
        const COMES_DOWN: &[(f32, f32)] = &[
            (0.004, 0.000),
            (0.022, 0.000),
            (0.030, 0.000),
            (0.040, 0.000),
            (0.060, 0.000),
            (0.131, 0.004),
            (0.191, 0.030),
            (0.213, 0.040),
            (0.255, 0.060),
            (0.385, 0.131),
            (0.417, 0.152),
            (0.450, 0.174),
            (0.475, 0.191),
            (0.483, 0.197),
            (0.504, 0.213),
            (0.556, 0.255),
            (0.691, 0.385),
            (0.775, 0.483),
            (0.791, 0.504),
            (0.830, 0.556),
            (0.902, 0.663),
            (0.920, 0.692),
            (0.965, 0.768),
            (0.979, 0.792),
            (1.000, 0.830),
        ];
        const LOWERS: &[(f32, f32)] = &[
            (0.000, 0.450),
            (0.095, 0.507),
            (0.118, 0.521),
            (0.263, 0.608),
            (0.450, 0.720),
            (0.607, 0.815),
            (0.679, 0.858),
            (0.720, 0.882),
            (0.729, 0.887),
            (0.750, 0.900),
            (0.780, 0.918),
            (0.805, 0.933),
            (0.815, 0.939),
            (0.887, 0.982),
            (0.900, 0.990),
            (0.933, 1.000),
            (0.939, 1.000),
            (0.979, 1.000),
        ];
        const LIFTS: &[(f32, f32)] = &[
            (0.013, 0.000),
            (0.018, 0.000),
            (0.021, 0.000),
            (0.065, 0.000),
            (0.105, 0.013),
            (0.116, 0.019),
            (0.118, 0.021),
            (0.179, 0.058),
            (0.241, 0.095),
            (0.258, 0.105),
            (0.274, 0.114),
            (0.276, 0.116),
            (0.280, 0.118),
            (0.402, 0.192),
            (0.479, 0.237),
            (0.513, 0.258),
            (0.521, 0.263),
            (0.539, 0.274),
            (0.544, 0.276),
            (0.550, 0.280),
            (0.720, 0.382),
            (0.754, 0.402),
            (0.918, 0.501),
            (0.939, 0.513),
            (0.990, 0.544),
            (1.000, 0.550),
        ];
        for (steps, up) in [(RISES, true), (COMES_DOWN, false)] {
            for &(before, after) in steps {
                let mut moods = Moods::new(MoodKind::Horse, 7);
                moods.rears.now = before;
                moods.tick_horse(up, false);
                let ours = moods.rears.now;
                assert!(
                    (ours - after).abs() < 1.5e-3,
                    "rears {up} {before}: {ours}, {after}"
                );
            }
        }
        for (steps, down) in [(LOWERS, true), (LIFTS, false)] {
            for &(before, after) in steps {
                let mut moods = Moods::new(MoodKind::Horse, 7);
                moods.grazes.now = before;
                moods.tick_horse(false, down);
                let ours = moods.grazes.now;
                assert!(
                    (ours - after).abs() < 1.5e-3,
                    "grazes {down} {before}: {ours}, {after}"
                );
            }
        }
    }

    #[test]
    fn a_hop_ends_after_ten_ticks_and_a_ram_after_twenty() {
        let mut rabbit = Moods::new(MoodKind::Rabbit, 1);
        rabbit.event(HOP);
        assert_eq!(rabbit.sample(0.5).hop, 0.05);
        let mut goat = Moods::new(MoodKind::Goat, 1);
        goat.event(GOAT_LOWERS);
        goat.ram.walk(true, 0.05, 0.1, 1.0);
        assert_eq!(goat.sample(1.0).ram, 0.05);
    }
}
