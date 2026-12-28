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

#[cfg(test)]
mod tests {
    use std::error::Error;

    use super::*;

    /// 19,800 zombies killed with Looting 0 to 3 by the real server: how much flesh they left and
    /// how often something rare.
    #[test]
    fn looting_adds_as_much_as_on_the_real_server() -> Result<(), Box<dyn Error>> {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../mako-difftest/traces/1.21.11-mob-gear/table.json"
        );
        let table: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path)?)?;
        let mut rng = Rng::new(5);
        let rows = table["loot"].as_array().ok_or("loot")?;
        assert_eq!(rows.len(), 4);
        for row in rows {
            let number = |value: &serde_json::Value| value.as_f64().ok_or("number");
            let looting = row["looting"].as_i64().ok_or("looting")? as i32;
            let zombies = number(&row["zombies"])?;
            const ROLLS: usize = 200_000;
            let mut ours = [0usize; 6];
            for _ in 0..ROLLS {
                ours[count(0, 2, looting, &mut rng) as usize] += 1;
            }
            let share = zombies / ROLLS as f64;
            let real = row["flesh"].as_array().ok_or("flesh")?;
            let near = |found: f64, expected: f64| {
                (found - expected).abs() <= 3.5 * expected.sqrt() + 1e-9
            };
            for (ours, real) in ours.iter().zip(real) {
                let (ours, real) = (*ours as f64 * share, number(real)?);
                assert!(near(real, ours), "Looting {looting}: {real}, ours {ours}");
            }
            let (rare, ours) = (number(&row["rare"])?, rare_chance(looting) * zombies);
            assert!(
                near(rare, ours),
                "Looting {looting}: {rare} rare, ours {ours}"
            );
        }
        Ok(())
    }
}
