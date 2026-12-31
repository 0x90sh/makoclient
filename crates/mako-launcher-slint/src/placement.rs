//! Where the window opens. It never gets larger than the free part of the screen and stands completely inside it: a
//! laptop with 1920x1080 pixels at 150 % has 1280x672 left above its taskbar, less than the window would like.
//!
//! Windows says how much is free, and the window opens in the middle of that. macOS says it too, and puts new windows
//! in the middle by itself. On Linux the desktop picks the place, and Wayland also tells the window how large it may
//! be; X11 only knows the whole screen, so a panel's height stays free there.

use std::cell::RefCell;

use slint::winit_030::winit::event_loop::ActiveEventLoop;
use slint::{ComponentHandle, Weak};

use crate::ui::AppWindow;

/// A part of the desktop, in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Area {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
}

/// The free part of a screen, and how many pixels one logical pixel has there.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Screen {
    free: Area,
    scale: f64,
}

/// A window's place: its top left corner in pixels and its size in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Place {
    x: i32,
    y: i32,
    width: f64,
    height: f64,
}

/// The pixels of a length that Slint has rounded.
fn pixels(logical: f64, scale: f64) -> i32 {
    // Screens are far smaller than an i32.
    #[allow(clippy::cast_possible_truncation)]
    let pixels = (logical * scale).round() as i32;
    pixels
}

/// The start in pixels and the logical length of a window that would like to be `wanted` long, in the middle of the
/// `free` pixels from `start` on.
fn fit_one(start: i32, free: u32, scale: f64, wanted: f64) -> (i32, f64) {
    let mut length = (f64::from(free) / scale).floor().min(wanted);
    // Slint takes one logical pixel more when a length would lose part of a pixel (`round_up_logical`), and that one
    // could stick out.
    while length > 1.0 && f64::from(pixels(length, scale)) < length * scale {
        length -= 1.0;
    }
    let left = i32::try_from(free).unwrap_or(i32::MAX) - pixels(length, scale);
    (start + left / 2, length)
}

fn fit(screen: Screen, wanted: (f64, f64)) -> Place {
    let Screen { free, scale } = screen;
    let (x, width) = fit_one(free.x, free.width, scale, wanted.0);
    let (y, height) = fit_one(free.y, free.height, scale, wanted.1);
    Place {
        x,
        y,
        width,
        height,
    }
}

thread_local! {
    static WINDOW: RefCell<Weak<AppWindow>> = RefCell::default();
}

/// Call before the event loop runs.
pub fn attach(app: &AppWindow) {
    WINDOW.with_borrow_mut(|window| *window = app.as_weak());
    #[cfg(windows)]
    {
        use slint::winit_030::WinitWindowAccessor;
        let app = app.as_weak();
        let _ = slint::spawn_local(async move {
            let Some(app) = app.upgrade() else { return };
            if app.window().winit_window().await.is_ok() {
                let app = app.as_weak();
                // After the window has heard of the scale of its screen.
                slint::Timer::single_shot(std::time::Duration::ZERO, move || {
                    if let Some(app) = app.upgrade() {
                        keep_inside(&app);
                    }
                });
            }
        });
    }
}

/// The screens are known from here on, and the window does not exist yet.
pub fn before_first_window(event_loop: &ActiveEventLoop) {
    if let Some(app) = WINDOW.with_borrow(Weak::upgrade)
        && let Some(screen) = first_screen(event_loop)
    {
        place(&app, screen);
    }
}

fn place(app: &AppWindow, screen: Screen) -> Place {
    let place = fit(
        screen,
        (
            f64::from(app.get_wanted_width()),
            f64::from(app.get_wanted_height()),
        ),
    );
    // Whole numbers below the size of a screen.
    #[allow(clippy::cast_possible_truncation)]
    {
        app.set_room_width(place.width as f32);
        app.set_room_height(place.height as f32);
    }
    #[cfg(windows)]
    app.window()
        .set_position(slint::PhysicalPosition::new(place.x, place.y));
    place
}

/// The screen with the mouse pointer: the player has just started the launcher there.
#[cfg(windows)]
fn first_screen(event_loop: &ActiveEventLoop) -> Option<Screen> {
    use slint::winit_030::winit::platform::windows::MonitorHandleExtWindows;
    let free = mako_sysmem::desktop::work_area_at_pointer()?;
    let monitor = event_loop
        .available_monitors()
        .find(|monitor| monitor.hmonitor() == free.monitor)?;
    Some(Screen {
        free: area(free),
        scale: monitor.scale_factor(),
    })
}

#[cfg(windows)]
fn area(free: mako_sysmem::desktop::WorkArea) -> Area {
    Area {
        x: free.x,
        y: free.y,
        width: free.width,
        height: free.height,
    }
}

/// Windows opens a window on a screen of its choice and moves it from there. Between screens of different scale it
/// may then stand a little off, so its real place is checked once more.
#[cfg(windows)]
fn keep_inside(app: &AppWindow) {
    use slint::winit_030::WinitWindowAccessor;
    let window = app.window();
    let Some(free) = window
        .with_winit_window(crate::front::handle)
        .flatten()
        .and_then(mako_sysmem::desktop::work_area_of_window)
        .map(area)
    else {
        return;
    };
    let (at, size) = (window.position(), window.size());
    if inside(free, (at.x, at.y), (size.width, size.height)) {
        return;
    }
    let scale = f64::from(window.scale_factor());
    let place = place(app, Screen { free, scale });
    #[allow(clippy::cast_possible_truncation)]
    window.set_size(slint::LogicalSize::new(
        place.width as f32,
        place.height as f32,
    ));
}

#[cfg(any(windows, test))]
fn inside(free: Area, at: (i32, i32), size: (u32, u32)) -> bool {
    let one = |start: i32, length: u32, at: i32, size: u32| {
        at >= start && i64::from(at) + i64::from(size) <= i64::from(start) + i64::from(length)
    };
    one(free.x, free.width, at.0, size.0) && one(free.y, free.height, at.1, size.1)
}

#[cfg(target_os = "macos")]
fn first_screen(_event_loop: &ActiveEventLoop) -> Option<Screen> {
    let (width, height) = crate::macos::free_screen()?;
    // Whole points of a screen.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let free = Area {
        x: 0,
        y: 0,
        width: width as u32,
        height: height as u32,
    };
    Some(Screen { free, scale: 1.0 })
}

/// An allowance for the panel of a desktop, in logical pixels: as much as the taskbar of Windows 11 takes.
#[cfg(any(all(unix, not(target_os = "macos")), test))]
const PANEL: f64 = 48.0;

/// Wayland limits the window itself, and what winit knows of the scale there is rounded up.
#[cfg(all(unix, not(target_os = "macos")))]
fn first_screen(event_loop: &ActiveEventLoop) -> Option<Screen> {
    use slint::winit_030::winit::platform::wayland::ActiveEventLoopExtWayland;
    if event_loop.is_wayland() {
        return None;
    }
    let monitor = event_loop
        .primary_monitor()
        .or_else(|| event_loop.available_monitors().next())?;
    let size = monitor.size();
    without_panel(size.width, size.height, monitor.scale_factor())
}

#[cfg(any(all(unix, not(target_os = "macos")), test))]
fn without_panel(width: u32, height: u32, scale: f64) -> Option<Screen> {
    let height = height.checked_sub(u32::try_from(pixels(PANEL, scale)).ok()?)?;
    (width > 0 && height > 0).then_some(Screen {
        free: Area {
            x: 0,
            y: 0,
            width,
            height,
        },
        scale,
    })
}

/// Tells [`before_first_window`] about the screens. macOS has its own handler for more (`macos::select_backend`).
#[cfg(not(target_os = "macos"))]
pub fn select_backend() -> anyhow::Result<()> {
    use anyhow::Context;
    use slint::winit_030::{CustomApplicationHandler, EventResult};

    struct Handler;
    impl CustomApplicationHandler for Handler {
        fn resumed(&mut self, event_loop: &ActiveEventLoop) -> EventResult {
            before_first_window(event_loop);
            EventResult::Propagate
        }
    }
    slint::BackendSelector::new()
        .with_winit_custom_application_handler(Handler)
        .select()
        .context("connect to the desktop")
}

#[cfg(test)]
mod tests {
    use super::*;

    const WANTED: (f64, f64) = (1180.0, 780.0);

    /// The pixels Slint gives a window of this logical length: the length that loses nothing.
    fn slint_pixels(logical: f64, scale: f64) -> u32 {
        let mut length = logical;
        while f64::from(pixels(length, scale)) < logical * scale {
            length += 1.0;
        }
        u32::try_from(pixels(length, scale)).unwrap_or(0)
    }

    /// A screen in pixels, its scale and its taskbar, and the window in logical pixels that opens there.
    type Case = ((u32, u32), f64, u32, (f64, f64));

    const SCREENS: [Case; 16] = [
        // Room enough: the window has the size it wants.
        ((1920, 1080), 1.0, 48, (1180.0, 780.0)),
        ((2560, 1440), 1.25, 60, (1180.0, 780.0)),
        ((3840, 2160), 2.0, 96, (1180.0, 780.0)),
        ((3840, 2160), 2.5, 120, (1180.0, 780.0)),
        // Laptops.
        ((1920, 1080), 1.25, 60, (1180.0, 780.0)),
        ((1920, 1080), 1.5, 72, (1180.0, 672.0)),
        ((1920, 1200), 1.5, 72, (1180.0, 752.0)),
        ((1920, 1080), 1.75, 84, (1097.0, 569.0)),
        ((2880, 1800), 2.0, 96, (1180.0, 780.0)),
        ((1366, 768), 1.0, 48, (1180.0, 720.0)),
        ((1366, 768), 1.25, 60, (1092.0, 566.0)),
        ((1280, 800), 1.0, 48, (1180.0, 752.0)),
        ((1280, 720), 1.0, 48, (1180.0, 672.0)),
        // The smallest that Windows 11 still runs on, and the screen of our test machines.
        ((1024, 768), 1.0, 48, (1024.0, 720.0)),
        ((1280, 720), 1.25, 60, (1024.0, 528.0)),
        // An odd rest: one logical pixel more would stick out by one pixel.
        ((1367, 768), 1.25, 60, (1092.0, 566.0)),
    ];

    #[test]
    fn the_window_is_never_larger_than_the_free_screen() {
        for ((width, height), scale, taskbar, size) in SCREENS {
            // The taskbar at each side it can have, on a first screen and on one to the left of it.
            for (x, y, width, height) in [
                (0, 0, width, height - taskbar),
                (0, 48, width, height - taskbar),
                (-1920, 0, width, height - taskbar),
                (taskbar as i32, 0, width - taskbar, height),
            ] {
                let free = Area {
                    x,
                    y,
                    width,
                    height,
                };
                let place = fit(Screen { free, scale }, WANTED);
                let pixels = (
                    slint_pixels(place.width, scale),
                    slint_pixels(place.height, scale),
                );
                assert!(
                    inside(free, (place.x, place.y), pixels),
                    "{place:?} is {pixels:?} pixels and sticks out of {free:?} at {scale}"
                );
                // In the middle, to the pixel.
                let after = (
                    free.x + free.width as i32 - place.x - pixels.0 as i32,
                    free.y + free.height as i32 - place.y - pixels.1 as i32,
                );
                assert!((after.0 - (place.x - free.x)).abs() <= 1);
                assert!((after.1 - (place.y - free.y)).abs() <= 1);
            }
            let free = Area {
                x: 0,
                y: 0,
                width,
                height: height - taskbar,
            };
            let place = fit(Screen { free, scale }, WANTED);
            assert_eq!(
                (place.width, place.height),
                size,
                "{width}x{height} at {scale}"
            );
        }
    }

    #[test]
    fn a_window_that_hangs_out_is_noticed() {
        let free = Area {
            x: 0,
            y: 0,
            width: 1024,
            height: 720,
        };
        // Where the launcher opened on a screen of 1024x768 before.
        assert!(!inside(free, (26, 26), (1180, 780)));
        assert!(!inside(free, (-1, 0), (1024, 720)));
        assert!(!inside(free, (0, 1), (1024, 720)));
        assert!(inside(free, (0, 0), (1024, 720)));
    }

    #[test]
    fn a_panel_stays_free_where_the_desktop_does_not_name_it() {
        let free = without_panel(1366, 768, 1.0).map(|screen| screen.free);
        assert_eq!(
            free.map(|free| (free.width, free.height)),
            Some((1366, 720))
        );
        let free = without_panel(1920, 1080, 1.5).map(|screen| screen.free);
        assert_eq!(
            free.map(|free| (free.width, free.height)),
            Some((1920, 1008))
        );
        assert_eq!(without_panel(0, 0, 1.0), None);
        assert_eq!(without_panel(1024, 48, 1.0), None);
    }
}
