use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSEventType};
use objc2_core_graphics::{CGEvent, CGEventField};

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
