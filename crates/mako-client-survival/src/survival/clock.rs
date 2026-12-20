const DAY_LENGTH: u64 = 24_000;
const START: u64 = 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TickClock {
    ticks: u64,
    paused: bool,
    frozen: bool,
}

impl Default for TickClock {
    fn default() -> Self {
        Self {
            ticks: START,
            paused: false,
            frozen: false,
        }
    }
}

impl TickClock {
    pub fn at(time_of_day: u64) -> Self {
        Self {
            ticks: time_of_day,
            paused: false,
            frozen: false,
        }
    }

    pub fn tick(&mut self) {
        if !self.paused && !self.frozen {
            self.ticks += 1;
        }
    }

    pub fn set(&mut self, ticks: u64) {
        self.ticks = ticks;
    }

    pub fn add(&mut self, ticks: u64) {
        self.ticks = self.ticks.saturating_add(ticks);
    }

    pub fn set_frozen(&mut self, frozen: bool) {
        self.frozen = frozen;
    }

    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
    }

    pub fn total(&self) -> u64 {
        self.ticks
    }

    pub fn time_of_day(&self) -> u64 {
        self.ticks % DAY_LENGTH
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_tick_is_one_time_unit_and_a_day_wraps_at_24000() {
        let mut clock = TickClock::default();
        assert_eq!(clock.time_of_day(), 1000);
        for _ in 0..22_999 {
            clock.tick();
        }
        assert_eq!(clock.time_of_day(), 23_999);
        clock.tick();
        assert_eq!(clock.time_of_day(), 0);
        clock.tick();
        assert_eq!(clock.time_of_day(), 1);
    }

    #[test]
    fn a_saved_time_of_day_is_restored_inside_one_day() {
        assert_eq!(TickClock::at(18_000).time_of_day(), 18_000);
        assert_eq!(TickClock::at(30_000).time_of_day(), 6_000);
        assert_eq!(TickClock::at(30_000).total(), 30_000);
    }

    #[test]
    fn a_frozen_clock_can_still_be_set_and_moved_forward() {
        let mut clock = TickClock::default();
        clock.set_frozen(true);
        clock.tick();
        assert_eq!(clock.total(), 1000);
        clock.set(13_000);
        clock.add(12_000);
        assert_eq!(clock.total(), 25_000);
        assert_eq!(clock.time_of_day(), 1000);
        clock.set_frozen(false);
        clock.tick();
        assert_eq!(clock.total(), 25_001);
    }

    #[test]
    fn a_paused_clock_stands_still_and_resumes_where_it_stopped() {
        let mut clock = TickClock::default();
        for _ in 0..100 {
            clock.tick();
        }
        clock.set_paused(true);
        for _ in 0..500 {
            clock.tick();
        }
        assert_eq!(clock.time_of_day(), 1100);
        clock.set_paused(false);
        clock.tick();
        assert_eq!(clock.time_of_day(), 1101);
    }
}
