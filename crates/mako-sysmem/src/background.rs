use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex, OnceLock, PoisonError};

const RESERVED_CORES: usize = 2;

static LOGGED: AtomicBool = AtomicBool::new(false);
static SLOTS: OnceLock<Slots> = OnceLock::new();

struct Slots {
    free: Mutex<usize>,
    wake: Condvar,
}

pub struct Slot {
    slots: &'static Slots,
}

impl Drop for Slot {
    fn drop(&mut self) {
        *self
            .slots
            .free
            .lock()
            .unwrap_or_else(PoisonError::into_inner) += 1;
        self.slots.wake.notify_one();
    }
}

pub fn budget() -> usize {
    std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .saturating_sub(RESERVED_CORES)
        .max(1)
}

pub fn slot() -> Slot {
    let slots = SLOTS.get_or_init(|| Slots {
        free: Mutex::new(budget()),
        wake: Condvar::new(),
    });
    let mut free = slots.free.lock().unwrap_or_else(PoisonError::into_inner);
    while *free == 0 {
        free = slots
            .wake
            .wait(free)
            .unwrap_or_else(PoisonError::into_inner);
    }
    *free -= 1;
    Slot { slots }
}

pub fn lower_current_thread() {
    if let Err(error) = lower()
        && !LOGGED.swap(true, Ordering::Relaxed)
    {
        log::warn!("cannot lower the priority of background threads: {error}");
    }
}

#[cfg(windows)]
fn lower() -> std::io::Result<()> {
    crate::windows::lower_current_thread()
}

#[cfg(target_os = "linux")]
#[allow(unsafe_code)]
fn lower() -> std::io::Result<()> {
    const NICE: libc::c_int = 5;
    // SAFETY: gettid takes no arguments and only returns the id of the calling thread.
    let tid = unsafe { libc::gettid() };
    // SAFETY: getpriority only reads its integer arguments; on Linux a thread id selects one thread.
    let current = unsafe { libc::getpriority(libc::PRIO_PROCESS, tid as libc::id_t) };
    // A thread that is already at least this nice (the game started under `nice -n 10`) must stay
    // so: raising its priority again needs privileges the process does not have and would fail.
    // getpriority returns -1 on error too, but then the thread is not "nicer" and we try anyway.
    if current >= NICE {
        return Ok(());
    }
    // SAFETY: as above.
    let result = unsafe { libc::setpriority(libc::PRIO_PROCESS, tid as libc::id_t, NICE) };
    if result == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
fn lower() -> std::io::Result<()> {
    Ok(())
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
