//! The status effects of a player: who hears of them, how their time goes by and how they come back
//! with the world. How they stack is in `effects/mod.rs`.

use mako_protocol::v774::entities::clientbound::{HurtAnimation, RemoveMobEffect, UpdateMobEffect};
use mako_protocol::v774::hud::clientbound::DamageEvent;
use mako_protocol::v774::metadata::{Particle, ParticleData};

use super::{Output, SOUND_CATEGORY_PLAYERS, Session, SessionError};
use crate::v774::damage_types::DamageTypes;
use crate::v774::effects::{Active, Effect, Given, Kind, Look, Passed, absorption};
use crate::v774::mobs::{hit_knockback, named_sound_payload};
use crate::v774::save::{PlayerDataV774, SavedEffectV774};
use crate::v774::vitals::{Breath, HURT_MOTION, Shield};

/// In Update Mob Effect: the player did not have this kind before.
const FLAG_NEW: u8 = 0x08;
const ENTITY_EFFECT: i32 = 21;
const OPAQUE: u32 = 0xff;
const AMBIENT_ALPHA: u32 = 0x26;
const DAMAGE_INDIRECT_MAGIC: i32 = 23;
pub(super) const DAMAGE_MAGIC: i32 = 27;
pub(super) const DAMAGE_WITHER: i32 = 48;
/// What a harming drink pushes the drinker with: as much as a blow.
const DRINK_PUSH: f64 = 0.4;
const HUNGER_EXHAUSTION: f32 = 0.005;

impl Session {
    pub(super) fn give_effect(
        &mut self,
        effect: Effect,
        out: &mut Output,
    ) -> Result<(), SessionError> {
        let (kind, amplifier) = (effect.kind, effect.amplifier);
        let given = self.effects.give(effect);
        if kind == Kind::Absorption && given != Given::Nothing {
            self.vitals.absorption = self.vitals.absorption.max(absorption(amplifier));
        }
        self.effects_changed();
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

    /// Gives what was in a drink. True when the health or the food changed.
    pub(super) fn drink_effect(
        &mut self,
        effect: Effect,
        out: &mut Output,
    ) -> Result<bool, SessionError> {
        if effect.kind.at_once() {
            return self.act(effect.kind, effect.amplifier, DAMAGE_INDIRECT_MAGIC, out);
        }
        self.give_effect(effect, out)?;
        Ok(false)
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
        self.effects_changed();
        Ok(())
    }

    /// Brings up to date what follows from the list. The attributes are told later.
    fn effects_changed(&mut self) {
        for (kind, modifier) in Kind::modifiers() {
            let levels = f64::from(self.effects.level(kind));
            let amount = f64::from(modifier.per_level) * levels;
            let change = (levels > 0.0).then_some((amount, modifier.operation));
            self.attributes.set(modifier.attribute, modifier.id, change);
        }
        self.follow_attributes();
        let has = |kind: Kind| self.effects.has(kind);
        let data = self.config.data.as_deref();
        self.vitals.shield = Shield {
            resistance: self.effects.level(Kind::Resistance).into(),
            unresisted: DamageTypes::unresisted(data),
            refused: if has(Kind::FireResistance) {
                DamageTypes::fire(data)
            } else {
                DamageTypes::default()
            },
            breath: if has(Kind::WaterBreathing) || has(Kind::ConduitPower) {
                Breath::Fills
            } else if has(Kind::BreathOfTheNautilus) {
                Breath::Holds
            } else {
                Breath::Runs
            },
        };
    }

    /// What an effect does in one tick, or a drink at once. True when the health or the food went up.
    fn act(
        &mut self,
        kind: Kind,
        amplifier: u8,
        magic: i32,
        out: &mut Output,
    ) -> Result<bool, SessionError> {
        if self.vitals.dead {
            return Ok(false);
        }
        let levels = i32::from(amplifier) + 1;
        // Twice as much with each level. So many that nobody survives them are not told apart.
        let doubled = |points: f32| points * 2.0f32.powi(i32::from(amplifier).min(30));
        match kind {
            Kind::Regeneration => return Ok(self.vitals.heal(1.0)),
            Kind::InstantHealth => return Ok(self.vitals.heal(doubled(4.0))),
            Kind::Saturation => {
                let before = (self.vitals.food, self.vitals.saturation);
                self.vitals.eat(levels, 2.0 * levels as f32);
                return Ok(before != (self.vitals.food, self.vitals.saturation));
            }
            Kind::Hunger if self.mode.mortal() => {
                self.vitals
                    .add_exhaustion(HUNGER_EXHAUSTION * levels as f32);
            }
            Kind::Poison if self.vitals.health > 1.0 => self.ail(1.0, DAMAGE_MAGIC, out)?,
            Kind::Wither => self.ail(1.0, DAMAGE_WITHER, out)?,
            Kind::InstantDamage => self.ail(doubled(6.0), magic, out)?,
            _ => {}
        }
        Ok(false)
    }

    /// An effect hurts. The recorded ones cost no exhaustion.
    fn ail(&mut self, amount: f32, kind: i32, out: &mut Output) -> Result<(), SessionError> {
        let drinker = (kind == DAMAGE_INDIRECT_MAGIC).then_some(self.entity_id);
        let event = DamageEvent {
            entity_id: self.entity_id,
            source_type_id: kind,
            source_cause_id: drinker,
            source_direct_id: drinker,
            source_position: None,
        };
        if drinker.is_none() {
            return self.take_blow(amount, false, Some(event), Some(HURT_MOTION), out);
        }
        // Scenes `eat_potion_strong_harming` and `eat_potion_poison_healing`: a push to any side, and
        // the camera of the drinker tilts.
        let hurt = self.vulnerable() && self.vitals.invulnerable <= 0;
        let (z, x) = (self.rng.unit() * std::f64::consts::TAU).sin_cos();
        let push = hit_knockback([x, z], DRINK_PUSH, self.on_ground);
        self.take_blow(amount, false, Some(event), Some(push), out)?;
        if !hurt {
            return Ok(());
        }
        out.send(&HurtAnimation {
            entity_id: self.entity_id,
            yaw: 0.0,
        })
    }

    /// The time goes by in every game mode, and for the dead too, but to them the effects do
    /// nothing. True when the player has to hear of its health.
    pub(super) fn tick_effects(&mut self, out: &mut Output) -> Result<bool, SessionError> {
        self.shield_of_tick = self.vitals.shield;
        self.effects.grow_older();
        if self.effects.iter().any(|effect| effect.kind.ends_falls()) {
            self.vitals.reset_fall();
        }
        if self.vitals.absorption <= 0.0 && !self.vitals.dead && self.effects.take(Kind::Absorption)
        {
            self.tell_ended(Kind::Absorption, out)?;
        }
        let mut healed = false;
        let mut at = 0;
        while at < self.effects.len() {
            if let Some((kind, amplifier)) = self.effects.acting(at) {
                healed |= self.act(kind, amplifier, DAMAGE_MAGIC, out)?;
            }
            let Some((kind, passed)) = self.effects.pass(at) else {
                break;
            };
            match passed {
                Passed::GoesOn => {}
                Passed::Uncovered => self.tell_effect(kind, 0, out)?,
                Passed::Ended => self.tell_ended(kind, out)?,
            }
            if passed != Passed::GoesOn {
                self.effects_changed();
            }
            // The next one has moved into the place of one that ended.
            at += usize::from(passed != Passed::Ended);
        }
        Ok(healed)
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
        // Nothing that a file says makes more than an attribute can be.
        let health = (self.vitals.health + data.health_over).min(1024.0);
        self.effects = Active::from_saved(&data.effects);
        self.effects_changed();
        // What the player wears may allow more than its effects do. It is counted with the first
        // tick, and then the rest goes.
        self.vitals.absorption = data.absorption;
        self.vitals.max_health = self.vitals.max_health.max(health);
        self.vitals.health = health;
        // A client that does not know of the greater maximum yet may have cut it.
        self.health_untold = data.health_over > 0.0;
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use mako_physics_v774::dig::{DigBlock, DigState, destroy_progress};
    use mako_protocol::packet::{Packet, packet_id};
    use mako_protocol::v774::entities::clientbound::SetEntityMotion;
    use mako_protocol::v774::entities::serverbound::PlayerAction;
    use mako_protocol::v774::hud::SoundHolder;
    use mako_protocol::v774::hud::clientbound::{PlayerCombatKill, Sound};
    use mako_protocol::v774::metadata::EntityDataValue;
    use mako_protocol::v774::metadata::clientbound::SetEntityData;
    use mako_protocol::v774::nbt::Nbt;
    use mako_protocol::v774::play::BlockPos;
    use mako_protocol::v774::play::clientbound::SetHealth;
    use mako_protocol::v774::slot::{DataComponent, PotionContents, Slot};
    use mako_world_v774::{BlockRegistry, Dimension, ItemRegistry};

    use super::super::{Phase, PlayerMode, ServerConfig};
    use super::*;
    use crate::v774::effects::{FOREVER, effects_of};
    use crate::v774::vitals::Vitals;
    use crate::v774::world::{FlatBlocks, ServerWorld};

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

    /// As if it had joined.
    fn playing(mode: PlayerMode) -> Session {
        let mut session = Session::new(ServerConfig::default());
        session.phase = Phase::Play;
        session.mode = mode;
        session
    }

    fn give(session: &mut Session, kind: Kind, amplifier: u8, left: i32) {
        let effect = Effect::new(kind, amplifier, left);
        let out = &mut Output::default();
        session.give_effect(effect, out).unwrap();
    }

    /// Scene `eat_potion_poison_healing`: one drink with all three.
    #[test]
    fn a_drink_does_all_it_can_at_once() {
        let mut session = playing(PlayerMode::Survival);
        (session.vitals.health, session.vitals.food) = (8.0, 13);
        session.vitals.saturation = 0.0;
        let mut out = Output::default();
        for (kind, healed) in [
            (Kind::InstantHealth, true),
            (Kind::Saturation, true),
            (Kind::InstantDamage, false),
        ] {
            let effect = Effect::new(kind, 0, 1);
            assert_eq!(session.drink_effect(effect, &mut out).unwrap(), healed);
        }
        let vitals = session.vitals;
        assert_eq!(
            (vitals.health, vitals.food, vitals.saturation),
            (6.0, 14, 2.0)
        );
        assert!(told::<UpdateMobEffect>(&out.own).is_empty());
        let blows = told::<DamageEvent>(&out.broadcast);
        let drinker = Some(session.entity_id);
        assert_eq!(blows.len(), 1);
        assert_eq!(
            (blows[0].source_cause_id, blows[0].source_direct_id),
            (drinker, drinker)
        );
    }

    /// Health before and after: scenes `eat_potion_healing_hurt`, `eat_potion_strong_harming`,
    /// `instant_health_1`, `instant_damage_0` and, for a strength that tells doubling from adding,
    /// `instant_health_2`.
    #[test]
    fn healing_and_harming_double_with_every_level() {
        let brewed = |potion: i32| {
            let contents = PotionContents {
                potion_id: Some(potion),
                custom_color: None,
                custom_effects: Vec::new(),
                custom_name: None,
            };
            effects_of(&Slot {
                count: 1,
                item_id: 1,
                added: vec![DataComponent::PotionContents(Box::new(contents))],
                removed: Vec::new(),
            })
        };
        for (effects, before, after) in [
            (brewed(24), 8.0, 12.0),
            (brewed(25), 1.0, 9.0),
            (brewed(26), 20.0, 14.0),
            (brewed(27), 20.0, 8.0),
            (vec![Effect::new(Kind::InstantHealth, 2, 1)], 1.0, 17.0),
        ] {
            let mut session = playing(PlayerMode::Survival);
            session.vitals.health = before;
            assert_eq!(effects.len(), 1);
            for effect in effects {
                let out = &mut Output::default();
                session.drink_effect(effect, out).unwrap();
            }
            assert_eq!(session.vitals.health, after);
        }
    }

    /// Scene `eat_potion_strong_harming`, ticks 52 and 53.
    #[test]
    fn a_harming_drink_pushes_and_tilts_the_camera() {
        let mut sides = Vec::new();
        let mut session = playing(PlayerMode::Survival);
        session.on_ground = true;
        for _ in 0..8 {
            session.vitals = Vitals::new();
            let harming = Effect::new(Kind::InstantDamage, 1, 1);
            let mut out = Output::default();
            session.drink_effect(harming, &mut out).unwrap();
            let pushes = told::<SetEntityMotion>(&out.own);
            assert_eq!(pushes.len(), 1);
            let [x, y, z] = pushes[0].velocity.0;
            assert!((x.hypot(z) - 0.2184).abs() < 1.0e-3 && (y - 0.27516).abs() < 1.0e-3);
            sides.push(z.atan2(x));
            assert_eq!(told::<HurtAnimation>(&out.own).len(), 1);
            assert!(told::<HurtAnimation>(&out.broadcast).is_empty());
            // Within the cooldown nothing of it.
            let more = Effect::new(Kind::InstantDamage, 0, 1);
            let mut out = Output::default();
            session.drink_effect(more, &mut out).unwrap();
            assert!(out.own.is_empty());
        }
        sides.dedup();
        assert!(sides.len() > 4, "{sides:?}");
    }

    /// Run 53169258267: `tick_wither_kills`, and `instant_damage_2` from a command.
    #[test]
    fn poison_and_wither_have_their_own_death_messages() {
        for (kind, amplifier, key) in [
            (Kind::Wither, 9, "death.attack.wither"),
            (Kind::InstantDamage, 2, "death.attack.magic"),
        ] {
            let mut session = playing(PlayerMode::Survival);
            session.vitals.health = 1.0;
            give(&mut session, kind, amplifier, 100);
            let mut out = Output::default();
            session.tick(&mut out).unwrap();
            let killed = told::<PlayerCombatKill>(&out.own);
            assert_eq!(killed.len(), 1);
            let Nbt::Compound(parts) = &killed[0].message else {
                panic!("{killed:?}");
            };
            assert_eq!(parts[0], ("translate".into(), Nbt::String(key.into())));
        }
    }

    /// Scene `mode_creative`.
    #[test]
    fn in_creative_effects_heal_but_do_not_hurt() {
        let mut session = playing(PlayerMode::Creative);
        session.vitals.health = 10.0;
        give(&mut session, Kind::Poison, 0, 60);
        give(&mut session, Kind::Hunger, 4, 60);
        give(&mut session, Kind::Regeneration, 1, 80);
        let mut out = Output::default();
        for _ in 0..80 {
            session.tick(&mut out).unwrap();
        }
        assert_eq!(
            (session.vitals.health, session.vitals.exhaustion),
            (13.0, 0.0)
        );
        assert!(told::<DamageEvent>(&out.broadcast).is_empty());
        let healths = told::<SetHealth>(&out.own);
        let healths: Vec<f32> = healths.iter().map(|told| told.health).collect();
        assert_eq!(healths, [11.0, 12.0, 13.0]);
        assert_eq!(session.effects.len(), 0);
    }

    /// Scene `damage_resisted_cooldown`, tick 15: the bigger blow is felt, and that is all.
    #[test]
    fn a_bigger_blow_within_the_cooldown_neither_shows_nor_pushes() {
        let mut session = playing(PlayerMode::Survival);
        let blow = DamageEvent {
            entity_id: session.entity_id,
            source_type_id: 18,
            source_cause_id: None,
            source_direct_id: None,
            source_position: None,
        };
        for (amount, health, shown) in [(5.0, 15.0, 1), (4.0, 15.0, 0), (8.0, 12.0, 0)] {
            let mut out = Output::default();
            let push = Some(HURT_MOTION);
            session
                .take_damage(amount, Some(blow), push, &mut out)
                .unwrap();
            assert_eq!(session.vitals.health, health);
            assert_eq!(told::<DamageEvent>(&out.broadcast).len(), shown);
            assert_eq!(told::<SetEntityMotion>(&out.own).len(), shown);
        }
    }

    /// The body refuses the lava, so there is nothing for armour to soften.
    #[test]
    fn armour_does_not_wear_in_lava_under_fire_resistance() {
        const CHEST: usize = 6;
        let blocks = br#"{"minecraft:air": {"states": [{"id": 0, "default": true}]},
            "minecraft:lava": {"states": [{"id": 1, "default": true, "properties": {"level": "0"}}]}}"#;
        let items = br#"{"minecraft:air": {}, "minecraft:iron_chestplate": {"components": {
            "minecraft:max_stack_size": 1, "minecraft:max_damage": 240, "minecraft:damage": 0,
            "minecraft:equippable": {"slot": "chest"}}}}"#;
        let blocks = Arc::new(BlockRegistry::from_blocks_report(blocks).unwrap());
        let items = Arc::new(ItemRegistry::from_items_report(items).unwrap());
        let mut world = ServerWorld::flat(Dimension::OVERWORLD, FlatBlocks::from_registry(&blocks));
        let mut session = Session::new(ServerConfig {
            blocks,
            items: items.clone(),
            ..ServerConfig::default()
        });
        session.phase = Phase::Play;
        session.mode = PlayerMode::Survival;
        session.position = [0.5, 100.0, 0.5];
        for y in 100..102 {
            assert!(world.set_block(0, y, 0, 1));
        }
        let plate = items.index("minecraft:iron_chestplate").unwrap();
        session.inventory.player_slots[CHEST] = Slot {
            count: 1,
            item_id: plate.into(),
            ..Slot::empty()
        };
        let new = session.inventory.player_slots[CHEST].clone();
        give(&mut session, Kind::FireResistance, 0, 1000);
        for _ in 0..100 {
            let out = &mut Output::default();
            session.tell_body(out).unwrap();
            session.tick(out).unwrap();
            session.environment_tick(&mut world, false, out).unwrap();
        }
        assert!(session.vitals.fire > 0, "the player stands in lava");
        assert_eq!(session.vitals.health, 20.0);
        assert_eq!(session.inventory.player_slots[CHEST], new);
    }

    /// The client digs faster by itself and says when it is done.
    #[test]
    fn a_hasty_player_keeps_what_it_dug() {
        let blocks = br#"{"minecraft:air": {"states": [{"id": 0, "default": true}]},
            "minecraft:dirt": {"states": [{"id": 1, "default": true}]}}"#;
        let blocks = Arc::new(BlockRegistry::from_blocks_report(blocks).unwrap());
        for (effect, gone) in [
            (None, false),
            (Some((Kind::Haste, 4)), true),
            (Some((Kind::ConduitPower, 4)), true),
            (Some((Kind::MiningFatigue, 0)), false),
        ] {
            let mut world =
                ServerWorld::flat(Dimension::OVERWORLD, FlatBlocks::from_registry(&blocks));
            let mut session = Session::new(ServerConfig {
                blocks: blocks.clone(),
                ..ServerConfig::default()
            });
            session.phase = Phase::Play;
            session.mode = PlayerMode::Survival;
            session.position = [0.5, 100.0, 0.5];
            session.on_ground = true;
            assert!(world.set_block(1, 100, 0, 1));
            if let Some((kind, amplifier)) = effect {
                give(&mut session, kind, amplifier, 1000);
            }
            let hasty = DigState {
                haste: 5,
                ..DigState::default()
            };
            let dirt = DigBlock::new("minecraft:dirt", None);
            let progress = destroy_progress(None, &dirt, None, &hasty);
            let location = BlockPos { x: 1, y: 100, z: 0 };
            let mut dig = |session: &mut Session, status: i32| {
                let action = PlayerAction {
                    status,
                    location,
                    face: 1,
                    sequence: 1,
                };
                let payload = action.encode().unwrap();
                let out = &mut Output::default();
                session.handle(&payload, &mut world, None, out).unwrap();
                world.block(1, 100, 0)
            };
            dig(&mut session, 0);
            for _ in 0..(1.0 / progress).ceil() as u32 {
                session.tick(&mut Output::default()).unwrap();
            }
            let left = dig(&mut session, 2);
            assert_eq!(left == Some(0), gone, "{effect:?}: {left:?}");
        }
    }

    /// Scene `dead_waits` of run 53172094533.
    #[test]
    fn the_dead_feel_nothing_while_the_time_goes_by() {
        let mut session = playing(PlayerMode::Survival);
        give(&mut session, Kind::Poison, 0, 1200);
        give(&mut session, Kind::Regeneration, 5, 1200);
        session.vitals.health = 0.0;
        session.vitals.dead = true;
        let mut out = Output::default();
        for _ in 0..60 {
            session.tick(&mut out).unwrap();
        }
        assert!(out.own.is_empty() && out.broadcast.is_empty());
        assert_eq!(session.effects.get(Kind::Poison).unwrap().left, 1140);
    }

    #[test]
    fn the_strongest_effects_break_nothing() {
        for id in 0..40 {
            let kind = Kind::from_id(id).unwrap();
            let mut session = playing(PlayerMode::Survival);
            give(&mut session, kind, 255, 20);
            for _ in 0..30 {
                session.tick(&mut Output::default()).unwrap();
            }
            let vitals = session.vitals;
            assert!(vitals.health.is_finite() && vitals.exhaustion < 16.0);
            assert_eq!((session.effects.len(), vitals.absorption), (0, 0.0));
            let drunk = Effect::new(kind, 255, FOREVER);
            let out = &mut Output::default();
            session.drink_effect(drunk, out).unwrap();
            session.tick(out).unwrap();
        }
    }
}
