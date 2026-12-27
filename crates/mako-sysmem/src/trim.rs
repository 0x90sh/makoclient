//! Gives memory the client no longer uses back to the system.
//!
//! mimalloc returns freed pages only while threads allocate, and the thread that passes its collect
//! count does the system calls for all of them. That can be a frame thread in the middle of a
//! frame, and after a world is closed nobody allocates, so its pages stay. One thread below normal
//! priority does this work here instead, every few seconds.

use std::cell::Cell;
use std::sync::Once;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;

use crate::{background, os};

const EVERY: Duration = Duration::from_secs(4);
/// More background jobs than this between two rounds mean that chunks are loading.
const LOADING_JOBS: u32 = 400;

/// `mi_option_purge_delay`, in milliseconds. The binding has no name for it.
const PURGE_DELAY: libmimalloc_sys::mi_option_t = 15;

static JOBS: AtomicU32 = AtomicU32::new(0);
static ROUND: AtomicU32 = AtomicU32::new(0);
static SHORT: AtomicBool = AtomicBool::new(false);

thread_local! {
    static SEEN: Cell<u32> = const { Cell::new(0) };
}

/// Starts the thread that returns memory; later calls do nothing. The first background job starts
/// it too, but a call early in `main` also covers what loading the game files leaves behind.
/// `MAKO_MEM_TRIM=0` keeps it off.
pub fn start_returning_memory() {
    static START: Once = Once::new();
    START.call_once(|| {
        if std::env::var_os("MAKO_MEM_TRIM").is_some_and(|value| value == "0") {
            return;
        }
        #[cfg(target_os = "linux")]
        os::use_small_pages_on_small_machines();
        let spawned = std::thread::Builder::new()
            .name("mako-memory".into())
            .spawn(run);
        match spawned {
            Ok(_) => leave_purging_to_this_thread(),
            Err(error) => log::warn!("cannot start the memory thread: {error}"),
        }
    });
}

/// Returns freed memory to the system now, also what ended threads and the graphics driver left
/// behind. Threads that run background jobs clean up their own part at their next job.
pub fn release_freed_memory() {
    collect();
    os::release_system_heap();
    ROUND.fetch_add(1, Ordering::Relaxed);
}

/// Whether the whole machine is about to run out of memory, as of a few seconds ago. Caches that
/// only save work should shrink then.
pub fn memory_is_short() -> bool {
    SHORT.load(Ordering::Relaxed)
}

/// A worker thread's own heap can only be cleaned by that thread. It holds the most right after
/// chunks were loaded, so the first job of each worker after that cleans it.
pub(crate) fn before_job() {
    JOBS.fetch_add(1, Ordering::Relaxed);
    let round = ROUND.load(Ordering::Relaxed);
    if SEEN.replace(round) != round {
        collect();
    }
}

fn run() {
    background::lower_current_thread();
    let mut watch = Watch::default();
    loop {
        std::thread::sleep(EVERY);
        let short = os::memory_is_short();
        SHORT.store(short, Ordering::Relaxed);
        if watch.wants_release(JOBS.swap(0, Ordering::Relaxed), short) {
            release_freed_memory();
        } else {
            collect();
        }
    }
}

#[derive(Default)]
struct Watch {
    loading: bool,
    short: bool,
}

impl Watch {
    /// The full clean-up is worth it once after chunks were loaded and once when memory gets short.
    fn wants_release(&mut self, jobs: u32, short: bool) -> bool {
        let loading = jobs > LOADING_JOBS;
        let loaded = self.loading && !loading;
        let ran_short = short && !self.short;
        self.loading = loading;
        self.short = short;
        loaded || ran_short
    }
}

#[allow(unsafe_code)]
fn collect() {
    // SAFETY: `mi_collect` takes no pointers and may be called at any time from any thread.
    unsafe { libmimalloc_sys::mi_collect(true) };
}

/// Freed pages wait this long before a thread that allocates returns them itself. It is longer than
/// `EVERY`, so other threads only do it when the memory thread gets no processor time. A
/// `MIMALLOC_PURGE_DELAY` from the environment wins.
#[allow(unsafe_code)]
fn leave_purging_to_this_thread() {
    // SAFETY: the option is a valid index and its value one aligned word, which mimalloc itself
    // fills in and reads from any thread without a lock; a thread that still sees the old value
    // only returns pages earlier.
    unsafe { libmimalloc_sys::mi_option_set_default(PURGE_DELAY, 10_000) };
}

/// Less than a tenth of the RAM left, or less than 512 MiB on machines where that is more, but never
/// more than a quarter.
#[cfg(any(windows, target_os = "linux", test))]
pub(crate) fn is_short(available: u64, total: u64) -> bool {
    const ENOUGH: u64 = 512 << 20;
    available < (total / 10).max(ENOUGH.min(total / 4))
}

#[cfg(test)]
mod tests {
    use super::*;

    const GIB: u64 = 1 << 30;

    #[test]
    fn memory_is_returned_once_after_loading_and_once_when_it_gets_short() {
        let mut watch = Watch::default();
        assert!(!watch.wants_release(0, false));
        assert!(!watch.wants_release(5000, false));
        assert!(!watch.wants_release(3000, false));
        assert!(watch.wants_release(20, false));
        assert!(!watch.wants_release(20, false));
        assert!(watch.wants_release(20, true));
        assert!(!watch.wants_release(20, true));
        assert!(!watch.wants_release(20, false));
        assert!(watch.wants_release(20, true));
    }

    #[test]
    fn the_free_memory_that_counts_as_short_follows_the_machine() {
        assert!(is_short(GIB, 16 * GIB));
        assert!(!is_short(2 * GIB, 16 * GIB));
        assert!(is_short(GIB / 4, 4 * GIB));
        assert!(!is_short(GIB, 4 * GIB));
        assert!(!is_short(GIB / 3, GIB));
    }

    #[allow(unsafe_code)]
    #[test]
    fn the_purge_delay_still_has_the_number_this_file_uses() {
        // SAFETY: the option is a valid index and its value a plain number.
        let delay = unsafe { libmimalloc_sys::mi_option_get(PURGE_DELAY) };
        assert!(
            delay == 1000 || delay == 10_000,
            "option {PURGE_DELAY} is {delay}"
        );
    }

    #[test]
    fn memory_can_be_released_at_any_time() {
        let kept = vec![7u8; 1 << 20];
        drop(vec![1u8; 8 << 20]);
        release_freed_memory();
        before_job();
        assert!(kept.iter().all(|&byte| byte == 7));
    }
}
