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

/// Where the window was at a press, in pixels. A real drag moves the window and the system's move takes the
/// release, so a moved window means the first press was a drag, not half of a double click.
type Spot = (i32, i32);

/// The window may shift this many pixels between two presses of a double click.
const SAME_SPOT: i32 = 4;

/// The first press starts a move; a second within `DOUBLE_CLICK`, with the window still where the first press found
/// it, toggles maximised and starts no move.
fn classify(last: Option<(Instant, Spot)>, now: Instant, spot: Spot) -> Press {
    match last {
        Some((last, at))
            if now.saturating_duration_since(last) < DOUBLE_CLICK
                && (at.0 - spot.0).abs() <= SAME_SPOT
                && (at.1 - spot.1).abs() <= SAME_SPOT =>
        {
            Press::ToggleMaximized
        }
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
        let position = app.window().position();
        let spot = (position.x, position.y);
        match classify(last.get(), now, spot) {
            Press::ToggleMaximized => {
                last.set(None);
                let window = app.window();
                window.set_maximized(!window.is_maximized());
            }
            Press::Move => {
                last.set(Some((now, spot)));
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
        assert_eq!(classify(None, start, (0, 0)), Press::Move);
        assert_eq!(
            classify(
                Some((start, (10, 10))),
                start + Duration::from_millis(200),
                (10, 10)
            ),
            Press::ToggleMaximized
        );
        assert_eq!(
            classify(
                Some((start, (10, 10))),
                start + Duration::from_secs(1),
                (10, 10)
            ),
            Press::Move
        );
    }

    #[test]
    fn a_press_after_a_real_drag_is_not_a_double_click() {
        let start = Instant::now();
        assert_eq!(
            classify(
                Some((start, (10, 10))),
                start + Duration::from_millis(200),
                (300, 120)
            ),
            Press::Move
        );
    }
}
