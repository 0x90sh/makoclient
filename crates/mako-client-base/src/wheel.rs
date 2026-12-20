use std::time::Instant;

use mako_mods::config_dir;
use winit::event::MouseScrollDelta;

use crate::smooth_scroll::WheelSteps;

pub fn options_path() -> Option<std::path::PathBuf> {
    config_dir().map(|dir| dir.join("options.txt"))
}

thread_local! {
    static WHEEL: std::cell::Cell<WheelSteps> = const { std::cell::Cell::new(WheelSteps::new()) };
}

/// Whole list or hotbar steps for a wheel event; small touchpad deltas add up across events.
pub fn wheel_notches(delta: MouseScrollDelta) -> i32 {
    WHEEL.with(|wheel| {
        let mut steps = wheel.get();
        let n = steps.notches(delta, Instant::now());
        wheel.set(steps);
        n
    })
}
