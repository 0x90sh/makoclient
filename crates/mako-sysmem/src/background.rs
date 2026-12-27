use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex, OnceLock, PoisonError};

use crate::cores::cores;
use crate::trim;

const RESERVED_CORES: usize = 2;

static LOGGED: AtomicBool = AtomicBool::new(false);
static SLOTS: OnceLock<Slots> = OnceLock::new();

struct Slots {
    state: Mutex<SlotState>,
    wake: Condvar,
}

struct SlotState {
    free: usize,
    waiting: usize,
}

pub struct Slot {
    slots: &'static Slots,
}

impl Drop for Slot {
    fn drop(&mut self) {
        let mut state = self
            .slots
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        state.free += 1;
        let wanted = state.waiting > 0;
        drop(state);
        // Waking is a system call even when nobody waits.
        if wanted {
            self.slots.wake.notify_one();
        }
    }
}

/// How many background jobs may run at once: all hardware threads but the two that the frame needs.
/// `MAKO_BACKGROUND_JOBS=<n>` sets another number for comparisons. Finding out reads files on Linux,
/// so it happens once.
pub fn budget() -> usize {
    static BUDGET: OnceLock<usize> = OnceLock::new();
    *BUDGET.get_or_init(|| {
        std::env::var("MAKO_BACKGROUND_JOBS")
            .ok()
            .and_then(|jobs| jobs.parse().ok())
            .unwrap_or_else(|| cores().logical.saturating_sub(RESERVED_CORES))
            .max(1)
    })
}

pub fn slot() -> Slot {
    let slots = SLOTS.get_or_init(|| {
        trim::start_returning_memory();
        Slots {
            state: Mutex::new(SlotState {
                free: budget(),
                waiting: 0,
            }),
            wake: Condvar::new(),
        }
    });
    trim::before_job();
    let mut state = slots.state.lock().unwrap_or_else(PoisonError::into_inner);
    while state.free == 0 {
        state.waiting += 1;
        state = slots
            .wake
            .wait(state)
            .unwrap_or_else(PoisonError::into_inner);
        state.waiting -= 1;
    }
    state.free -= 1;
    Slot { slots }
}

pub fn lower_current_thread() {
    if let Err(error) = lower()
        && !LOGGED.swap(true, Ordering::Relaxed)
    {
        log::warn!("cannot lower the priority of background threads: {error}");
    }
}

fn lower() -> std::io::Result<()> {
    crate::os::lower_current_thread()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::AtomicUsize;

    use super::*;

    #[test]
    fn the_budget_leaves_cores_for_the_frame_threads() {
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        let budget = budget();
        assert!(budget >= 1);
        if cores > RESERVED_CORES {
            assert_eq!(budget, cores - RESERVED_CORES);
        }
    }

    #[test]
    fn a_thread_can_lower_itself() {
        let lowered = std::thread::spawn(|| lower().is_ok()).join();
        assert!(lowered.is_ok_and(|ok| ok));
    }

    #[test]
    fn no_more_slots_than_the_budget_are_held_at_once() {
        let running = Arc::new(AtomicUsize::new(0));
        let most = Arc::new(AtomicUsize::new(0));
        let threads: Vec<_> = (0..budget() * 3)
            .map(|_| {
                let running = Arc::clone(&running);
                let most = Arc::clone(&most);
                std::thread::spawn(move || {
                    for _ in 0..20 {
                        let _slot = slot();
                        let now = running.fetch_add(1, Ordering::SeqCst) + 1;
                        most.fetch_max(now, Ordering::SeqCst);
                        std::thread::yield_now();
                        running.fetch_sub(1, Ordering::SeqCst);
                    }
                })
            })
            .collect();
        for thread in threads {
            assert!(thread.join().is_ok());
        }
        assert!(most.load(Ordering::SeqCst) <= budget());
        assert!(most.load(Ordering::SeqCst) >= 1);
    }
}
