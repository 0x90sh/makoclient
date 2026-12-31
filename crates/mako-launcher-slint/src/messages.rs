//! The short messages at the top of the window. There is one place for them, so a message also reaches the player who
//! has left the page it came from, and a newer one takes the place of the last.

use std::cell::Cell;
use std::time::Duration;

use slint::{ComponentHandle, Weak};

use crate::ui::{AppWindow, Messages};

pub const TIME: Duration = Duration::from_millis(3500);
/// Errors are longer to read.
pub const ERROR_TIME: Duration = Duration::from_millis(6000);
/// Messages that nobody waits for, like one about an update.
pub const NOTICE_TIME: Duration = Duration::from_secs(8);

thread_local! {
    static NEWEST: Cell<u64> = const { Cell::new(0) };
}

/// Shows `text` for `time`. Main thread only.
pub fn show(app: &AppWindow, text: &str, time: Duration) {
    let number = NEWEST.get() + 1;
    NEWEST.set(number);
    app.global::<Messages>().set_toast(text.into());
    let window = app.as_weak();
    slint::Timer::single_shot(time, move || {
        if NEWEST.get() == number
            && let Some(app) = window.upgrade()
        {
            app.global::<Messages>().set_toast("".into());
        }
    });
}

/// [`show`] from any thread.
pub fn post(window: &Weak<AppWindow>, text: &str, time: Duration) {
    let text = text.to_owned();
    let _ = window.upgrade_in_event_loop(move |app| show(&app, &text, time));
}
