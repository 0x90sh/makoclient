//! The start of the game: its stages in the log and the first frame on screen, which work that can wait holds out
//! for.

use std::sync::{Condvar, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

/// A start that never draws, for example a run without a window, must not hold work back for good.
const FIRST_FRAME_LIMIT: Duration = Duration::from_secs(15);
/// With this many cores or fewer, large jobs the first frame does not need run after it, not beside it.
const FEW_CORES: usize = 4;
/// The memory of the start is given back this long after the first frame, once its last jobs have ended.
const SETTLE: Duration = Duration::from_secs(4);

static START: OnceLock<Instant> = OnceLock::new();
static FIRST_FRAME: Gate = Gate::new();

pub fn begin() {
    let _ = START.set(Instant::now());
}

pub fn mark(stage: &str) {
    if let Some(start) = START.get() {
        log::info!(
            "startup {:.1} ms: {stage}",
            start.elapsed().as_secs_f64() * 1000.0
        );
    }
}

/// Opens once and lets everyone through from then on.
struct Gate {
    open: Mutex<bool>,
    opened: Condvar,
}

impl Gate {
    const fn new() -> Self {
        Self {
            open: Mutex::new(false),
            opened: Condvar::new(),
        }
    }

    fn open(&self) {
        *self.open.lock().unwrap_or_else(PoisonError::into_inner) = true;
        self.opened.notify_all();
    }

    fn wait(&self, limit: Duration) {
        let open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        drop(self.opened.wait_timeout_while(open, limit, |open| !*open));
    }
}

/// The first frame is on screen: work that waited for it starts, and the memory of the start is given back soon.
pub fn first_frame_drawn() {
    FIRST_FRAME.open();
    in_background("mako-settle", || {
        mako_sysmem::background::lower_current_thread();
        std::thread::sleep(SETTLE);
        crate::teardown::give_back();
    });
}

/// Holds a worker thread until the first frame is on screen, for work nobody waits for.
pub fn wait_for_first_frame() {
    FIRST_FRAME.wait(FIRST_FRAME_LIMIT);
}

/// Holds a worker thread until the first frame is on screen when there are no cores to spare, for large jobs the
/// player needs soon after it.
pub fn wait_on_few_cores() {
    if std::thread::available_parallelism().is_ok_and(|cores| cores.get() <= FEW_CORES) {
        wait_for_first_frame();
    }
}

fn in_background(name: &str, job: impl FnOnce() + Send + 'static) {
    let spawned = std::thread::Builder::new().name(name.into()).spawn(job);
    if let Err(error) = spawned {
        log::warn!("cannot start the {name} thread: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_gate_holds_until_it_opens_and_never_again() {
        let gate = Gate::new();
        let limit = Duration::from_millis(20);
        let before = Instant::now();
        gate.wait(limit);
        assert!(before.elapsed() >= limit);
        std::thread::scope(|scope| {
            let waiting = scope.spawn(|| gate.wait(Duration::from_secs(60)));
            gate.open();
            assert!(waiting.join().is_ok());
        });
        let before = Instant::now();
        gate.wait(Duration::from_secs(60));
        assert!(before.elapsed() < Duration::from_secs(30));
    }
}
