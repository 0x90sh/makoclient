//! The sounds that go on around the player and change while they play: under water, on wings, in a
//! minecart, and the ambience of the place with its mood. The real client makes all of them by
//! itself, without a packet.
//!
//! The curves come from recordings that hold every playing sound's volume and pitch of every tick
//! (`1.21.11-loop-sounds` run 52216232813, `1.21.11-place-sounds` run 52216244073); the names,
//! chances and distances of the places are the biomes' own data.
//!
//! What a server can start is limited: a few loops of each kind, whatever it sends.

use mako_audio::{Category, LiveSound, LiveState};
use mako_physics_v774::{BlockKind, CollisionWorld};
use mako_world_v774::World;
use mako_world_v774::environment::{Mood, PlaceAmbience};
use rustc_hash::FxHashMap;

use crate::v774_block_noises::Noise;
use crate::v774_sounds::Sounds;

/// Ticks a loop needs from silence to full volume, and how many of them leaving takes back at once.
const FADE: i32 = 40;
pub const WATER_FALL: i32 = 2;
pub const PLACE_FALL: i32 = 1;
/// Loops of earlier dives that are still fading out.
const MAX_DIVES: usize = 4;
const MAX_ADDITIONS: usize = 8;
const MAX_PLACES: usize = 6;
/// Sounds that go along with the player; the ones above this stay where they began.
const MAX_ALONG: usize = 4;
/// Minecarts that are heard rolling at once, and how far away one is still followed. It is silent
/// from 16 blocks on.
const MAX_CARTS: usize = 8;
const CART_RANGE: f64 = 24.0;
const CART_PITCH_STEP: f32 = 0.0025;
/// Slower than this a cart makes no noise.
const CART_STILL: f64 = 0.01;
const PORTAL_EVENT: &str = "block.portal.trigger";
const PORTAL_VOLUME: f32 = 0.25;
/// Ticks of gliding before the wind is heard, and until it is as loud as the speed makes it.
const GLIDE_SILENT: u32 = 20;
const GLIDE_FULL: u32 = 40;

fn state(volume: f32, pitch: f32, at: [f64; 3]) -> LiveState {
    LiveState { volume, pitch, at }
}

/// The wind around a glider: its volume and pitch in tick `ticks` of the flight at `speed` blocks a
/// tick.
pub fn wind(ticks: u32, speed: f64) -> (f32, f32) {
    let loud = (speed * speed / 4.0).min(1.0) as f32;
    let volume = if ticks < GLIDE_SILENT {
        0.0
    } else if ticks < GLIDE_FULL {
        loud * (ticks - GLIDE_SILENT) as f32 / (GLIDE_FULL - GLIDE_SILENT) as f32
    } else {
        loud
    };
    (volume, 1.0 + (volume - 0.8).max(0.0))
}

/// How loud a cart rolls that goes `speed` blocks a tick, heard from outside and from inside.
pub fn rolling(speed: f64) -> [f32; 2] {
    if speed < CART_STILL {
        return [0.0; 2];
    }
    [speed.min(0.5) * 0.7, speed.min(1.0) * 0.75].map(|v| v as f32)
}

/// The pitch of a rolling cart after another tick: it climbs from nothing and starts over once the
/// cart has stood still.
pub fn cart_pitch(before: f32, volume: f32) -> f32 {
    if volume > 0.0 {
        (before + CART_PITCH_STEP).min(1.0)
    } else {
        0.0
    }
}

/// A bubble column the player's box is in, taken in by 0.4 blocks at its top and bottom: all 42
/// entries of the recording fit, the whole box or the feet alone do not.
pub fn column_at(world: &impl CollisionWorld, feet: [f64; 3], height: f64) -> Option<bool> {
    const HALF_WIDTH: f64 = 0.299;
    const INSET: f64 = 0.401;
    let span = |low: f64, high: f64| low.floor() as i32..=high.floor() as i32;
    let [x, y, z] = feet;
    for x in span(x - HALF_WIDTH, x + HALF_WIDTH) {
        for y in span(y + INSET, y + height - INSET) {
            for z in span(z - HALF_WIDTH, z + HALF_WIDTH) {
                match world.block_physics(x, y, z).kind {
                    BlockKind::BubbleColumnUp => return Some(true),
                    BlockKind::BubbleColumnDown => return Some(false),
                    _ => {}
                }
            }
        }
    }
    None
}

/// The odd noise a tick under water starts by chance: 114, 15 and 2 of 13,706 ticks did.
fn addition(roll: f32) -> Option<&'static str> {
    if roll < 0.0001 {
        Some("ambient.underwater.loop.additions.ultra_rare")
    } else if roll < 0.001 {
        Some("ambient.underwater.loop.additions.rare")
    } else if roll < 0.01 {
        Some("ambient.underwater.loop.additions")
    } else {
        None
    }
}

/// The darkness around the player adds up to a sound.
#[derive(Debug, Default)]
struct Gloom(f32);

impl Gloom {
    /// One tick that looked at a block with this light; whether the sound is due.
    fn look(&mut self, sky: u8, block: u8, tick_delay: i32) -> bool {
        self.0 -= if sky > 0 {
            f32::from(sky) / 15.0 * 0.001
        } else {
            (f32::from(block) - 1.0) / tick_delay as f32
        };
        if self.0 >= 1.0 {
            self.0 = 0.0;
            return true;
        }
        self.0 = self.0.max(0.0);
        false
    }
}

/// Where a mood sounds: past the dark block, seen from the eyes.
fn mood_place(eye: [f64; 3], block: [i32; 3], offset: f64) -> [f64; 3] {
    let away: [f64; 3] = std::array::from_fn(|i| f64::from(block[i]) + 0.5 - eye[i]);
    let distance = away.iter().map(|v| v * v).sum::<f64>().sqrt();
    std::array::from_fn(|i| eye[i] + away[i] / distance.max(1e-6) * (distance + offset))
}

/// The volume of a loop that comes and goes, in ticks.
#[derive(Debug, Clone, Copy, Default)]
pub struct Fade {
    ticks: i32,
}

impl Fade {
    /// One tick towards full (`wanted`) or `fall` steps towards silence: the volume, `None` once the
    /// loop has ended.
    pub fn step(&mut self, wanted: bool, fall: i32) -> Option<f32> {
        self.ticks = (self.ticks + if wanted { 1 } else { -fall }).min(FADE);
        (self.ticks >= 0).then_some(self.ticks as f32 / FADE as f32)
    }
}

struct Loop {
    sound: LiveSound,
    fade: Fade,
}

impl Loop {
    /// Whether it still plays after this tick.
    fn tick(&mut self, wanted: bool, fall: i32, at: [f64; 3]) -> bool {
        let volume = self.fade.step(wanted, fall);
        self.sound.set(state(volume.unwrap_or(0.0), 1.0, at));
        volume.is_some()
    }
}

struct PlaceLoop {
    event: Box<str>,
    playing: Loop,
}

struct Ride {
    cart: i32,
    dry: LiveSound,
    wet: LiveSound,
}

/// What the loops need to know about a tick.
pub struct Around<'a> {
    pub world: &'a World,
    pub feet: [f64; 3],
    pub eye: [f64; 3],
    pub under_water: bool,
    /// How fast the player glides, if it does.
    pub gliding: Option<f64>,
    /// In a bubble column that goes up (`true`) or down.
    pub column: Option<bool>,
    /// A nether portal began to pull at the player in this tick.
    pub portal: bool,
    /// The entity the player sits in.
    pub vehicle: Option<i32>,
    pub ambience: Option<&'a PlaceAmbience>,
}

#[derive(Default)]
pub struct LoopSounds {
    dives: Vec<Loop>,
    /// The odd noises of the deep: they stop when the eyes leave the water.
    additions: Vec<LiveSound>,
    was_under: bool,
    in_column: bool,
    glide: Option<(LiveSound, u32)>,
    /// The pitch every rolling cart has reached, by entity id.
    pitches: FxHashMap<i32, f32>,
    carts: Vec<(i32, LiveSound)>,
    ride: Option<Ride>,
    places: Vec<PlaceLoop>,
    gloom: Gloom,
    along: Vec<(LiveSound, LiveState)>,
}

impl LoopSounds {
    /// The player left the world or the dimension.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Plays `noise` at the player's feet from now on, wherever they go.
    pub fn go_along(&mut self, noise: &Noise, feet: [f64; 3], sounds: &Sounds) {
        if self.along.len() >= MAX_ALONG {
            sounds.play_noise(&Noise {
                at: feet,
                ..noise.clone()
            });
            return;
        }
        let start = state(noise.volume, noise.pitch, feet);
        let sound = sounds.follow(noise.event, noise.category, Some(feet), false, start);
        self.along.push((sound, start));
    }

    pub fn tick(&mut self, around: &Around<'_>, sounds: &mut Sounds) {
        self.along.retain(|(sound, _)| !sound.ended());
        for (sound, start) in &self.along {
            sound.set(state(start.volume, start.pitch, around.feet));
        }
        self.dive(around, sounds);
        self.bubble(around, sounds);
        if around.portal {
            let pitch = 0.8 + 0.4 * sounds.roll();
            sounds.play_event(PORTAL_EVENT, None, PORTAL_VOLUME, pitch, Category::Ambient);
        }
        self.glide(around, sounds);
        self.roll(around, sounds);
        self.place(around, sounds);
    }

    fn dive(&mut self, around: &Around<'_>, sounds: &mut Sounds) {
        let under = around.under_water;
        let start = |volume| state(volume, 1.0, around.feet);
        let was_under = std::mem::replace(&mut self.was_under, under);
        if under != was_under {
            let event = if under {
                "ambient.underwater.enter"
            } else {
                "ambient.underwater.exit"
            };
            sounds.play_event(event, Some(around.feet), 1.0, 1.0, Category::Ambient);
        }
        if under && !was_under && self.dives.len() < MAX_DIVES {
            self.dives.push(Loop {
                sound: sounds.follow(
                    "ambient.underwater.loop",
                    Category::Ambient,
                    None,
                    true,
                    start(0.0),
                ),
                fade: Fade::default(),
            });
        }
        self.dives
            .retain_mut(|dive| dive.tick(under, WATER_FALL, around.feet));
        self.additions.retain(|sound| under && !sound.ended());
        if !under || self.additions.len() >= MAX_ADDITIONS {
            return;
        }
        if let Some(event) = addition(sounds.roll()) {
            self.additions
                .push(sounds.follow(event, Category::Ambient, None, false, start(1.0)));
        }
    }

    fn bubble(&mut self, around: &Around<'_>, sounds: &Sounds) {
        let inside = around.column.is_some();
        if let Some(up) = around.column.filter(|_| !self.in_column) {
            let event = if up {
                "block.bubble_column.upwards_inside"
            } else {
                "block.bubble_column.whirlpool_inside"
            };
            sounds.play_event(event, Some(around.feet), 1.0, 1.0, Category::Player);
        }
        self.in_column = inside;
    }

    fn glide(&mut self, around: &Around<'_>, sounds: &Sounds) {
        let Some(speed) = around.gliding else {
            self.glide = None;
            return;
        };
        let (sound, ticks) = self.glide.get_or_insert_with(|| {
            let start = state(0.0, 1.0, around.feet);
            let place = Some(around.feet);
            (
                sounds.follow("item.elytra.flying", Category::Player, place, true, start),
                0,
            )
        });
        *ticks += 1;
        let (volume, pitch) = wind(*ticks, speed);
        sound.set(state(volume, pitch, around.feet));
    }

    fn roll(&mut self, around: &Around<'_>, sounds: &Sounds) {
        let world = around.world;
        let mut near = Vec::new();
        let mut pitches = std::mem::take(&mut self.pitches);
        for entity in world.entities.iter() {
            let cart = world
                .registries
                .entity_type_name(entity.kind)
                .is_some_and(|name| name.ends_with("minecart"));
            if !cart {
                continue;
            }
            let speed = entity.velocity[0].hypot(entity.velocity[2]);
            let [outside, inside] = rolling(speed);
            let old = pitches.get(&entity.id).copied().unwrap_or(0.0);
            let pitch = cart_pitch(old, outside);
            if pitch > 0.0 {
                self.pitches.insert(entity.id, pitch);
            }
            let away: f64 = (0..3)
                .map(|i| (entity.position[i] - around.eye[i]).powi(2))
                .sum();
            if around.vehicle == Some(entity.id) {
                self.sit(entity.id, inside, around, sounds);
            }
            if outside > 0.0 && away < CART_RANGE * CART_RANGE {
                near.push((away, entity.id, state(outside, pitch, entity.position)));
            }
        }
        pitches.clear();
        if self
            .ride
            .as_ref()
            .is_some_and(|ride| around.vehicle != Some(ride.cart))
        {
            self.ride = None;
        }
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        near.truncate(MAX_CARTS);
        self.carts
            .retain(|(id, _)| near.iter().any(|(_, cart, _)| cart == id));
        for (_, id, now) in near {
            match self.carts.iter().find(|(cart, _)| *cart == id) {
                Some((_, sound)) => sound.set(now),
                None => self.carts.push((
                    id,
                    sounds.follow(
                        "entity.minecart.riding",
                        Category::Neutral,
                        Some(now.at),
                        true,
                        now,
                    ),
                )),
            }
        }
    }

    /// The player sits in the cart: a hollow noise, another one with the eyes under water.
    fn sit(&mut self, cart: i32, volume: f32, around: &Around<'_>, sounds: &Sounds) {
        if self.ride.as_ref().is_none_or(|ride| ride.cart != cart) {
            let follow = |event| {
                sounds.follow(
                    event,
                    Category::Neutral,
                    None,
                    true,
                    state(0.0, 1.0, around.feet),
                )
            };
            self.ride = Some(Ride {
                cart,
                dry: follow("entity.minecart.inside"),
                wet: follow("entity.minecart.inside.underwater"),
            });
        }
        if let Some(ride) = &self.ride {
            let [dry, wet] = if around.under_water {
                [0.0, volume]
            } else {
                [volume, 0.0]
            };
            ride.dry.set(state(dry, 1.0, around.feet));
            ride.wet.set(state(wet, 1.0, around.feet));
        }
    }

    fn place(&mut self, around: &Around<'_>, sounds: &mut Sounds) {
        let looped = around.ambience.and_then(|place| place.looped.as_deref());
        if let Some(event) = looped
            && self.places.iter().all(|place| &*place.event != event)
            && self.places.len() < MAX_PLACES
        {
            self.places.push(PlaceLoop {
                event: event.into(),
                playing: Loop {
                    sound: sounds.follow(
                        event,
                        Category::Ambient,
                        None,
                        true,
                        state(0.0, 1.0, around.eye),
                    ),
                    fade: Fade::default(),
                },
            });
        }
        self.places.retain_mut(|place| {
            let here = looped == Some(&*place.event);
            place.playing.tick(here, PLACE_FALL, around.eye)
        });
        let Some(ambience) = around.ambience else {
            return;
        };
        for addition in &ambience.additions {
            if f64::from(sounds.roll()) < addition.tick_chance {
                sounds.play_event(&addition.sound, None, 1.0, 1.0, Category::Ambient);
            }
        }
        if let Some(mood) = &ambience.mood {
            self.brood(mood, around, sounds);
        }
    }

    fn brood(&mut self, mood: &Mood, around: &Around<'_>, sounds: &mut Sounds) {
        let width = (mood.extent * 2 + 1) as f32;
        let block: [i32; 3] = std::array::from_fn(|i| {
            around.eye[i].floor() as i32 - mood.extent + (sounds.roll() * width) as i32
        });
        let [x, y, z] = block;
        let light = |light: Option<u8>| light.unwrap_or(0);
        let sky = light(around.world.sky_light(x, y, z));
        let lamp = light(around.world.block_light(x, y, z));
        if self.gloom.look(sky, lamp, mood.tick_delay) {
            let at = mood_place(around.eye, block, mood.offset);
            sounds.play_event(&mood.sound, Some(at), 1.0, 1.0, Category::Ambient);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Volume and pitch in ticks of `own_glide` (run 52216232813), with the glider's speed.
    #[test]
    fn the_wind_grows_with_the_flight_as_in_the_recording() {
        assert_eq!(wind(1, 1.5), (0.0, 1.0));
        assert_eq!(wind(20, 1.5).0, 0.0);
        let (loud, pitch) = wind(40, 0.1874f64.sqrt() * 2.0);
        assert!((loud - 0.1874).abs() < 1e-6 && pitch == 1.0);
        assert!((wind(30, 1.0).0 - 0.125).abs() < 1e-6);
        let (loud, pitch) = wind(100, 2.5);
        assert!(loud == 1.0 && (pitch - 1.2).abs() < 1e-6);
    }

    /// The cart's speed, the noise outside and inside (`own_minecart`, run 52216232813).
    #[test]
    fn a_cart_is_as_loud_as_in_the_recording() {
        for (speed, outside, inside) in [
            (0.0089, 0.0, 0.0),
            (0.1316, 0.0921, 0.0987),
            (0.3099, 0.2169, 0.2324),
            (0.4865, 0.3406, 0.3649),
            (0.6617, 0.35, 0.4962),
            (0.8352, 0.35, 0.6264),
            (1.0071, 0.35, 0.75),
            (1.3464, 0.35, 0.75),
        ] {
            let ours = rolling(speed);
            assert!((ours[0] - outside).abs() < 1e-4, "{speed}: {ours:?}");
            assert!((ours[1] - inside).abs() < 1e-4, "{speed}: {ours:?}");
        }
    }

    #[test]
    fn the_dark_adds_up_to_a_mood_and_light_takes_it_back() {
        let mut gloom = Gloom::default();
        let ticks = (1..).find(|_| gloom.look(0, 0, 6000)).unwrap_or(0);
        assert!((5990..=6010).contains(&ticks), "{ticks}");
        gloom.0 = 0.5;
        assert!(!gloom.look(15, 0, 6000));
        assert!((gloom.0 - 0.499).abs() < 1e-6);
        assert!(!gloom.look(0, 7, 6000));
        assert!((gloom.0 - 0.498).abs() < 1e-6);
        gloom.0 = 0.0;
        assert!(!gloom.look(15, 0, 6000) && gloom.0 == 0.0);
    }

    #[test]
    fn a_mood_sounds_two_blocks_behind_the_dark_block() {
        let at = mood_place([0.5, 5.5, 0.5], [3, 5, 0], 2.0);
        assert_eq!(at, [5.5, 5.5, 0.5]);
    }
}
