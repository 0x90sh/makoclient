//! Asking the game to quit from outside, so that it saves the world first: the launcher's "Stop game" and, on Linux
//! and macOS, a logout or a shutdown.
#![allow(unsafe_code)]

use std::sync::atomic::{AtomicBool, Ordering};

static ASKED: AtomicBool = AtomicBool::new(false);

/// Whether this process was asked to quit since [`listen`]. Never on Windows, where the request reaches the window as
/// a click on its X.
pub fn asked() -> bool {
    ASKED.load(Ordering::Relaxed)
}

/// From here on SIGTERM only sets [`asked`]. A second one ends the process as usual, should the game hang.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub fn listen() {
    extern "C" fn note(_: libc::c_int) {
        ASKED.store(true, Ordering::Relaxed);
    }
    // SAFETY: a zeroed `sigaction` is a valid one with no flags and an empty mask. The handler only stores to an
    // atomic, which a signal may do at any point of the program.
    unsafe {
        let mut action: libc::sigaction = std::mem::zeroed();
        action.sa_sigaction = note as extern "C" fn(libc::c_int) as libc::sighandler_t;
        action.sa_flags = libc::SA_RESTART | libc::SA_RESETHAND;
        libc::sigaction(libc::SIGTERM, &action, std::ptr::null_mut());
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub fn listen() {}

/// Asks another process to quit. False when it could not be asked. The caller must still hold the process, so that
/// the number belongs to no other one.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub fn ask(process: u32) -> bool {
    let process = libc::pid_t::try_from(process).unwrap_or(0);
    // SAFETY: the call reads no memory of ours. Zero would mean every process of our group.
    process > 0 && unsafe { libc::kill(process, libc::SIGTERM) } == 0
}

#[cfg(windows)]
pub fn ask(process: u32) -> bool {
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GW_OWNER, GWL_EXSTYLE, GetWindow, GetWindowLongW, GetWindowThreadProcessId,
        IsWindowVisible, PostMessageW, WM_CLOSE, WS_EX_TOOLWINDOW,
    };
    use windows_sys::core::BOOL;

    struct Search {
        process: u32,
        asked: bool,
    }

    /// winit also has a window of its own that nobody sees but that counts as visible. It is a tool window, and
    /// closing it would break the event loop.
    unsafe extern "system" fn each(window: HWND, search: LPARAM) -> BOOL {
        // SAFETY: `search` is the pointer given to EnumWindows below, which calls this only while it runs. The other
        // calls only answer about a window, also about one that is gone by now.
        unsafe {
            let search = &mut *(search as *mut Search);
            let mut process = 0;
            GetWindowThreadProcessId(window, &mut process);
            if process == search.process
                && IsWindowVisible(window) != 0
                && GetWindow(window, GW_OWNER).is_null()
                && GetWindowLongW(window, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW == 0
            {
                search.asked |= PostMessageW(window, WM_CLOSE, 0, 0) != 0;
            }
        }
        1
    }

    let mut search = Search {
        process,
        asked: false,
    };
    // SAFETY: `search` lives longer than the call, and nothing else uses it meanwhile.
    unsafe {
        EnumWindows(Some(each), &raw mut search as LPARAM);
    }
    search.asked
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
pub fn ask(_: u32) -> bool {
    false
}

#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    #[test]
    fn a_process_that_listens_notes_the_request_and_goes_on() {
        assert!(!asked());
        listen();
        assert!(ask(std::process::id()));
        let started = Instant::now();
        while !asked() && started.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(asked());
    }

    #[test]
    fn no_process_is_asked_with_a_number_that_cannot_be_one() {
        assert!(!ask(0));
        assert!(!ask(u32::MAX));
    }
}
