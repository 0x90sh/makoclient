use std::time::{Duration, Instant};

use crate::{ModConfig, SettingValue, TRADE_INDICATOR};

/// Health and absorption of a player, in health points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Points {
    pub health: f32,
    pub absorption: f32,
}

impl Points {
    /// Rounded up as the hearts on the screen are. `None` for a dead player and for a server that
    /// sends no real number.
    fn whole(self) -> Option<i32> {
        (self.health.is_finite() && self.health > 0.0).then(|| {
            let absorption = self.absorption.max(0.0).ceil() as i32;
            (self.health.ceil() as i32).saturating_add(absorption)
        })
    }
}

/// How many health points more the player has than the other one; less than zero when it has fewer.
pub fn trade_difference(own: Points, theirs: Points) -> Option<i32> {
    Some(own.whole()?.saturating_sub(theirs.whole()?))
}

/// The player hit last, and when the fight with it last went on.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Trade {
    last: Option<(i32, Instant)>,
}

impl Trade {
    /// Seconds without a hit after which the fight counts as over.
    pub fn hold(config: &ModConfig) -> Duration {
        match config.value(TRADE_INDICATOR, "hide_after") {
            Some(SettingValue::Number(seconds)) if seconds.is_finite() => {
                Duration::from_secs_f32(seconds.clamp(1.0, 15.0))
            }
            _ => Duration::from_secs(5),
        }
    }

    pub fn attack(&mut self, target: i32, now: Instant) {
        self.last = Some((target, now));
    }

    /// The player was hurt: a fight that still goes on does not end yet.
    pub fn hurt(&mut self, hold: Duration, now: Instant) {
        self.last = self.target(hold, now).map(|target| (target, now));
    }

    pub fn died(&mut self, id: i32) {
        if self.last.is_some_and(|(target, _)| target == id) {
            self.reset();
        }
    }

    pub fn target(&self, hold: Duration, now: Instant) -> Option<i32> {
        self.last
            .filter(|(_, at)| now.saturating_duration_since(*at) < hold)
            .map(|(target, _)| target)
    }

    pub fn reset(&mut self) {
        self.last = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOLD: Duration = Duration::from_secs(5);

    fn points(health: f32, absorption: f32) -> Points {
        Points { health, absorption }
    }

    #[test]
    fn the_difference_counts_whole_points_and_absorption() {
        let difference = |own, theirs| trade_difference(own, theirs);
        assert_eq!(difference(points(20.0, 0.0), points(16.0, 0.0)), Some(4));
        assert_eq!(difference(points(9.5, 0.0), points(13.0, 0.0)), Some(-3));
        assert_eq!(difference(points(20.0, 4.0), points(20.0, 0.0)), Some(4));
        assert_eq!(difference(points(20.0, 0.0), points(18.0, 2.0)), Some(0));
    }

    #[test]
    fn no_number_without_the_real_health_of_both() {
        let own = points(20.0, 0.0);
        for health in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            assert_eq!(trade_difference(own, points(health, 0.0)), None);
            assert_eq!(trade_difference(points(health, 0.0), own), None);
        }
        assert_eq!(trade_difference(own, points(20.0, f32::NAN)), Some(0));
        assert_eq!(
            trade_difference(points(f32::MAX, f32::MAX), points(1.0, -9.0)),
            Some(i32::MAX - 1)
        );
    }

    #[test]
    fn the_fight_ends_after_some_seconds_without_a_hit() {
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        let mut trade = Trade::default();
        trade.hurt(HOLD, start);
        assert_eq!(trade.target(HOLD, start), None);
        trade.attack(7, start);
        assert_eq!(trade.target(HOLD, at(4)), Some(7));
        assert_eq!(trade.target(HOLD, at(5)), None);
        trade.hurt(HOLD, at(4));
        assert_eq!(trade.target(HOLD, at(8)), Some(7));
        trade.hurt(HOLD, at(20));
        assert_eq!(trade.target(HOLD, at(20)), None, "an old fight stays over");
    }

    #[test]
    fn the_last_player_hit_counts_until_it_dies() {
        let now = Instant::now();
        let mut trade = Trade::default();
        trade.attack(7, now);
        trade.attack(8, now);
        trade.died(7);
        assert_eq!(trade.target(HOLD, now), Some(8));
        trade.died(8);
        assert_eq!(trade.target(HOLD, now), None);
    }

    #[test]
    fn the_time_comes_from_the_setting() {
        let mut config = ModConfig::default();
        assert!(!config.enabled(TRADE_INDICATOR));
        assert_eq!(Trade::hold(&config), HOLD);
        assert!(config.set_value(TRADE_INDICATOR, "hide_after", SettingValue::Number(12.0)));
        assert_eq!(Trade::hold(&config), Duration::from_secs(12));
    }
}
