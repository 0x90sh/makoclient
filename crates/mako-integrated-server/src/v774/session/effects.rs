//! The status effects of a player: who hears of them, how their time goes by and how they come back
//! with the world. How they stack is in `effects/mod.rs`.

use mako_protocol::v774::entities::clientbound::{RemoveMobEffect, UpdateMobEffect};
use mako_protocol::v774::metadata::{Particle, ParticleData};

use super::{Output, SOUND_CATEGORY_PLAYERS, Session, SessionError};
use crate::v774::effects::{Active, Effect, Given, Kind, Look, Passed, absorption};
use crate::v774::mobs::named_sound_payload;
use crate::v774::save::{PlayerDataV774, SavedEffectV774};

/// In Update Mob Effect: the player did not have this kind before.
const FLAG_NEW: u8 = 0x08;
const ENTITY_EFFECT: i32 = 21;
const OPAQUE: u32 = 0xff;
const AMBIENT_ALPHA: u32 = 0x26;

impl Session {
    pub(super) fn give_effect(
        &mut self,
        effect: Effect,
        out: &mut Output,
    ) -> Result<(), SessionError> {
        let (kind, amplifier) = (effect.kind, effect.amplifier);
        if kind.at_once() {
            return Ok(());
        }
        let given = self.effects.give(effect);
        if kind == Kind::Absorption && given != Given::Nothing {
            self.vitals.absorption = self.vitals.absorption.max(absorption(amplifier));
        }
        match given {
            Given::New => self.tell_effect(kind, FLAG_NEW, out)?,
            Given::Changed => self.tell_effect(kind, 0, out)?,
            Given::Hidden | Given::Nothing => {}
        }
        if given == Given::New
            && let Some(sound) = kind.sound()
        {
            let seed = (self.rng.unit() * f64::from(u32::MAX)) as i64;
            let at = self.position;
            let payload = named_sound_payload(sound, SOUND_CATEGORY_PLAYERS, at, 1.0, 1.0, seed);
            out.broadcast.extend(payload);
        }
        Ok(())
    }

    fn tell_effect(&self, kind: Kind, flag: u8, out: &mut Output) -> Result<(), SessionError> {
        let Some(effect) = self.effects.get(kind) else {
            return Ok(());
        };
        out.send(&UpdateMobEffect {
            entity_id: self.entity_id,
            effect_id: kind.id(),
            amplifier: effect.amplifier.into(),
            duration: effect.left,
            flags: effect.flags() | flag,
        })
    }

    fn tell_ended(&self, kind: Kind, out: &mut Output) -> Result<(), SessionError> {
        out.send(&RemoveMobEffect {
            entity_id: self.entity_id,
            effect_id: kind.id(),
        })
    }

    /// For a player that has just come into the world.
    pub(super) fn send_effects(&self, out: &mut Output) -> Result<(), SessionError> {
        for effect in self.effects.iter() {
            self.tell_effect(effect.kind, 0, out)?;
        }
        Ok(())
    }

    pub(super) fn clear_effects(&mut self, out: &mut Output) -> Result<(), SessionError> {
        while let Some(kind) = self.effects.pop() {
            self.tell_ended(kind, out)?;
        }
        self.cut_absorption();
        Ok(())
    }

    fn cut_absorption(&mut self) {
        let most = self.effects.max_absorption();
        self.vitals.absorption = self.vitals.absorption.min(most);
    }

    /// The time goes by in every game mode, and for the dead too.
    pub(super) fn tick_effects(&mut self, out: &mut Output) -> Result<(), SessionError> {
        if self.effects.iter().any(|effect| effect.kind.ends_falls()) {
            self.vitals.reset_fall();
        }
        for at in (0..self.effects.len()).rev() {
            let Some((kind, passed)) = self.effects.pass(at) else {
                continue;
            };
            match passed {
                Passed::GoesOn => continue,
                Passed::Uncovered => self.tell_effect(kind, 0, out)?,
                Passed::Ended => self.tell_ended(kind, out)?,
            }
            self.cut_absorption();
        }
        Ok(())
    }

    pub(super) fn effect_particles(&self) -> Vec<Particle> {
        if self.is_spectator() {
            return Vec::new();
        }
        let seen = self.effects.iter().filter(|effect| effect.show_particles);
        seen.map(|effect| match effect.kind.look() {
            Look::Color(rgb) => {
                let alpha = if effect.ambient {
                    AMBIENT_ALPHA
                } else {
                    OPAQUE
                };
                Particle {
                    id: ENTITY_EFFECT,
                    data: ParticleData::Color((alpha << 24 | rgb).cast_signed()),
                }
            }
            Look::Particle(id) => Particle {
                id,
                data: ParticleData::None,
            },
        })
        .collect()
    }

    /// Effects and golden hearts for the player file. The next life begins without them.
    pub fn saved_effects(&self) -> (Vec<SavedEffectV774>, f32) {
        if self.vitals.dead {
            return Default::default();
        }
        (self.effects.to_saved(), self.vitals.absorption)
    }

    pub(super) fn restore_effects(&mut self, data: &PlayerDataV774) {
        self.effects = Active::from_saved(&data.effects);
        self.vitals.absorption = data.absorption;
        self.cut_absorption();
    }
}

#[cfg(test)]
mod tests {
    use mako_protocol::packet::{Packet, packet_id};
    use mako_protocol::v774::hud::SoundHolder;
    use mako_protocol::v774::hud::clientbound::Sound;
    use mako_protocol::v774::metadata::EntityDataValue;
    use mako_protocol::v774::metadata::clientbound::SetEntityData;

    use super::super::{PlayerMode, ServerConfig};
    use super::*;

    fn told<P: Packet>(payloads: &[Vec<u8>]) -> Vec<P> {
        let of_kind = |payload: &&Vec<u8>| packet_id(payload).ok() == Some(P::ID);
        let found = payloads.iter().filter(of_kind);
        found
            .filter_map(|payload| P::decode(payload).ok())
            .collect()
    }

    #[test]
    fn others_see_an_effect_but_are_not_told_which() {
        let mut session = Session::new(ServerConfig::default());
        let mut out = Output::default();
        let omen = Effect::new(Kind::BadOmen, 0, 2);
        session.give_effect(omen, &mut out).unwrap();
        session.tell_body(&mut out).unwrap();
        session.tick_effects(&mut out).unwrap();
        session.tick_effects(&mut out).unwrap();
        assert_eq!(told::<UpdateMobEffect>(&out.own).len(), 1);
        assert_eq!(told::<RemoveMobEffect>(&out.own).len(), 1);
        assert!(told::<UpdateMobEffect>(&out.broadcast).is_empty());
        assert!(told::<RemoveMobEffect>(&out.broadcast).is_empty());
        // The sound of the omen and the particles.
        assert_eq!(out.broadcast.len(), 2);
        assert_eq!(told::<SetEntityData>(&out.broadcast).len(), 1);
    }

    /// Scenes `each_bad_omen`, `each_trial_omen` and `each_raid_omen` of run 53169258267.
    #[test]
    fn each_omen_has_its_own_sound() {
        for (kind, name) in [
            (Kind::BadOmen, Some("minecraft:event.mob_effect.bad_omen")),
            (
                Kind::TrialOmen,
                Some("minecraft:event.mob_effect.trial_omen"),
            ),
            (Kind::RaidOmen, Some("minecraft:event.mob_effect.raid_omen")),
            (Kind::Luck, None),
        ] {
            let mut session = Session::new(ServerConfig::default());
            let mut out = Output::default();
            // Only who did not have it before hears it.
            for left in [100, 200] {
                let effect = Effect::new(kind, 0, left);
                session.give_effect(effect, &mut out).unwrap();
            }
            let sounds = told::<Sound>(&out.broadcast);
            let names: Vec<&str> = sounds
                .iter()
                .filter_map(|sound| match &sound.sound {
                    SoundHolder::Direct(own) => Some(own.name.as_str()),
                    SoundHolder::Registry(_) => None,
                })
                .collect();
            assert_eq!(names, name.into_iter().collect::<Vec<_>>(), "{kind:?}");
        }
    }

    #[test]
    fn nobody_sees_the_particles_of_a_spectator() {
        let mut session = Session::new(ServerConfig::default());
        let mut out = Output::default();
        let speed = Effect::new(Kind::Speed, 0, 200);
        session.give_effect(speed, &mut out).unwrap();
        let seen = |session: &Session| {
            let entries = session.whole_body().entries;
            entries
                .iter()
                .any(|entry| matches!(&entry.value, EntityDataValue::Particles(list) if !list.is_empty()))
        };
        assert!(seen(&session));
        session.mode = PlayerMode::Spectator;
        assert!(!seen(&session));
    }

    #[test]
    fn the_dead_take_no_effects_into_the_file() {
        let mut session = Session::new(ServerConfig::default());
        let mut out = Output::default();
        for kind in [Kind::Absorption, Kind::Luck] {
            let effect = Effect::new(kind, 0, 200);
            session.give_effect(effect, &mut out).unwrap();
        }
        let (effects, absorption) = session.saved_effects();
        assert_eq!((effects.len(), absorption), (2, 4.0));
        session.vitals.dead = true;
        assert_eq!(session.saved_effects(), (Vec::new(), 0.0));
    }
}
