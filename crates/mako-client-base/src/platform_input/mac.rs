use std::sync::Once;

use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSEventType};
use objc2_core_graphics::{CGEvent, CGEventField};
use objc2_foundation::{NSActivityOptions, NSProcessInfo, NSUserDefaults, ns_string};

/// Settings of the process that have to be in place before the first window.
pub fn start() {
    static STARTED: Once = Once::new();
    STARTED.call_once(|| {
        // A held key repeats in text fields instead of opening the menu of accents.
        NSUserDefaults::standardUserDefaults()
            .setBool_forKey(false, ns_string!("ApplePressAndHoldEnabled"));
        // App Nap slows the threads and timers of a covered window, and a server would drop the player.
        let activity = NSProcessInfo::processInfo().beginActivityWithOptions_reason(
            NSActivityOptions::UserInitiatedAllowingIdleSystemSleep,
            ns_string!("The game is running"),
        );
        // It lasts as long as the object, so until the game ends.
        std::mem::forget(activity);
    });
}

/// How far the mouse itself moved for the event the app is handling now, before macOS accelerates it.
pub fn mouse_counts() -> Option<(f64, f64)> {
    let app = NSApplication::sharedApplication(MainThreadMarker::new()?);
    let event = app.currentEvent()?;
    if !matches!(
        event.r#type(),
        NSEventType::MouseMoved
            | NSEventType::LeftMouseDragged
            | NSEventType::RightMouseDragged
            | NSEventType::OtherMouseDragged
    ) {
        return None;
    }
    let event = event.CGEvent()?;
    let axis = |field| CGEvent::double_value_field(Some(&event), field);
    let counts = (
        axis(CGEventField::EventUnacceleratedPointerMovementX),
        axis(CGEventField::EventUnacceleratedPointerMovementY),
    );
    (counts != (0.0, 0.0)).then_some(counts)
}
