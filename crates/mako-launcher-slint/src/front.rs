//! Brings the window to the player: after a second start, a sign-in in the browser, an update and the end of a game.

use std::sync::Arc;
use std::time::Duration;

use slint::winit_030::WinitWindowAccessor;
use slint::winit_030::winit::window::Window;
use slint::{ComponentHandle, Timer};

use crate::ui::AppWindow;

/// How long the system may take to put the window in front.
const WAIT: Duration = Duration::from_millis(300);

/// Puts the window in front of the other programs. A system may refuse that, then its button in the taskbar asks for
/// the player instead. Never call this while the player is in the game.
pub fn raise(app: &AppWindow) {
    app.window().set_minimized(false);
    let app = app.as_weak();
    // A window that was hidden for the game is only made again after this call.
    let _ = slint::spawn_local(async move {
        let Some(app) = app.upgrade() else { return };
        let Ok(window) = app.window().winit_window().await else {
            return;
        };
        window.focus_window();
        let window = Arc::downgrade(&window);
        Timer::single_shot(WAIT, move || {
            if let Some(window) = window.upgrade()
                && !in_front(&window)
            {
                ask_for_the_player(&window);
            }
        });
    });
}

/// The `HWND` of the window.
#[cfg(windows)]
pub fn handle(window: &Window) -> Option<isize> {
    use slint::winit_030::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
        _ => None,
    }
}

// winit's own answers do not help here: for Windows a window also counts as active that its program only would like to
// have in front, and winit then neither calls it without focus nor lets it blink.
#[cfg(windows)]
fn in_front(window: &Window) -> bool {
    handle(window).is_some_and(mako_sysmem::desktop::is_in_front)
}

#[cfg(windows)]
fn ask_for_the_player(window: &Window) {
    if let Some(window) = handle(window) {
        mako_sysmem::desktop::blink(window);
    }
}

#[cfg(not(windows))]
fn in_front(window: &Window) -> bool {
    window.has_focus()
}

#[cfg(not(windows))]
fn ask_for_the_player(window: &Window) {
    use slint::winit_030::winit::window::UserAttentionType;
    window.request_user_attention(Some(UserAttentionType::Informational));
}
