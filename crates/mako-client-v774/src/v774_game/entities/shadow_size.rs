//! How wide the ground shadow of each mob is: the `shadowRadius` of the recorded render states
//! (`1.21.11-model-mobs`, oracle runs 52117287179 and, for `a5_other_babies`, 52144153204;
//! `1.21.11-model-riders`, 52122040350).

/// The type without its namespace, the radius in blocks of a grown mob and of a baby. A type that is
/// not here has 0.5 and 0.25. A type whose two numbers are the same stayed grown when it was summoned
/// as a baby.
const RADII: [(&str, f32, f32); 52] = [
    ("allay", 0.4, 0.4),
    ("armadillo", 0.4, 0.24),
    ("bat", 0.25, 0.25),
    ("bee", 0.4, 0.2),
    ("camel", 0.7, 0.315),
    ("camel_husk", 0.7, 0.315),
    ("cat", 0.4, 0.2),
    ("cave_spider", 0.56, 0.56),
    ("chicken", 0.3, 0.15),
    ("cod", 0.3, 0.3),
    ("cow", 0.7, 0.35),
    ("creaking", 0.6, 0.6),
    ("dolphin", 0.7, 0.455),
    ("donkey", 0.75, 0.375),
    ("elder_guardian", 1.2, 1.2),
    ("endermite", 0.3, 0.3),
    ("fox", 0.4, 0.2),
    ("frog", 0.3, 0.3),
    ("glow_squid", 0.7, 0.35),
    ("goat", 0.7, 0.35),
    ("hoglin", 0.7, 0.35),
    ("horse", 0.75, 0.375),
    ("iron_golem", 0.7, 0.7),
    ("llama", 0.7, 0.35),
    ("mooshroom", 0.7, 0.35),
    ("mule", 0.75, 0.375),
    ("ocelot", 0.4, 0.2),
    ("panda", 0.9, 0.45),
    ("parrot", 0.3, 0.3),
    ("phantom", 0.75, 0.75),
    ("pig", 0.7, 0.35),
    ("polar_bear", 0.9, 0.45),
    ("rabbit", 0.3, 0.15),
    ("ravager", 1.1, 1.1),
    ("salmon", 0.4, 0.4),
    ("sheep", 0.7, 0.35),
    ("shulker", 0.0, 0.0),
    ("silverfish", 0.3, 0.3),
    ("skeleton_horse", 0.75, 0.375),
    ("sniffer", 1.1, 0.55),
    ("spider", 0.8, 0.8),
    ("squid", 0.7, 0.35),
    ("strider", 0.5, 0.125),
    ("tadpole", 0.14, 0.14),
    ("trader_llama", 0.7, 0.35),
    ("tropical_fish", 0.15, 0.15),
    ("turtle", 0.7, 0.1743),
    ("vex", 0.3, 0.3),
    ("villager", 0.5, 0.125),
    ("warden", 0.9, 0.9),
    ("zoglin", 0.7, 0.35),
    ("zombie_horse", 0.75, 0.375),
];

/// The radius of the shadow of a mob, `None` for a type that was never recorded or has the usual
/// shadow of 0.5 blocks.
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
        assert_eq!(recorded("zombie", false), None);
        assert_eq!(pufferfish(2), 0.3);
    }
}
