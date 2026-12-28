//! What Looting adds to what mobs leave behind, from the game's loot tables; compared with 19,800
//! killed zombies (`1.21.11-mob-gear`, Oracle run 52335942700).

use super::super::items::Rng;

/// Looting's number in the real client's list of enchantments.
pub const ENCHANTMENT: i32 = 18;
/// The highest level it has in survival.
pub const MOST: i32 = 3;

/// A count from `low` to `high`, and for each level of Looting up to one more.
pub fn count(low: i32, high: i32, looting: i32, rng: &mut Rng) -> i32 {
    let count = low + (rng.unit() * f64::from(high - low + 1)) as i32;
    let more = if looting > 0 {
        (rng.unit() * f64::from(looting)).round() as i32
    } else {
        0
    };
    count.min(high) + more
}

/// The chance of a zombie's iron ingot, carrot or potato.
pub fn rare_chance(looting: i32) -> f64 {
    match looting {
        ..=0 => 0.025,
        level => 0.035 + 0.01 * f64::from(level - 1),
    }
}
