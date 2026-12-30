//! How long a player's answers take, as the player list shows it.

use std::time::Instant;

#[derive(Debug, Default)]
pub(super) struct Ping {
    asked: Option<(i64, Instant)>,
    latency: i32,
}

impl Ping {
    pub fn ask(&mut self, id: i64, now: Instant) {
        self.asked = Some((id, now));
    }

    /// Every answer moves the shown time by a quarter of the way: a guest that took 400 ms for each
    /// was listed with 100, 231, 305, 346, 369 and 383 ms, two answers apart (Oracle traces run
    /// 52830430334).
    pub fn answered(&mut self, id: i64, now: Instant) {
        let Some((_, asked)) = self.asked.take_if(|(asked, _)| *asked == id) else {
            return;
        };
        let took = i32::try_from(now.duration_since(asked).as_millis()).unwrap_or(i32::MAX / 4);
        self.latency = (self.latency * 3 + took.min(i32::MAX / 4)) / 4;
    }

    pub fn latency(&self) -> i32 {
        self.latency
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn the_ping_follows_the_answers_as_in_a_real_hosts_list() {
        let mut ping = Ping::default();
        let mut listed = Vec::new();
        let begin = Instant::now();
        for id in 0..11 {
            ping.ask(id, begin);
            ping.answered(id, begin + Duration::from_millis(400));
            if id % 2 == 0 {
                listed.push(ping.latency());
            }
        }
        for (listed, real) in listed.iter().zip([100, 231, 305, 346, 369, 383]) {
            assert!((listed - real).abs() <= 2, "{listed} for {real}");
        }
    }

    #[test]
    fn only_the_answer_to_the_last_question_counts_and_only_once() {
        let mut ping = Ping::default();
        let begin = Instant::now();
        let late = begin + Duration::from_secs(4);
        ping.answered(0, late);
        ping.ask(1, begin);
        ping.answered(2, late);
        assert_eq!(ping.latency(), 0);
        ping.answered(1, late);
        ping.answered(1, late);
        assert_eq!(ping.latency(), 1000);
        ping.ask(3, begin);
        ping.answered(3, begin + Duration::from_secs(u64::from(u32::MAX)));
        assert!(ping.latency() > 0);
    }
}
