use mako_integrated_server::SavedExperience;

const MAX_LEVEL: i64 = 100_000;

pub fn bar_cap(level: i32) -> i32 {
    match level {
        30.. => 112 + (level - 30) * 9,
        15..=29 => 37 + (level - 15) * 5,
        _ => 7 + level * 2,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Experience {
    level: i32,
    bar: f32,
    total: i32,
}

impl Experience {
    pub fn level(&self) -> i32 {
        self.level
    }

    pub fn bar(&self) -> f32 {
        self.bar
    }

    pub fn add(&mut self, amount: i32) {
        let amount = amount.clamp(0, i32::MAX - self.total);
        self.bar += amount as f32 / bar_cap(self.level) as f32;
        self.total += amount;
        while self.bar >= 1.0 {
            self.bar = (self.bar - 1.0) * bar_cap(self.level) as f32;
            self.level += 1;
            self.bar /= bar_cap(self.level) as f32;
        }
    }

    pub fn add_levels(&mut self, levels: i32) {
        self.level = self.level.saturating_add(levels);
        if self.level < 0 {
            *self = Self::default();
        }
    }

    pub fn death_drop(&self) -> i32 {
        (self.level * 7).min(100)
    }

    pub fn saved(&self) -> SavedExperience {
        SavedExperience {
            level: i64::from(self.level),
            bar: f64::from(self.bar),
            total: i64::from(self.total),
            seed: None,
        }
    }

    pub fn restored(saved: &SavedExperience) -> Self {
        Self {
            level: saved.level.clamp(0, MAX_LEVEL) as i32,
            bar: if saved.bar.is_finite() {
                saved.bar.clamp(0.0, 0.999) as f32
            } else {
                0.0
            },
            total: saved.total.clamp(0, i64::from(i32::MAX)) as i32,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_cap_follows_the_three_level_ranges() {
        assert_eq!(bar_cap(0), 7);
        assert_eq!(bar_cap(14), 35);
        assert_eq!(bar_cap(15), 37);
        assert_eq!(bar_cap(29), 107);
        assert_eq!(bar_cap(30), 112);
        assert_eq!(bar_cap(31), 121);
    }

    #[test]
    fn seven_points_make_the_first_level() {
        let mut xp = Experience::default();
        xp.add(3);
        assert_eq!(xp.level(), 0);
        assert!((xp.bar() - 3.0 / 7.0).abs() < 1e-6);
        xp.add(4);
        assert_eq!(xp.level(), 1);
        assert!(xp.bar() < 1e-6);
    }

    #[test]
    fn many_points_cross_several_levels_and_keep_the_remainder() {
        let mut xp = Experience::default();
        xp.add(7 + 9 + 11 + 5);
        assert_eq!(xp.level(), 3);
        assert!((xp.bar() - 5.0 / 13.0).abs() < 1e-5);
        let mut full = Experience::default();
        full.add(1396);
        assert_eq!(full.level(), 30);
    }

    #[test]
    fn dying_drops_seven_points_per_level_up_to_one_hundred() {
        let mut xp = Experience::default();
        xp.add(1395);
        assert_eq!(xp.death_drop(), 100);
        let mut low = Experience::default();
        low.add(7 + 9);
        assert_eq!(low.death_drop(), 14);
    }

    #[test]
    fn saved_experience_is_clamped() {
        let xp = Experience::restored(&SavedExperience {
            level: -5,
            bar: f64::NAN,
            total: i64::MAX,
            seed: None,
        });
        assert_eq!(xp.level(), 0);
        assert_eq!(xp.bar(), 0.0);
        let big = Experience::restored(&SavedExperience {
            level: i64::MAX,
            bar: 7.0,
            total: -1,
            seed: None,
        });
        assert_eq!(big.level(), MAX_LEVEL as i32);
        assert!(big.bar() < 1.0);
    }

    #[test]
    fn a_round_trip_keeps_the_state() {
        let mut xp = Experience::default();
        xp.add(321);
        assert_eq!(Experience::restored(&xp.saved()), xp);
    }
}
