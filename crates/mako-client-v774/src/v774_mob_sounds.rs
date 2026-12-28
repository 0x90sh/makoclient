//! The sounds mobs make on the client alone: the hum of bees and the beam of guardians, which
//! change while they play (`1.21.11-mob-noises`, run 52216255206).
//!
//! What a server can start is limited: a few loops of each kind, the nearest ones.

use mako_audio::{Category, LiveSound, LiveState};
use mako_protocol::v774::metadata::EntityDataValue;
use mako_world_v774::World;
use mako_world_v774::entities::Entity;
use rustc_hash::FxHashMap;

use crate::v774_sounds::Sounds;

const MAX_BEES: usize = 8;
const BEE_RANGE: f64 = 16.0;
const BEE_PITCH: f32 = 0.98;
const BEE_ANGER_INDEX: u8 = 21;
/// Slower than this a bee does not hum.
const BEE_STILL: f64 = 0.01;
/// The client keeps the speed the server sent while it moves a mob to its new place, and lets it
/// fade by this much a tick after that.
const GLIDE_TICKS: u8 = 3;
const SPEED_KEPT: f64 = 0.98;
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
    /// One tick; `motions` and `places` count the packets the entity has had. Its speed sideways.
    pub fn tick(&mut self, motions: u32, places: u32, sent: [f64; 3]) -> f64 {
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
        self.velocity[0].hypot(self.velocity[2])
    }
}

/// Volume and pitch of a bee flying `speed` blocks a tick.
pub fn hum(speed: f64) -> (f32, f32) {
    if speed < BEE_STILL {
        return (0.0, 0.0);
    }
    ((speed.min(0.5) * 1.2) as f32, BEE_PITCH)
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

#[derive(Default)]
pub struct MobSounds {
    drifts: FxHashMap<i32, Drift>,
    bees: FxHashMap<i32, Bee>,
    beams: FxHashMap<i32, Beam>,
}

fn is_angry(entity: &Entity) -> bool {
    matches!(entity.metadata.get(&BEE_ANGER_INDEX), Some(EntityDataValue::Long(until)) if *until > 0)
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

    pub fn tick(&mut self, world: &World, ear: [f64; 3], sounds: &Sounds) {
        self.tick_beams(world);
        self.tick_bees(world, ear, sounds);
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

    fn tick_bees(&mut self, world: &World, ear: [f64; 3], sounds: &Sounds) {
        let mut drifts = std::mem::take(&mut self.drifts);
        let mut near = Vec::new();
        for entity in world.entities.iter() {
            let away: f64 = (0..3).map(|i| (entity.position[i] - ear[i]).powi(2)).sum();
            let bee = away < BEE_RANGE * BEE_RANGE
                && world
                    .registries
                    .entity_type_name(entity.kind)
                    .is_some_and(|name| name.ends_with("bee"));
            if !bee {
                continue;
            }
            let mut drift = drifts.remove(&entity.id).unwrap_or(Drift {
                velocity: entity.velocity,
                motions: entity.motions,
                ..Drift::default()
            });
            let speed = drift.tick(entity.motions, entity.places, entity.velocity);
            self.drifts.insert(entity.id, drift);
            let (volume, pitch) = hum(speed);
            if volume > 0.0 {
                let at = entity.position;
                near.push((away, entity, LiveState { volume, pitch, at }));
            }
        }
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        near.truncate(MAX_BEES);
        self.bees
            .retain(|id, _| near.iter().any(|(_, entity, _)| entity.id == *id));
        for (_, entity, now) in near {
            let angry = is_angry(entity);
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
    use super::*;

    /// Ticks 72 and 75 of `own_mobs` (run 52216255206): three ticks after its last move the bee's
    /// speed starts to fade, until the server sends another.
    #[test]
    fn a_bee_hums_as_fast_as_the_client_thinks_it_flies() {
        let mut drift = Drift::default();
        let sent = [0.0932, 0.0, 0.0];
        let heard: Vec<f32> = (0..4).map(|_| hum(drift.tick(1, 1, sent)).0).collect();
        for (ours, real) in heard.iter().zip([0.1119, 0.1119, 0.1119, 0.1096]) {
            assert!((ours - real).abs() < 2e-4, "{heard:?}");
        }
        assert_eq!(hum(0.009), (0.0, 0.0));
        assert_eq!(hum(3.0).0, 0.6);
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
}
