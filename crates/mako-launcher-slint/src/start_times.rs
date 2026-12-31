//! How long each stage of opening the launcher took, in `launcher.log` beside the game's log.

use std::path::PathBuf;
use std::time::{Duration, Instant};

pub struct StartTimes {
    began: Instant,
    stages: Vec<(&'static str, Duration)>,
}

impl StartTimes {
    pub fn begin() -> Self {
        Self {
            began: Instant::now(),
            stages: Vec::new(),
        }
    }

    pub fn mark(&mut self, stage: &'static str) {
        self.stages.push((stage, self.began.elapsed()));
    }

    fn text(&self) -> String {
        self.stages
            .iter()
            .map(|(stage, at)| format!("startup {} ms: {stage}\n", at.as_millis()))
            .collect()
    }

    pub fn write(self, path: PathBuf) {
        std::thread::spawn(move || {
            if let Err(error) = std::fs::write(path, self.text()) {
                eprintln!("Cannot write the start times: {error}");
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_stage_is_a_line_with_its_time() {
        let times = StartTimes {
            began: Instant::now(),
            stages: vec![
                ("window created", Duration::from_millis(12)),
                ("window shown", Duration::from_millis(340)),
            ],
        };
        assert_eq!(
            times.text(),
            "startup 12 ms: window created\nstartup 340 ms: window shown\n"
        );
    }
}
