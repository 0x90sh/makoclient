//! The status effects of 1.21.11: number, name and what is seen around whoever has them.
//!
//! The game's data files hold none of this, only the names (the jar's `data` folder and the registries
//! report were searched). So the real 1.21.11 server was asked in runs 53169258267 and 53172094533.

/// What an effect with visible particles adds to the list in the entity data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// The particle `entity_effect` in this colour.
    Color(u32),
    /// The number of a particle without data.
    Particle(i32),
}

use Look::{Color, Particle};

/// What an effect adds to an attribute with every level.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Modifier {
    /// The number of the attribute.
    pub attribute: i32,
    pub id: &'static str,
    /// The game counts in single precision here and goes on in double.
    pub per_level: f32,
    /// 0 adds, 2 multiplies the total.
    pub operation: i8,
}

const MODIFIERS: [(Kind, Modifier); 11] = {
    const fn to(attribute: i32, id: &'static str, per_level: f32, operation: i8) -> Modifier {
        Modifier {
            attribute,
            id,
            per_level,
            operation,
        }
    }
    [
        (Kind::Speed, to(22, "minecraft:effect.speed", 0.2, 2)),
        (
            Kind::Slowness,
            to(22, "minecraft:effect.slowness", -0.15, 2),
        ),
        (Kind::Haste, to(4, "minecraft:effect.haste", 0.1, 2)),
        (
            Kind::MiningFatigue,
            to(4, "minecraft:effect.mining_fatigue", -0.1, 2),
        ),
        (Kind::Strength, to(2, "minecraft:effect.strength", 3.0, 0)),
        (
            Kind::JumpBoost,
            to(24, "minecraft:effect.jump_boost", 1.0, 0),
        ),
        (Kind::Weakness, to(2, "minecraft:effect.weakness", -4.0, 0)),
        (
            Kind::HealthBoost,
            to(19, "minecraft:effect.health_boost", 4.0, 0),
        ),
        (
            Kind::Absorption,
            to(18, "minecraft:effect.absorption", 4.0, 0),
        ),
        (Kind::Luck, to(17, "minecraft:effect.luck", 1.0, 0)),
        (Kind::Unluck, to(17, "minecraft:effect.unluck", -1.0, 0)),
    ]
};

macro_rules! kinds {
    ($($kind:ident $name:literal $look:expr,)*) => {
        /// In the order of the network numbers.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
        pub enum Kind {
            $($kind,)*
        }

        const KINDS: &[(Kind, &str, Look)] =
            &[$((Kind::$kind, concat!("minecraft:", $name), $look),)*];
    };
}

// The scenes `each_*` of `mako-difftest/traces/1.21.11-own-effects`.
kinds! {
    Speed "speed" Color(0x33ebff),
    Slowness "slowness" Color(0x8bafe0),
    Haste "haste" Color(0xd9c043),
    MiningFatigue "mining_fatigue" Color(0x4a4217),
    Strength "strength" Color(0xffc700),
    InstantHealth "instant_health" Color(0xf82423),
    InstantDamage "instant_damage" Color(0xa9656a),
    JumpBoost "jump_boost" Color(0xfdff84),
    Nausea "nausea" Color(0x551d4a),
    Regeneration "regeneration" Color(0xcd5cab),
    Resistance "resistance" Color(0x9146f0),
    FireResistance "fire_resistance" Color(0xff9900),
    WaterBreathing "water_breathing" Color(0x98dac0),
    Invisibility "invisibility" Color(0xf6f6f6),
    Blindness "blindness" Color(0x1f1f23),
    NightVision "night_vision" Color(0xc2ff66),
    Hunger "hunger" Color(0x587653),
    Weakness "weakness" Color(0x484d48),
    Poison "poison" Color(0x87a363),
    Wither "wither" Color(0x736156),
    HealthBoost "health_boost" Color(0xf87d23),
    Absorption "absorption" Color(0x2552a5),
    Saturation "saturation" Color(0xf82423),
    Glowing "glowing" Color(0x94a061),
    Levitation "levitation" Color(0xceffff),
    Luck "luck" Color(0x59c106),
    Unluck "unluck" Color(0xc0a44d),
    SlowFalling "slow_falling" Color(0xf3cfb9),
    ConduitPower "conduit_power" Color(0x1dc2d1),
    DolphinsGrace "dolphins_grace" Color(0x88a3be),
    BadOmen "bad_omen" Color(0x0b6138),
    HeroOfTheVillage "hero_of_the_village" Color(0x44ff44),
    Darkness "darkness" Color(0x292721),
    TrialOmen "trial_omen" Particle(112),
    RaidOmen "raid_omen" Particle(111),
    WindCharged "wind_charged" Particle(25),
    Weaving "weaving" Particle(51),
    Oozing "oozing" Particle(50),
    Infested "infested" Particle(33),
    BreathOfTheNautilus "breath_of_the_nautilus" Color(0x00ffee),
}

impl Kind {
    /// The effects that work through an attribute, and how.
    pub fn modifiers() -> impl Iterator<Item = (Self, Modifier)> {
        MODIFIERS.into_iter()
    }

    pub fn id(self) -> i32 {
        self as i32
    }

    pub fn from_id(id: i32) -> Option<Self> {
        let (kind, ..) = KINDS.get(usize::try_from(id).ok()?)?;
        Some(*kind)
    }

    pub fn name(self) -> &'static str {
        KINDS[self as usize].1
    }

    pub fn from_name(name: &str) -> Option<Self> {
        let (kind, ..) = KINDS.iter().find(|(_, known, _)| *known == name)?;
        Some(*kind)
    }

    pub fn look(self) -> Look {
        KINDS[self as usize].2
    }

    /// No fall is counted under these (the scenes `fall_slow_*` and `fall_levitation*`).
    pub fn ends_falls(self) -> bool {
        matches!(self, Self::SlowFalling | Self::Levitation)
    }

    /// Instead of an effect that lasts, a drink gives all of it at once.
    pub fn at_once(self) -> bool {
        matches!(
            self,
            Self::InstantHealth | Self::InstantDamage | Self::Saturation
        )
    }

    /// What everybody near hears when it begins.
    pub fn sound(self) -> Option<&'static str> {
        match self {
            Self::BadOmen => Some("event.mob_effect.bad_omen"),
            Self::TrialOmen => Some("event.mob_effect.trial_omen"),
            Self::RaidOmen => Some("event.mob_effect.raid_omen"),
            _ => None,
        }
    }
}
