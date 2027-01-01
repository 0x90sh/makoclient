//! Asking the game to quit from outside, so that it saves the world first: the launcher's "Stop game" and, on Linux
//! and macOS, a logout or a shutdown.
#![allow(unsafe_code)]

use std::sync::atomic::{AtomicBool, Ordering};

static ASKED: AtomicBool = AtomicBool::new(false);

/// Whether this process was asked to quit since [`listen`]. On Windows the request reaches the window as a click on its
/// X, and only a program that shows its messages to [`hook`] knows better.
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

/// What tells the message of [`ask`] from a click on the X.
#[cfg(windows)]
const ASKS: usize = 0x4d41_4b4f;

/// Notes the request of [`ask`] among the messages of winit's event loop. It reads the message behind the pointer it is
/// given, so call it from `with_msg_hook` and from nowhere else.
#[cfg(windows)]
pub fn hook() -> impl FnMut(*const std::ffi::c_void) + 'static {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MSG, WM_CLOSE};
    |message: *const std::ffi::c_void| {
        // SAFETY: winit passes a pointer to the `MSG` that PeekMessageW filled, or nothing at all, and it stays valid
        // and unchanged during this call.
        let message = unsafe { message.cast::<MSG>().as_ref() };
        if message.is_some_and(|message| message.message == WM_CLOSE && message.wParam == ASKS) {
            ASKED.store(true, Ordering::Relaxed);
        }
    }
}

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
                search.asked |= PostMessageW(window, WM_CLOSE, ASKS, 0) != 0;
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

#[cfg(all(test, windows))]
mod tests {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MSG, WM_CLOSE};

    use super::*;

    #[test]
    fn a_click_on_the_x_is_no_request() {
        // SAFETY: a zeroed `MSG` is a valid message without a window.
        let mut message: MSG = unsafe { std::mem::zeroed() };
        message.message = WM_CLOSE;
        let mut read = hook();
        read(std::ptr::null());
        read((&raw const message).cast());
        assert!(!asked());
        message.wParam = ASKS;
        read((&raw const message).cast());
        assert!(asked());
    }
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
