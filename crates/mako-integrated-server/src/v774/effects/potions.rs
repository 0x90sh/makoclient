//! What is in a potion.
//!
//! The game's data files hold none of this, only the names (the jar's `data` folder and the registries
//! report were searched). So the real 1.21.11 server was asked in runs 53169258267 and 53172094533.

use mako_protocol::v774::slot::{DataComponent, Slot};

use super::Kind::{
    FireResistance, Infested, InstantDamage, InstantHealth, Invisibility, JumpBoost, Luck,
    NightVision, Oozing, Poison, Regeneration, Resistance, SlowFalling, Slowness, Speed, Strength,
    WaterBreathing, Weakness, Weaving, WindCharged,
};
use super::{Effect, FOREVER, Kind};

/// A stack from a guest can hold any number of effects, and each may take a packet.
const MAX_CUSTOM: usize = 256;

/// Kind, strength and ticks of the effects of a potion, by its network number. The scenes `contents_*`
/// of `mako-difftest/traces/1.21.11-own-effects`.
fn brewed(potion: i32) -> &'static [(Kind, u8, i32)] {
    match potion {
        4 => &[(NightVision, 0, 3600)],
        5 => &[(NightVision, 0, 9600)],
        6 => &[(Invisibility, 0, 3600)],
        7 => &[(Invisibility, 0, 9600)],
        8 => &[(JumpBoost, 0, 3600)],
        9 => &[(JumpBoost, 0, 9600)],
        10 => &[(JumpBoost, 1, 1800)],
        11 => &[(FireResistance, 0, 3600)],
        12 => &[(FireResistance, 0, 9600)],
        13 => &[(Speed, 0, 3600)],
        14 => &[(Speed, 0, 9600)],
        15 => &[(Speed, 1, 1800)],
        16 => &[(Slowness, 0, 1800)],
        17 => &[(Slowness, 0, 4800)],
        18 => &[(Slowness, 3, 400)],
        19 => &[(Slowness, 3, 400), (Resistance, 2, 400)],
        20 => &[(Slowness, 3, 800), (Resistance, 2, 800)],
        21 => &[(Slowness, 5, 400), (Resistance, 3, 400)],
        22 => &[(WaterBreathing, 0, 3600)],
        23 => &[(WaterBreathing, 0, 9600)],
        24 if crate::v774::effects::m(63) => &[(InstantHealth, 1, 1)],
        25 if crate::v774::effects::m(65) => &[],
        26 if crate::v774::effects::m(64) => &[(InstantDamage, 1, 1)],
        27 if crate::v774::effects::m(69) => &[(InstantDamage, 0, 1)],
        24 => &[(InstantHealth, 0, 1)],
        25 => &[(InstantHealth, 1, 1)],
        26 => &[(InstantDamage, 0, 1)],
        27 => &[(InstantDamage, 1, 1)],
        28 => &[(Poison, 0, 900)],
        29 => &[(Poison, 0, 1800)],
        30 => &[(Poison, 1, 432)],
        31 => &[(Regeneration, 0, 900)],
        32 => &[(Regeneration, 0, 1800)],
        33 => &[(Regeneration, 1, 450)],
        34 => &[(Strength, 0, 3600)],
        35 => &[(Strength, 0, 9600)],
        36 => &[(Strength, 1, 1800)],
        37 => &[(Weakness, 0, 1800)],
        38 => &[(Weakness, 0, 4800)],
        39 => &[(Luck, 0, 6000)],
        40 => &[(SlowFalling, 0, 1800)],
        41 => &[(SlowFalling, 0, 4800)],
        42 => &[(WindCharged, 0, 3600)],
        43 => &[(Weaving, 0, 3600)],
        44 => &[(Oozing, 0, 3600)],
        45 => &[(Infested, 0, 3600)],
        _ => &[],
    }
}

/// The effects of a stack in their order: those of its potion, then its own.
pub fn effects_of(stack: &Slot) -> Vec<Effect> {
    let contents = stack.added.iter().find_map(|component| match component {
        DataComponent::PotionContents(contents) => Some(contents),
        _ => None,
    });
    let Some(contents) = contents else {
        return Vec::new();
    };
    let scale = stack.added.iter().find_map(|component| match component {
        DataComponent::PotionDurationScale(scale) => Some(*scale),
        _ => None,
    });
    let scale = if crate::v774::effects::m(66) { 1.0 } else { f64::from(scale.unwrap_or(1.0)) };
    let brewed = contents.potion_id.map_or(&[][..], brewed).iter();
    let brewed = brewed.map(|&(kind, amplifier, left)| Effect::new(kind, amplifier, left));
    let custom = contents.custom_effects.iter().take(MAX_CUSTOM);
    let custom = custom.filter_map(|effect| {
        let details = &effect.details;
        Some(Effect {
            ambient: details.ambient,
            show_particles: details.show_particles,
            show_icon: details.show_icon,
            ..Effect::new(
                Kind::from_id(effect.id)?,
                details.amplifier.clamp(0, 255) as u8,
                details.duration,
            )
        })
    });
    brewed
        .chain(custom)
        .filter_map(|mut effect| {
            if effect.left != FOREVER {
                // Both can be negative, and their product a time again.
                let time = effect.left.max(0);
                effect.left = (f64::from(time) * scale) as i32;
                if effect.left <= 0 {
                    return None;
                }
            }
            Some(effect)
        })
        .collect()
}
