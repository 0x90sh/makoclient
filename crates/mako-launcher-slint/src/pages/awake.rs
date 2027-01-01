//! Keeps the launcher quiet while nobody looks at it: pollers sleep while the window is hidden for the game, and
//! the animated scene stops while the window is not the one in use. `MAKO_LAUNCHER_IDLE_PAUSE=0` turns both off.

use std::sync::{Condvar, LazyLock, Mutex};
use std::time::Duration;

static HIDDEN: Mutex<bool> = Mutex::new(false);
static SHOWN: Condvar = Condvar::new();

pub fn idle_pause() -> bool {
    static ON: LazyLock<bool> =
        LazyLock::new(|| std::env::var_os("MAKO_LAUNCHER_IDLE_PAUSE").is_none_or(|v| v != "0"));
    *ON
}

pub fn set_hidden(hidden: bool) {
    if let Ok(mut state) = HIDDEN.lock() {
        *state = hidden;
    }
    SHOWN.notify_all();
}

pub fn hidden() -> bool {
    HIDDEN.lock().is_ok_and(|hidden| *hidden)
}

/// Sleeps for `poll`, then for as long as the window stays hidden.
pub fn wait(poll: Duration) {
    std::thread::sleep(poll);
    if idle_pause()
        && let Ok(hidden) = HIDDEN.lock()
    {
        drop(SHOWN.wait_while(hidden, |hidden| *hidden));
    }
}

/// Like [`wait`] for a poller that still has work while hidden: then it runs once every `slow`.
pub fn wait_at_most(poll: Duration, slow: Duration) {
    std::thread::sleep(poll);
    if idle_pause()
        && let Ok(hidden) = HIDDEN.lock()
    {
        drop(SHOWN.wait_timeout_while(hidden, slow.saturating_sub(poll), |hidden| *hidden));
    }
}
