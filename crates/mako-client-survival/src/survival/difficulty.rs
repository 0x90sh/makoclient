use super::vitals::Damage;

pub const PEACEFUL: u8 = 0;
pub const EASY: u8 = 1;
pub const NORMAL: u8 = 2;
pub const HARD: u8 = 3;

const EASY_STARVE_FLOOR: f32 = 10.0;
const NORMAL_STARVE_FLOOR: f32 = 1.0;
const HARD_SCALE: f32 = 1.5;

pub fn scaled_damage(difficulty: u8, source: Damage, amount: f32) -> f32 {
    if !matches!(source, Damage::Mob | Damage::Arrow | Damage::Explosion) {
        return amount;
    }
    match difficulty {
        PEACEFUL => 0.0,
        EASY => (amount / 2.0 + 1.0).min(amount),
        NORMAL => amount,
        _ => amount * HARD_SCALE,
    }
}

pub fn starve_floor(difficulty: u8) -> f32 {
    match difficulty {
        PEACEFUL | EASY => EASY_STARVE_FLOOR,
        NORMAL => NORMAL_STARVE_FLOOR,
        _ => 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn easy_halves_mob_damage_plus_one_but_never_raises_it() {
        assert_eq!(scaled_damage(EASY, Damage::Mob, 3.0), 2.5);
        assert_eq!(scaled_damage(EASY, Damage::Mob, 6.0), 4.0);
        assert_eq!(scaled_damage(EASY, Damage::Mob, 1.0), 1.0);
        assert_eq!(scaled_damage(EASY, Damage::Arrow, 0.5), 0.5);
    }

    #[test]
    fn hard_adds_half_and_peaceful_blocks_mob_damage() {
        assert_eq!(scaled_damage(HARD, Damage::Mob, 4.0), 6.0);
        assert_eq!(scaled_damage(HARD, Damage::Explosion, 20.0), 30.0);
        assert_eq!(scaled_damage(NORMAL, Damage::Mob, 3.0), 3.0);
        assert_eq!(scaled_damage(PEACEFUL, Damage::Arrow, 4.0), 0.0);
    }

    #[test]
    fn world_damage_does_not_scale() {
        for difficulty in [PEACEFUL, EASY, NORMAL, HARD] {
            for source in [Damage::Fall, Damage::Lava, Damage::Drown, Damage::Magic] {
                assert_eq!(scaled_damage(difficulty, source, 5.0), 5.0);
            }
        }
    }

    #[test]
    fn starvation_stops_at_ten_one_or_zero_health() {
        assert_eq!(starve_floor(EASY), 10.0);
        assert_eq!(starve_floor(NORMAL), 1.0);
        assert_eq!(starve_floor(HARD), 0.0);
    }
}
