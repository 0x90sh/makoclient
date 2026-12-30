//! The sounds the local player makes by moving: footsteps, swimming, the
//! splash, the fall damage thuds and the crystal chime. The server never sends
//! these back to the player who made them.

use mako_audio::Category;
use mako_physics_v774::{Aabb, CollisionWorld};
use mako_world_v774::block_sounds::{self, Role, SoundGroup};
use mako_world_v774::{BlockRegistry, BlockState, World};

use crate::v774_sounds::Sounds;

const WALK_FACTOR: f64 = 0.6;
const FEET_PROBE: f64 = 0.2;
const SWIM_FACTOR: f64 = 0.35;
const SPLASH_FACTOR: f64 = 0.2;
const SPLASH_HIGH_SPEED: f32 = 0.25;
const SMALL_FALL_MAX_DAMAGE: f32 = 4.0;
const CONSUME_LEAD: i64 = 7;
const CHIME_COOLDOWN: u64 = 20;
const CHIME_DECAY: f32 = 0.997;
const CHIME_GAIN: f32 = 0.07;
const SWIM_EVENT: &str = "entity.player.swim";
const SPLASH_EVENT: &str = "entity.player.splash";
const SPLASH_FAST_EVENT: &str = "entity.player.splash.high_speed";
const SMALL_FALL_EVENT: &str = "entity.player.small_fall";
const BIG_FALL_EVENT: &str = "entity.player.big_fall";
const CHIME_EVENT: &str = "block.amethyst_block.chime";
const POWDER_SNOW_EVENT: &str = "item.bucket.empty_powder_snow";
const HONEY_EVENT: &str = "block.honey_block.slide";
pub const HONEY_SLIDE_CHANCE: f32 = 0.2;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MotionKind {
    Step,
    WaterStep {
        volume: f32,
    },
    Swim {
        volume: f32,
    },
    Splash {
        volume: f32,
    },
    Fall {
        damage: f32,
    },
    Place {
        state: BlockState,
    },
    /// Landing on honey, or sliding down its side, which is heard by chance.
    Honey {
        chance: f32,
    },
    /// A bite or sip of the item being consumed.
    Consume {
        drink: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MotionSound {
    pub kind: MotionKind,
    pub at: [f64; 3],
    /// Where to look for the block under the feet, see [`feet_probe`].
    pub probe: [f64; 3],
    pub tick: u64,
}

/// What one movement tick did, as far as sound is concerned.
#[derive(Debug, Clone, Copy, Default)]
pub struct Motion {
    pub moved: [f64; 3],
    pub velocity: [f64; 3],
    pub on_ground: bool,
    pub climbing: bool,
    pub sneaking: bool,
    pub swimming: bool,
    pub in_water: bool,
    pub flying: bool,
    pub spectator: bool,
    pub may_fly: bool,
    pub support_air: bool,
    pub on_rails: bool,
    pub fall_damage: f32,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct StepTracker {
    walked: f64,
    next_step: f64,
    was_in_water: Option<bool>,
}

fn speed(v: [f64; 3], side: f64) -> f64 {
    (v[0] * v[0] * side + v[1] * v[1] + v[2] * v[2] * side).sqrt()
}

impl StepTracker {
    pub fn new() -> Self {
        Self {
            walked: 0.0,
            next_step: 1.0,
            was_in_water: None,
        }
    }

    /// A tracker that has already walked `fraction` of the way to its first step, as one that
    /// kept its walked distance from an earlier stretch of play.
    pub fn with_phase(fraction: f64) -> Self {
        Self {
            walked: fraction.clamp(0.0, 0.999),
            next_step: 1.0,
            was_in_water: None,
        }
    }

    /// Runs one tick, pushing what it makes to `out`.
    pub fn tick(&mut self, motion: &Motion, out: &mut Vec<MotionKind>) {
        if self.next_step == 0.0 {
            self.next_step = 1.0;
        }
        let was_in_water = self.was_in_water.replace(motion.in_water);
        if was_in_water == Some(false) && motion.in_water {
            let volume = (speed(motion.velocity, 0.2) * SPLASH_FACTOR).min(1.0) as f32;
            out.push(MotionKind::Splash { volume });
        }
        if motion.fall_damage >= 1.0 && !motion.may_fly {
            out.push(MotionKind::Fall {
                damage: motion.fall_damage,
            });
        }
        if motion.flying || motion.spectator || (motion.sneaking && motion.on_ground) {
            return;
        }
        let [dx, dy, dz] = motion.moved;
        let distance = if motion.climbing {
            (dx * dx + dy * dy + dz * dz).sqrt()
        } else {
            (dx * dx + dz * dz).sqrt()
        };
        self.walked += distance * WALK_FACTOR;
        if self.walked <= self.next_step || motion.support_air {
            return;
        }
        if motion.in_water {
            self.next_step = self.walked.floor() + 1.0;
            let swim = (speed(motion.velocity, 0.2) * SWIM_FACTOR).min(1.0) as f32;
            if motion.on_ground && !motion.swimming {
                out.push(MotionKind::WaterStep { volume: swim });
                return;
            }
            if motion.swimming || (!motion.on_ground && !motion.climbing) {
                out.push(MotionKind::Swim { volume: swim });
                return;
            }
        }
        let allowed = !motion.swimming
            && (motion.on_ground
                || motion.climbing
                || (motion.sneaking && dy == 0.0)
                || motion.on_rails);
        // A step that falls due in the air waits for the next tick that touches something,
        // the real client's bouncing on slime and the fall off a ledge both show it.
        if allowed {
            self.next_step = self.walked.floor() + 1.0;
            out.push(MotionKind::Step);
        }
    }
}

const SUPPORT_SLACK: f64 = 1e-6;
const HALF_WIDTH: f64 = 0.3;

/// The block under `p` that holds the feet at height `feet_y` up: of the blocks the player's
/// width covers, whose collision top reaches the feet, the one whose centre is nearest `centre`.
fn holding_cell(
    world: &impl CollisionWorld,
    p: [f64; 3],
    feet_y: f64,
    centre: [f64; 3],
    boxes: &mut Vec<Aabb>,
) -> Option<[i32; 2]> {
    let probe = (feet_y - FEET_PROBE).floor() as i32;
    let mut best: Option<(f64, [i32; 2])> = None;
    let (x0, x1) = (
        (p[0] - HALF_WIDTH).floor() as i32,
        (p[0] + HALF_WIDTH).floor() as i32,
    );
    let (z0, z1) = (
        (p[2] - HALF_WIDTH).floor() as i32,
        (p[2] + HALF_WIDTH).floor() as i32,
    );
    for x in x0..=x1 {
        for z in z0..=z1 {
            let holds = [probe + 1, probe, probe - 1].into_iter().any(|y| {
                boxes.clear();
                world.block_boxes(x, y, z, boxes);
                boxes.iter().any(|b| b.max_y >= feet_y - SUPPORT_SLACK)
            });
            if !holds {
                continue;
            }
            let dx = f64::from(x) + 0.5 - centre[0];
            let dz = f64::from(z) + 0.5 - centre[2];
            let distance = dx * dx + dz * dz;
            if best.is_none_or(|(d, _)| distance < d) {
                best = Some((distance, [x, z]));
            }
        }
    }
    best.map(|(_, cell)| cell)
}

/// Where to look for the block under the feet. The real client takes the block that holds the
/// player up; a player who has just walked off a higher block is still held by the old one for
/// a tick, so when nothing under `at` reaches the feet the blocks under `from` count.
pub fn feet_probe(world: &impl CollisionWorld, at: [f64; 3], from: [f64; 3]) -> [f64; 3] {
    let mut boxes = Vec::new();
    let before = [from[0], at[1], from[2]];
    for p in [at, before] {
        if let Some([x, z]) = holding_cell(world, p, at[1], at, &mut boxes) {
            return [f64::from(x) + 0.5, at[1], f64::from(z) + 0.5];
        }
    }
    at
}

/// Whether the bite or sip of a consumable that takes `duration` ticks is due on the tick that
/// starts with `used` ticks of use behind it: every fourth tick of the last stretch, and on the
/// tick the item runs out.
pub fn consume_due(duration: u32, used: u32) -> bool {
    let remaining = i64::from(duration) - i64::from(used);
    remaining <= i64::from(duration) - CONSUME_LEAD && remaining % 4 == 0
}

/// Whether the bite of another player throws crumbs: the same ticks as the own ones, but not the last,
/// which the server ends (`1.21.11-other-players/bot_eats`, oracle run 52186080950: use ticks 8 to 28).
pub fn other_bite_due(duration: u32, used: u32) -> bool {
    used < duration && consume_due(duration, used)
}

/// The thud of a landing that costs `damage` health.
pub fn fall_event(damage: f32) -> &'static str {
    if damage <= SMALL_FALL_MAX_DAMAGE {
        SMALL_FALL_EVENT
    } else {
        BIG_FALL_EVENT
    }
}

/// The decaying strength of the chime of crystal blocks.
#[derive(Debug, Clone, Copy, Default)]
pub struct Chime {
    last: Option<u64>,
    intensity: f32,
}

impl Chime {
    /// The volume and pitch of the chime due at `tick`, `None` while it rests.
    pub fn due(&mut self, tick: u64, roll: f32) -> Option<(f32, f32)> {
        let since = match self.last {
            Some(last) => {
                let since = tick.saturating_sub(last);
                if since < CHIME_COOLDOWN {
                    return None;
                }
                since
            }
            None => 0,
        };
        self.last = Some(tick);
        self.intensity =
            (self.intensity * CHIME_DECAY.powi(since.min(1 << 20) as i32) + CHIME_GAIN).min(1.0);
        Some((
            0.1 + self.intensity * 1.2,
            0.5 + self.intensity * roll * 1.2,
        ))
    }
}

fn feet_block(world: &World, registry: &BlockRegistry, at: [f64; 3]) -> Option<[i32; 3]> {
    let x = at[0].floor() as i32;
    let z = at[2].floor() as i32;
    let y = (at[1] - FEET_PROBE).floor() as i32;
    [y, y - 1].into_iter().find_map(|y| {
        let state = world.block(x, y, z)?;
        (!registry.is_air(state)).then_some([x, y, z])
    })
}

fn group_at<'a>(
    world: &World,
    registry: &'a BlockRegistry,
    at: [i32; 3],
) -> Option<(&'a str, &'static SoundGroup)> {
    let state = world.block(at[0], at[1], at[2])?;
    if registry.is_air(state) {
        return None;
    }
    let name = registry.short_name(state)?;
    Some((name, block_sounds::group_of_state(registry, state)?))
}

/// Plays one movement sound of the local player.
pub fn play(
    sound: &MotionSound,
    world: &World,
    registry: &BlockRegistry,
    sounds: &mut Sounds,
    chime: &mut Chime,
) {
    let at = sound.at;
    let feet = feet_block(world, registry, sound.probe);
    if let MotionKind::Place { state } = sound.kind {
        // It comes out of a bucket (`powder_snow_bucket_top`, Oracle run 52152047270).
        if registry.short_name(state) == Some("powder_snow") {
            sounds.play_event(POWDER_SNOW_EVENT, Some(at), 1.0, 0.8, Category::Block);
            return;
        }
        if let Some(place) =
            block_sounds::group_of_state(registry, state).and_then(|group| group.sound(Role::Place))
        {
            sounds.play_block(place, at, Category::Block);
        }
        return;
    }
    let below = feet.and_then(|pos| group_at(world, registry, pos));
    match sound.kind {
        MotionKind::Step => {
            let Some(pos) = feet else {
                return;
            };
            let upper = group_at(world, registry, [pos[0], pos[1] + 1, pos[2]]);
            for step in block_sounds::step_sounds(below, upper)
                .sounds
                .into_iter()
                .flatten()
            {
                sounds.play_block(step, at, Category::Player);
            }
            if let Some((name, _)) = below
                && block_sounds::is_crystal(name)
                && let Some((volume, pitch)) = chime.due(sound.tick, sounds.roll())
            {
                sounds.play_player(CHIME_EVENT, at, volume, pitch);
            }
        }
        MotionKind::WaterStep { volume } => {
            sounds.play_swim(SWIM_EVENT, at, volume);
            if let Some(muffled) = below.and_then(|(_, group)| group.sound(Role::Muffled)) {
                sounds.play_block(muffled, at, Category::Player);
            }
        }
        MotionKind::Swim { volume } => sounds.play_swim(SWIM_EVENT, at, volume),
        MotionKind::Splash { volume } => {
            let event = if volume < SPLASH_HIGH_SPEED {
                SPLASH_EVENT
            } else {
                SPLASH_FAST_EVENT
            };
            sounds.play_swim(event, at, volume);
        }
        MotionKind::Honey { chance } => {
            if sounds.roll() < chance {
                sounds.play_player(HONEY_EVENT, at, 1.0, 1.0);
            }
        }
        MotionKind::Place { .. } => {}
        MotionKind::Consume { drink } => sounds.play_consume(drink, at),
        MotionKind::Fall { damage } => {
            sounds.play_player(fall_event(damage), at, 1.0, 1.0);
            if let Some(landing) = below.and_then(|(_, group)| group.sound(Role::Fall)) {
                sounds.play_block(landing, at, Category::Player);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The crumbs of a 32 tick meal appeared on the real client with the use counter at 9, 13,
    /// 17, 21, 25 and 29 (a tick after the counter read 8 to 28 before it) and the 16 piece burst
    /// as the meal ended (`1.21.11-use-particles`, Oracle run 50546871048).
    #[test]
    fn bites_are_due_where_the_real_crumbs_appeared() {
        let due: Vec<u32> = (0..=32).filter(|used| consume_due(32, *used)).collect();
        assert_eq!(due, [8, 12, 16, 20, 24, 28, 32]);
    }

    #[test]
    fn others_throw_crumbs_where_the_real_ones_did() {
        let due: Vec<u32> = (0..=40).filter(|used| other_bite_due(32, *used)).collect();
        assert_eq!(due, [8, 12, 16, 20, 24, 28]);
    }

    fn walk(distance: f64) -> Motion {
        Motion {
            moved: [distance, 0.0, 0.0],
            on_ground: true,
            ..Motion::default()
        }
    }

    fn run(tracker: &mut StepTracker, motion: &Motion, ticks: usize) -> Vec<MotionKind> {
        let mut out = Vec::new();
        for _ in 0..ticks {
            tracker.tick(motion, &mut out);
        }
        out
    }

    #[test]
    fn twenty_blocks_of_walking_make_twelve_steps() {
        let mut tracker = StepTracker::new();
        let out = run(&mut tracker, &walk(0.2), 100);
        assert!((11..=12).contains(&out.len()), "{}", out.len());
        let mut tracker = StepTracker::new();
        let out = run(&mut tracker, &walk(0.28), 71);
        assert!((11..=12).contains(&out.len()), "{}", out.len());
    }

    #[test]
    fn the_first_step_is_due_after_a_walked_distance_above_one() {
        let mut tracker = StepTracker::new();
        let out = run(&mut tracker, &walk(1.0 / 0.6 - 0.01), 1);
        assert!(out.is_empty());
        let out = run(&mut tracker, &walk(0.02), 1);
        assert_eq!(out, [MotionKind::Step]);
    }

    #[test]
    fn nothing_sounds_in_the_air_sneaking_on_the_ground_flying_or_in_spectator() {
        for motion in [
            Motion {
                on_ground: false,
                ..walk(5.0)
            },
            Motion {
                sneaking: true,
                ..walk(5.0)
            },
            Motion {
                flying: true,
                ..walk(5.0)
            },
            Motion {
                spectator: true,
                ..walk(5.0)
            },
            Motion {
                swimming: true,
                ..walk(5.0)
            },
        ] {
            let mut tracker = StepTracker::new();
            assert!(run(&mut tracker, &motion, 5).is_empty());
        }
    }

    #[test]
    fn a_step_over_air_waits_and_keeps_its_mark() {
        let mut tracker = StepTracker::new();
        let over_air = Motion {
            support_air: true,
            ..walk(3.0)
        };
        assert!(run(&mut tracker, &over_air, 3).is_empty());
        assert_eq!(run(&mut tracker, &walk(0.0), 1), [MotionKind::Step]);
    }

    #[test]
    fn climbing_counts_the_vertical_distance_too() {
        let mut tracker = StepTracker::new();
        let ladder = Motion {
            moved: [0.0, 0.5, 0.0],
            on_ground: false,
            climbing: true,
            ..Motion::default()
        };
        let out = run(&mut tracker, &ladder, 4);
        assert_eq!(out, [MotionKind::Step]);
    }

    #[test]
    fn sneaking_in_the_air_counts_only_without_vertical_movement() {
        let mut tracker = StepTracker::new();
        let hanging = Motion {
            sneaking: true,
            on_ground: false,
            ..walk(5.0)
        };
        assert_eq!(run(&mut tracker, &hanging, 1), [MotionKind::Step]);
        let mut tracker = StepTracker::new();
        let falling = Motion {
            moved: [5.0, -0.5, 0.0],
            ..hanging
        };
        assert!(run(&mut tracker, &falling, 1).is_empty());
    }

    #[test]
    fn rails_allow_a_step_off_the_ground() {
        let mut tracker = StepTracker::new();
        let rails = Motion {
            on_ground: false,
            on_rails: true,
            ..walk(5.0)
        };
        assert_eq!(run(&mut tracker, &rails, 1), [MotionKind::Step]);
    }

    #[test]
    fn walking_on_the_bottom_of_water_swims_and_swimming_scales_by_speed() {
        let mut tracker = StepTracker::new();
        let wading = Motion {
            in_water: true,
            velocity: [0.1, 0.0, 0.0],
            ..walk(5.0)
        };
        let out = run(&mut tracker, &wading, 1);
        let [MotionKind::WaterStep { volume }] = out[..] else {
            panic!("{out:?}");
        };
        assert!((volume - (0.1f64 * 0.2f64.sqrt() * 0.35) as f32).abs() < 1e-6);
        let mut tracker = StepTracker::new();
        let swimming = Motion {
            in_water: true,
            on_ground: false,
            swimming: true,
            velocity: [0.0, 10.0, 0.0],
            ..walk(5.0)
        };
        assert_eq!(
            run(&mut tracker, &swimming, 1),
            [MotionKind::Swim { volume: 1.0 }]
        );
    }

    #[test]
    fn touching_water_splashes_once_and_not_on_the_first_tick() {
        let mut tracker = StepTracker::new();
        let wet = Motion {
            in_water: true,
            ..Motion::default()
        };
        assert!(run(&mut tracker, &wet, 1).is_empty());
        let mut tracker = StepTracker::new();
        run(&mut tracker, &Motion::default(), 1);
        let diving = Motion {
            velocity: [0.0, -1.0, 0.0],
            ..wet
        };
        let out = run(&mut tracker, &diving, 2);
        assert_eq!(out, [MotionKind::Splash { volume: 0.2 }]);
    }

    #[test]
    fn a_hard_landing_makes_a_fall_sound_unless_the_player_may_fly() {
        let mut tracker = StepTracker::new();
        let landing = Motion {
            fall_damage: 5.0,
            ..Motion::default()
        };
        assert_eq!(
            run(&mut tracker, &landing, 1),
            [MotionKind::Fall { damage: 5.0 }]
        );
        let flier = Motion {
            may_fly: true,
            ..landing
        };
        assert!(run(&mut tracker, &flier, 1).is_empty());
        let soft = Motion {
            fall_damage: 0.0,
            ..landing
        };
        assert!(run(&mut tracker, &soft, 1).is_empty());
    }

    #[test]
    fn the_chime_rests_twenty_ticks_and_builds_up() {
        let mut chime = Chime::default();
        let (volume, pitch) = chime.due(100, 0.5).unwrap();
        assert!((volume - (0.1 + 0.07 * 1.2)).abs() < 1e-6);
        assert!((pitch - (0.5 + 0.07 * 0.5 * 1.2)).abs() < 1e-6);
        assert!(chime.due(119, 0.5).is_none());
        let (again, _) = chime.due(120, 0.5).unwrap();
        assert!(again > volume);
        for tick in 1..100 {
            chime.due(120 + tick * 20, 1.0);
        }
        let (loud, pitch) = chime.due(10_000, 1.0).unwrap();
        assert!(loud <= 1.3 + 1e-6 && pitch <= 1.7 + 1e-6);
    }
}
