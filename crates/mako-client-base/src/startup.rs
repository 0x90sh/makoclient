use std::sync::OnceLock;
use std::time::{Duration, Instant};

static START: OnceLock<Instant> = OnceLock::new();

pub fn begin() {
    let _ = START.set(Instant::now());
}

/// How long the program runs already.
pub fn elapsed() -> Duration {
    START.get_or_init(Instant::now).elapsed()
}

pub fn mark(stage: &str) {
    if let Some(start) = START.get() {
        log::info!(
            "startup {:.1} ms: {stage}",
            start.elapsed().as_secs_f64() * 1000.0
        );
    }
}
