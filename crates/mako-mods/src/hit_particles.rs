use crate::{ModConfig, PARTICLE_CHANGER, SettingValue};

pub(crate) const MAX_MULTIPLIER: f32 = 5.0;
pub(crate) const MIN_SIZE: f32 = 50.0;
pub(crate) const MAX_SIZE: f32 = 200.0;
/// How many struck entities are remembered at a time, and for how many ticks.
const OWN_HIT_SLOTS: usize = 4;
pub const OWN_HIT_TICKS: u8 = 20;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HitParticles {
    pub crits: u8,
    pub sharpness: u8,
    pub always_show: bool,
    /// Every own hit shows sharpness particles, whatever the hand holds.
    pub always_sharpness: bool,
    pub size: f32,
}

impl Default for HitParticles {
    fn default() -> Self {
        Self {
            crits: 1,
            sharpness: 1,
            always_show: false,
            always_sharpness: false,
            size: 1.0,
        }
    }
}

impl HitParticles {
    pub fn resolve(config: &ModConfig, active: bool) -> Self {
        if !active {
            return Self::default();
        }
        let number = |key: &str, fallback: f32| match config.value(PARTICLE_CHANGER, key) {
            Some(SettingValue::Number(value)) if value.is_finite() => value,
            _ => fallback,
        };
        let multiplier = |key: &str| number(key, 1.0).round().clamp(1.0, MAX_MULTIPLIER) as u8;
        Self {
            crits: multiplier("crit_multiplier"),
            sharpness: multiplier("sharpness_multiplier"),
            always_show: config.flag(PARTICLE_CHANGER, "always_show"),
            always_sharpness: config.flag(PARTICLE_CHANGER, "always_sharpness"),
            size: number("size", 100.0).clamp(MIN_SIZE, MAX_SIZE) / 100.0,
        }
    }

    pub fn waves(&self, magic: bool) -> u8 {
        if magic { self.sharpness } else { self.crits }
    }

    /// Whether the client draws the crit (or, with `magic`, the sharpness) particles of the
    /// player's own hits itself, so that the server's packet for the same hit is left out.
    fn draws_own(&self, magic: bool) -> bool {
        self.always_show || (magic && self.always_sharpness)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct OwnHit {
    entity: i32,
    crit: bool,
    magic: bool,
    ticks: u8,
}

/// The player's own hits whose particles are already drawn. The server tells everyone about the
/// particles of a hit, the attacker too, and they would show twice.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OwnHits([OwnHit; OWN_HIT_SLOTS]);

impl OwnHits {
    pub fn remember(&mut self, entity: i32, crit: bool, magic: bool) {
        if !crit && !magic {
            return;
        }
        let slot = self
            .0
            .iter()
            .position(|hit| hit.ticks > 0 && hit.entity == entity)
            .unwrap_or_else(|| {
                self.0
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, hit)| hit.ticks)
                    .map_or(0, |(index, _)| index)
            });
        let hit = &mut self.0[slot];
        let known = hit.ticks > 0 && hit.entity == entity;
        *hit = OwnHit {
            entity,
            crit: crit || (known && hit.crit),
            magic: magic || (known && hit.magic),
            ticks: OWN_HIT_TICKS,
        };
    }

    /// Whether the server's packet repeats an own hit that `style` has drawn. One packet is left
    /// out per hit.
    pub fn is_echo(&mut self, style: &HitParticles, entity: i32, magic: bool) -> bool {
        if !style.draws_own(magic) {
            return false;
        }
        self.0
            .iter_mut()
            .find(|hit| hit.ticks > 0 && hit.entity == entity)
            .is_some_and(|hit| std::mem::take(if magic { &mut hit.magic } else { &mut hit.crit }))
    }

    pub fn tick(&mut self) {
        for hit in &mut self.0 {
            hit.ticks = hit.ticks.saturating_sub(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mod_is_off_by_default_and_vanilla_when_inactive() {
        let mut config = ModConfig::default();
        assert!(!config.enabled(PARTICLE_CHANGER));
        assert_eq!(
            HitParticles::resolve(&config, true),
            HitParticles::default()
        );
        config.set_value(
            PARTICLE_CHANGER,
            "crit_multiplier",
            SettingValue::Number(4.0),
        );
        config.set_value(PARTICLE_CHANGER, "always_show", SettingValue::Bool(true));
        config.set_value(
            PARTICLE_CHANGER,
            "always_sharpness",
            SettingValue::Bool(true),
        );
        assert_eq!(
            HitParticles::resolve(&config, false),
            HitParticles::default()
        );
    }

    #[test]
    fn multipliers_and_size_follow_the_settings() {
        let mut config = ModConfig::default();
        for (key, value) in [
            ("crit_multiplier", SettingValue::Number(3.0)),
            ("sharpness_multiplier", SettingValue::Number(5.0)),
            ("size", SettingValue::Number(150.0)),
            ("always_show", SettingValue::Bool(true)),
        ] {
            assert!(config.set_value(PARTICLE_CHANGER, key, value), "{key}");
        }
        let style = HitParticles::resolve(&config, true);
        assert_eq!((style.crits, style.sharpness), (3, 5));
        assert_eq!(style.waves(false), 3);
        assert_eq!(style.waves(true), 5);
        assert_eq!(style.size, 1.5);
        assert!(style.always_show && !style.always_sharpness);
        assert!(config.set_value(
            PARTICLE_CHANGER,
            "always_sharpness",
            SettingValue::Bool(true)
        ));
        assert!(HitParticles::resolve(&config, true).always_sharpness);
    }

    #[test]
    fn a_drawn_hit_leaves_out_one_packet_of_its_kind() {
        let once = HitParticles {
            always_show: true,
            ..HitParticles::default()
        };
        let mut hits = OwnHits::default();
        hits.remember(7, true, false);
        assert!(!hits.is_echo(&once, 7, true));
        assert!(!hits.is_echo(&once, 8, false));
        assert!(hits.is_echo(&once, 7, false));
        assert!(!hits.is_echo(&once, 7, false));

        hits.remember(7, true, true);
        for _ in 0..OWN_HIT_TICKS {
            hits.tick();
        }
        assert!(!hits.is_echo(&once, 7, true));
    }

    #[test]
    fn always_sharpness_leaves_the_packets_for_crits_alone() {
        let style = HitParticles {
            always_sharpness: true,
            ..HitParticles::default()
        };
        let mut hits = OwnHits::default();
        hits.remember(7, true, true);
        assert!(!hits.is_echo(&style, 7, false));
        assert!(hits.is_echo(&style, 7, true));
        assert!(!hits.is_echo(&HitParticles::default(), 7, true));
    }

    #[test]
    fn out_of_range_values_are_snapped_into_range() {
        let mut config = ModConfig::default();
        config.set_value(
            PARTICLE_CHANGER,
            "crit_multiplier",
            SettingValue::Number(99.0),
        );
        config.set_value(
            PARTICLE_CHANGER,
            "sharpness_multiplier",
            SettingValue::Number(-3.0),
        );
        config.set_value(PARTICLE_CHANGER, "size", SettingValue::Number(1e9));
        let style = HitParticles::resolve(&config, true);
        assert_eq!((style.crits, style.sharpness), (5, 1));
        assert_eq!(style.size, 2.0);
        assert!(!config.set_value(PARTICLE_CHANGER, "size", SettingValue::Number(f32::NAN)));
    }
}
