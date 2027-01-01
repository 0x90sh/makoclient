use std::time::{Duration, Instant};

pub const KILL_WINDOW: Duration = Duration::from_secs(3);

pub const KILL_SOUND_EVENTS: &[&str] = &[
    "random.orb",
    "random.levelup",
    "note.pling",
    "random.anvil_land",
];

pub const OWN_KILL_SOUND: usize = 4;

pub fn kill_sound_event(index: usize) -> &'static str {
    KILL_SOUND_EVENTS
        .get(index)
        .copied()
        .unwrap_or(KILL_SOUND_EVENTS[0])
}

const MODERN_KILL_SOUND_EVENTS: &[&str] = &[
    "minecraft:entity.experience_orb.pickup",
    "minecraft:entity.player.levelup",
    "minecraft:block.note_block.pling",
    "minecraft:block.anvil.land",
];

pub fn modern_kill_sound_event(legacy: &str) -> &'static str {
    let index = KILL_SOUND_EVENTS.iter().position(|event| *event == legacy);
    MODERN_KILL_SOUND_EVENTS[index.unwrap_or(0)]
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct KillTracker {
    last: Option<(i32, bool, Instant)>,
}

impl KillTracker {
    pub fn attack(&mut self, target: i32, player: bool, now: Instant) {
        self.last = Some((target, player, now));
    }

    pub fn died(&mut self, id: i32, players_only: bool, now: Instant) -> bool {
        let Some((target, player, at)) = self.last else {
            return false;
        };
        if target != id {
            return false;
        }
        self.last = None;
        now.saturating_duration_since(at) <= KILL_WINDOW && (player || !players_only)
    }

    pub fn reset(&mut self) {
        self.last = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::KILL_SOUND_NAMES;

    #[test]
    fn a_death_soon_after_a_hit_is_a_kill() {
        let start = Instant::now();
        let mut tracker = KillTracker::default();
        tracker.attack(7, true, start);
        assert!(tracker.died(7, true, start + Duration::from_secs(1)));
    }

    #[test]
    fn a_death_too_long_after_the_hit_is_not_a_kill() {
        let start = Instant::now();
        let mut tracker = KillTracker::default();
        tracker.attack(7, true, start);
        assert!(!tracker.died(7, true, start + KILL_WINDOW + Duration::from_millis(1)));
    }

    #[test]
    fn another_entity_dying_is_not_a_kill() {
        let start = Instant::now();
        let mut tracker = KillTracker::default();
        tracker.attack(7, true, start);
        assert!(!tracker.died(8, true, start + Duration::from_secs(1)));
        assert!(tracker.died(7, true, start + Duration::from_secs(2)));
    }

    #[test]
    fn a_kill_counts_once() {
        let start = Instant::now();
        let mut tracker = KillTracker::default();
        tracker.attack(7, true, start);
        assert!(tracker.died(7, true, start));
        assert!(!tracker.died(7, true, start));
    }

    #[test]
    fn no_hit_means_no_kill() {
        let mut tracker = KillTracker::default();
        assert!(!tracker.died(7, false, Instant::now()));
    }

    #[test]
    fn the_latest_target_is_the_one_that_counts() {
        let start = Instant::now();
        let mut tracker = KillTracker::default();
        tracker.attack(7, true, start);
        tracker.attack(9, true, start + Duration::from_secs(1));
        assert!(!tracker.died(7, true, start + Duration::from_secs(2)));
        assert!(tracker.died(9, true, start + Duration::from_secs(2)));
    }

    #[test]
    fn mobs_count_only_when_players_only_is_off() {
        let start = Instant::now();
        let mut tracker = KillTracker::default();
        tracker.attack(7, false, start);
        assert!(!tracker.died(7, true, start));
        tracker.attack(7, false, start);
        assert!(tracker.died(7, false, start));
    }

    #[test]
    fn reset_forgets_the_hit() {
        let start = Instant::now();
        let mut tracker = KillTracker::default();
        tracker.attack(7, true, start);
        tracker.reset();
        assert!(!tracker.died(7, true, start));
    }

    #[test]
    fn every_name_has_an_event_and_bad_indexes_fall_back() {
        assert_eq!(OWN_KILL_SOUND, KILL_SOUND_EVENTS.len());
        assert_eq!(KILL_SOUND_NAMES.len(), OWN_KILL_SOUND + 1);
        assert_eq!(kill_sound_event(99), KILL_SOUND_EVENTS[0]);
    }
}
