use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex, OnceLock, PoisonError};

use crate::cores::cores;
use crate::trim;

const RESERVED_CORES: usize = 2;

static LOGGED: AtomicBool = AtomicBool::new(false);
static SLOTS: OnceLock<Slots> = OnceLock::new();

/// Every worker writes here at the start and the end of each job. The struct has cache lines of its
/// own, because on a processor with several L3 caches they travel between them.
#[repr(align(128))]
struct Slots {
    free: AtomicUsize,
    waiting: AtomicUsize,
    jobs: AtomicU32,
    lock: Mutex<()>,
    wake: Condvar,
}

impl Slots {
    fn new(free: usize) -> Self {
        Self {
            free: AtomicUsize::new(free),
            waiting: AtomicUsize::new(0),
            jobs: AtomicU32::new(0),
            lock: Mutex::new(()),
            wake: Condvar::new(),
        }
    }

    fn try_take(&self) -> bool {
        let mut free = self.free.load(Ordering::SeqCst);
        while free > 0 {
            match self.free.compare_exchange_weak(
                free,
                free - 1,
                Ordering::SeqCst,
                Ordering::SeqCst,
            ) {
                Ok(_) => return true,
                Err(now) => free = now,
            }
        }
        false
    }

    /// The order matters: this thread first says that it waits and then looks again, while `give`
    /// first frees the slot and then looks for waiting threads. One of them always sees the other.
    fn take(&self) {
        if self.try_take() {
            return;
        }
        let mut guard = self.lock.lock().unwrap_or_else(PoisonError::into_inner);
        self.waiting.fetch_add(1, Ordering::SeqCst);
        while !self.try_take() {
            guard = self
                .wake
                .wait(guard)
                .unwrap_or_else(PoisonError::into_inner);
        }
        self.waiting.fetch_sub(1, Ordering::SeqCst);
    }

    fn give(&self) {
        self.free.fetch_add(1, Ordering::SeqCst);
        if self.waiting.load(Ordering::SeqCst) > 0 {
            // A thread that found no slot holds the lock until it sleeps, so it hears this.
            drop(self.lock.lock().unwrap_or_else(PoisonError::into_inner));
            self.wake.notify_one();
        }
    }
}

pub struct Slot {
    slots: &'static Slots,
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.slots.give();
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
        Slots::new(budget())
    });
    trim::before_job();
    slots.take();
    slots.jobs.fetch_add(1, Ordering::Relaxed);
    Slot { slots }
}

/// How many jobs started since the last call.
pub(crate) fn take_job_count() -> u32 {
    SLOTS
        .get()
        .map_or(0, |slots| slots.jobs.swap(0, Ordering::Relaxed))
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

    #[test]
    fn a_single_slot_is_handed_on_without_losing_a_thread() {
        let slots = Arc::new(Slots::new(1));
        let inside = Arc::new(AtomicUsize::new(0));
        let threads: Vec<_> = (0..4)
            .map(|_| {
                let slots = Arc::clone(&slots);
                let inside = Arc::clone(&inside);
                std::thread::spawn(move || {
                    for _ in 0..2000 {
                        slots.take();
                        assert_eq!(inside.fetch_add(1, Ordering::SeqCst), 0);
                        inside.fetch_sub(1, Ordering::SeqCst);
                        slots.give();
                    }
                })
            })
            .collect();
        for thread in threads {
            assert!(thread.join().is_ok());
        }
        assert_eq!(slots.free.load(Ordering::SeqCst), 1);
        assert_eq!(slots.waiting.load(Ordering::SeqCst), 0);
    }
}
