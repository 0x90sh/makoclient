//! Measures how long a world takes to show.

use std::time::{Duration, Instant};

/// No column for this long means the server has sent the view.
const VIEW_COMPLETE: Duration = Duration::from_secs(1);

/// Logs how long the terrain takes to show after a join or a change of dimension.
#[derive(Default)]
pub struct LoadTimer {
    since: Option<Instant>,
    columns: usize,
    last_column: Option<Instant>,
    drawn: Option<Instant>,
}

impl LoadTimer {
    pub fn begin(&mut self, now: Instant) {
        *self = Self {
            since: Some(now),
            ..Self::default()
        };
    }

    pub fn column(&mut self) {
        if self.since.is_some() {
            self.columns += 1;
            self.last_column = Some(Instant::now());
            self.drawn = None;
        }
    }

    /// `drawn`: no section waits for its mesh.
    pub fn frame(&mut self, now: Instant, drawn: bool) {
        let (Some(since), Some(last)) = (self.since, self.last_column) else {
            return;
        };
        if !drawn {
            self.drawn = None;
            return;
        }
        let done = *self.drawn.get_or_insert(now);
        if now.saturating_duration_since(last) >= VIEW_COMPLETE {
            log::info!(
                "terrain: {} columns came within {} ms and were drawn after {} ms",
                self.columns,
                last.saturating_duration_since(since).as_millis(),
                done.saturating_duration_since(since).as_millis()
            );
            self.since = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_load_time_ends_once_no_more_columns_come() {
        let start = Instant::now();
        let mut timer = LoadTimer::default();
        timer.begin(start);
        timer.column();
        timer.frame(Instant::now(), false);
        assert!(timer.drawn.is_none());
        timer.frame(Instant::now(), true);
        assert!(timer.drawn.is_some());
        timer.frame(Instant::now() + 2 * VIEW_COMPLETE, true);
        assert!(timer.since.is_none());
    }
}
