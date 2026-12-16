//! Moving the frameless window by its top bar. A left press on the empty bar starts the system's own window move
//! at once (`drag_window`), as native title bars do, so Windows, X11 and Wayland all move the window smoothly. A
//! second press soon after on the same spot maximises or restores the window, as a double click on a title bar.

use std::cell::Cell;
use std::time::{Duration, Instant};

use slint::ComponentHandle;
use slint::winit_030::WinitWindowAccessor;

use crate::ui::AppWindow;

/// Two presses closer than this count as a double click.
const DOUBLE_CLICK: Duration = Duration::from_millis(450);

/// What a press on the bar does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Press {
    Move,
    ToggleMaximized,
}

/// The first press starts a move; a second within `DOUBLE_CLICK` toggles maximised and starts no move.
fn classify(last: Option<Instant>, now: Instant) -> Press {
    match last {
        Some(last) if now.saturating_duration_since(last) < DOUBLE_CLICK => Press::ToggleMaximized,
        _ => Press::Move,
    }
}

pub fn init(app: &AppWindow) {
    let window = app.as_weak();
    let last = Cell::new(None);
    app.on_title_bar_pressed(move || {
        let Some(app) = window.upgrade() else {
            return;
        };
        let now = Instant::now();
        match classify(last.get(), now) {
            Press::ToggleMaximized => {
                last.set(None);
                let window = app.window();
                window.set_maximized(!window.is_maximized());
            }
            Press::Move => {
                last.set(Some(now));
                // Not a winit window (the headless screenshot mode): nothing to move.
                let _ = app
                    .window()
                    .with_winit_window(|window| window.drag_window());
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quick_second_press_toggles_and_a_slow_one_moves() {
        let start = Instant::now();
        assert_eq!(classify(None, start), Press::Move);
        assert_eq!(
            classify(Some(start), start + Duration::from_millis(200)),
            Press::ToggleMaximized
        );
        assert_eq!(
            classify(Some(start), start + Duration::from_secs(1)),
            Press::Move
        );
    }
}
