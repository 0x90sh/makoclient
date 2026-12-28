//! How wide the ground shadow of each mob is: the `shadowRadius` of the recorded render states
//! (`1.21.11-model-mobs`, oracle runs 52117287179 and, for the babies, 52144153204 and 52332494252;
//! `1.21.11-model-riders`, 52122040350; `1.21.11-shots-angry-enderman/ea_shadows`, 52324079553). The rest is
//! from the scenes of other topics: bogged, piglin brute, vindicator and zombie villager 51215852669 (its baby
//! 52103824979), illusioner 52103631793, ender dragon 51201381430, giant 51075752290.

/// The type without its namespace, the radius in blocks of a grown mob and of a baby. A type whose two
/// numbers are the same has no baby, or stayed grown when it was summoned as one. Every living type is
/// here but [`OWN_RULE`].
const RADII: [(&str, f32, f32); 89] = [
    ("allay", 0.4, 0.4),
    ("armadillo", 0.4, 0.24),
    ("armor_stand", 0.0, 0.0),
    ("axolotl", 0.5, 0.25),
    ("bat", 0.25, 0.25),
    ("bee", 0.4, 0.2),
    ("blaze", 0.5, 0.5),
    ("bogged", 0.5, 0.5),
    ("breeze", 0.5, 0.5),
    ("camel", 0.7, 0.315),
    ("camel_husk", 0.7, 0.315),
    ("cat", 0.4, 0.2),
    ("cave_spider", 0.56, 0.56),
    ("chicken", 0.3, 0.15),
    ("cod", 0.3, 0.3),
    ("copper_golem", 0.5, 0.5),
    ("cow", 0.7, 0.35),
    ("creaking", 0.6, 0.6),
    ("creeper", 0.5, 0.5),
    ("dolphin", 0.7, 0.455),
    ("donkey", 0.75, 0.375),
    ("drowned", 0.5, 0.25),
    ("elder_guardian", 1.2, 1.2),
    ("ender_dragon", 0.5, 0.5),
    ("enderman", 0.5, 0.5),
    ("endermite", 0.3, 0.3),
    ("evoker", 0.5, 0.5),
    ("fox", 0.4, 0.2),
    ("frog", 0.3, 0.3),
    ("ghast", 1.5, 1.5),
    ("giant", 3.0, 3.0),
    ("glow_squid", 0.7, 0.35),
    ("goat", 0.7, 0.35),
    ("guardian", 0.5, 0.5),
    ("happy_ghast", 2.0, 0.475),
    ("hoglin", 0.7, 0.35),
    ("horse", 0.75, 0.375),
    ("husk", 0.5, 0.25),
    ("illusioner", 0.5, 0.5),
    ("iron_golem", 0.7, 0.7),
    ("llama", 0.7, 0.35),
    ("mannequin", 0.5, 0.5),
    ("mooshroom", 0.7, 0.35),
    ("mule", 0.75, 0.375),
    ("nautilus", 0.7, 0.35),
    ("ocelot", 0.4, 0.2),
    ("panda", 0.9, 0.45),
    ("parched", 0.5, 0.5),
    ("parrot", 0.3, 0.3),
    ("phantom", 0.75, 0.75),
    ("pig", 0.7, 0.35),
    ("piglin", 0.5, 0.25),
    ("piglin_brute", 0.5, 0.5),
    ("pillager", 0.5, 0.5),
    ("player", 0.5, 0.5),
    ("polar_bear", 0.9, 0.45),
    ("rabbit", 0.3, 0.15),
    ("ravager", 1.1, 1.1),
    ("salmon", 0.4, 0.4),
    ("sheep", 0.7, 0.35),
    ("shulker", 0.0, 0.0),
    ("silverfish", 0.3, 0.3),
    ("skeleton", 0.5, 0.5),
    ("skeleton_horse", 0.75, 0.375),
    ("sniffer", 1.1, 0.55),
    ("snow_golem", 0.5, 0.5),
    ("spider", 0.8, 0.8),
    ("squid", 0.7, 0.35),
    ("stray", 0.5, 0.5),
    ("strider", 0.5, 0.125),
    ("tadpole", 0.14, 0.14),
    ("trader_llama", 0.7, 0.35),
    ("tropical_fish", 0.15, 0.15),
    ("turtle", 0.7, 0.1743),
    ("vex", 0.3, 0.3),
    ("villager", 0.5, 0.125),
    ("vindicator", 0.5, 0.5),
    ("wandering_trader", 0.5, 0.5),
    ("warden", 0.9, 0.9),
    ("witch", 0.5, 0.5),
    ("wither", 1.0, 1.0),
    ("wither_skeleton", 0.5, 0.5),
    ("wolf", 0.5, 0.25),
    ("zoglin", 0.7, 0.35),
    ("zombie", 0.5, 0.25),
    ("zombie_horse", 0.75, 0.375),
    ("zombie_nautilus", 0.7, 0.7),
    ("zombie_villager", 0.5, 0.25),
    ("zombified_piglin", 0.5, 0.25),
];

/// Living types whose shadow follows their size.
#[cfg(test)]
const OWN_RULE: [&str; 3] = ["magma_cube", "pufferfish", "slime"];

/// The radius of the shadow of a mob, `None` for what is not living or has its [`OWN_RULE`].
pub fn recorded(short: &str, baby: bool) -> Option<f32> {
    let at = RADII
        .binary_search_by(|(name, ..)| (*name).cmp(short))
        .ok()?;
    RADII.get(at).map(|row| if baby { row.2 } else { row.1 })
}

/// A pufferfish casts a wider shadow the more it has blown itself up (0 to 2).
pub fn pufferfish(puff: u8) -> f32 {
    0.1 * f32::from(puff.min(2) + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_recorded_type_is_found() {
        assert!(RADII.windows(2).all(|pair| pair[0].0 < pair[1].0));
        for (name, grown, baby) in RADII {
            assert_eq!(recorded(name, false), Some(grown));
            assert_eq!(recorded(name, true), Some(baby));
        }
        assert_eq!(pufferfish(2), 0.3);
    }

    /// The living types of 1.21.11: those with a spawn egg, and the five without one.
    const LIVING: &str = "\
        allay armadillo armor_stand axolotl bat bee blaze bogged breeze camel camel_husk cat \
        cave_spider chicken cod copper_golem cow creaking creeper dolphin donkey drowned \
        elder_guardian ender_dragon enderman endermite evoker fox frog ghast giant glow_squid \
        goat guardian happy_ghast hoglin horse husk illusioner iron_golem llama magma_cube \
        mannequin mooshroom mule nautilus ocelot panda parched parrot phantom pig piglin \
        piglin_brute pillager player polar_bear pufferfish rabbit ravager salmon sheep shulker \
        silverfish skeleton skeleton_horse slime sniffer snow_golem spider squid stray strider \
        tadpole trader_llama tropical_fish turtle vex villager vindicator wandering_trader \
        warden witch wither wither_skeleton wolf zoglin zombie zombie_horse zombie_nautilus \
        zombie_villager zombified_piglin";

    #[test]
    fn every_living_type_has_a_recorded_shadow_or_its_own_rule() {
        let living: Vec<&str> = LIVING.split_whitespace().collect();
        assert_eq!(living.len(), 92);
        for name in &living {
            assert!(
                recorded(name, false).is_some() != OWN_RULE.contains(name),
                "{name}"
            );
        }
        assert_eq!(living.len(), RADII.len() + OWN_RULE.len());
        for (name, radius) in [("wither", 1.0), ("ghast", 1.5), ("happy_ghast", 2.0)] {
            assert_eq!(recorded(name, false), Some(radius), "{name}");
        }
    }
}
