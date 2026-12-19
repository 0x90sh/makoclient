//! Keyboard focus helpers the `.slint` side cannot do alone: the dialogs' focus trap (`FocusTrap` in
//! `ui/pressable.slint`) asks to move the focus one stop on, which only a key event sent to the window can do.

use std::time::Duration;

use slint::platform::{Key, WindowEvent};
use slint::{ComponentHandle, SharedString};

use crate::ui::{AppWindow, FocusMemory};

pub fn init(app: &AppWindow) {
    let window = app.as_weak();
    app.global::<FocusMemory>().on_move_focus(move |forward| {
        let window = window.clone();
        // Sent after the current key event is handled, so the window's own focus change runs first.
        slint::Timer::single_shot(Duration::ZERO, move || {
            if let Some(app) = window.upgrade() {
                let text: SharedString = if forward { Key::Tab } else { Key::Backtab }.into();
                app.window()
                    .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
                app.window()
                    .dispatch_event(WindowEvent::KeyReleased { text });
            }
        });
    });
}
