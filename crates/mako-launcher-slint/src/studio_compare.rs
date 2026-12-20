//! The Theme Studio's Before / After compare (`ui/studio_compare.slint`).
//!
//! The preview draws from single globals (`Theme`, `ThemeArt`, `ThemeParts`, `ThemeParticles`), so the saved
//! look cannot be on screen beside the draft. "Before" is a picture instead: the saved theme (or the default look
//! for a new one) is put on the window, a snapshot of the window is taken, the preview's rectangle is cut out
//! and the draft look is put back, all in one turn of the event loop, so no frame ever shows the Before look.
//! A snapshot is taken only when it matters (compare turned on, the preview's page or size changed, a theme
//! opened or saved), once things have settled for a moment, never per frame.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Duration;

use slint::{ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer, Timer, TimerMode, Weak};

use crate::theme_art::{self, Loaded, PictureCache};
use crate::ui::{AppWindow, StudioCompare};

/// A burst of triggers (a window being resized, a page switch that builds the preview) takes one snapshot.
const SETTLE: Duration = Duration::from_millis(90);

/// Pictures of the Before themes, apart from the preview's cache, so loading one never costs the draft its
/// decoded pictures.
static CACHE: LazyLock<PictureCache> = LazyLock::new(PictureCache::default);

/// What "Before" shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BeforeSource {
    /// The default look: a new theme has no saved version.
    Default,
    /// The saved theme file.
    File(PathBuf),
}

/// The Before of a theme whose saved file is `saved` (`None` for a theme that was never saved): that file when it
/// exists, else the default look.
pub fn before_source(saved: Option<&Path>) -> BeforeSource {
    match saved {
        Some(path) if path.is_file() => BeforeSource::File(path.to_path_buf()),
        _ => BeforeSource::Default,
    }
}

/// A rectangle of the window in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Crop {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// The preview's logical rectangle `(x, y, width, height)` as pixels of a window picture that is `window`
/// pixels in size, at the display scale `scale`. Rounded outward, cut to the window; `None` when nothing is left.
pub fn crop_rect(window: (u32, u32), scale: f32, rect: (f32, f32, f32, f32)) -> Option<Crop> {
    let (x, y, width, height) = rect;
    if ![x, y, width, height, scale].iter().all(|v| v.is_finite()) || scale <= 0.0 {
        return None;
    }
    let edge = |value: f32, limit: u32, up: bool| {
        let pixels = value * scale;
        let pixels = if up { pixels.ceil() } else { pixels.floor() };
        // Clamped to the window first, so the cast cannot overflow.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let pixels = pixels.clamp(0.0, limit as f32) as u32;
        pixels
    };
    let (left, top) = (edge(x, window.0, false), edge(y, window.1, false));
    let (right, bottom) = (
        edge(x + width, window.0, true),
        edge(y + height, window.1, true),
    );
    (right > left && bottom > top).then_some(Crop {
        x: left,
        y: top,
        width: right - left,
        height: bottom - top,
    })
}

/// The part of `pixels` inside `crop` (which must lie inside the picture; `crop_rect` makes sure).
pub fn cut(pixels: &SharedPixelBuffer<Rgba8Pixel>, crop: Crop) -> SharedPixelBuffer<Rgba8Pixel> {
    let mut out = SharedPixelBuffer::<Rgba8Pixel>::new(crop.width, crop.height);
    let stride = pixels.width() as usize;
    let rows = pixels.as_slice().chunks_exact(stride.max(1));
    let width = crop.width as usize;
    for (target, row) in out
        .make_mut_slice()
        .chunks_exact_mut(width.max(1))
        .zip(rows.skip(crop.y as usize))
    {
        let from = crop.x as usize;
        target.copy_from_slice(&row[from..from + width]);
    }
    out
}

struct State {
    /// What Before shows now, and the theme loaded for it (`None` is the default look).
    source: BeforeSource,
    loaded: Option<(BeforeSource, Option<Loaded>)>,
    /// The source a worker thread is loading.
    loading: Option<BeforeSource>,
    /// The preview's rectangle as the overlay last reported it.
    rect: Option<(f32, f32, f32, f32)>,
    timer: Timer,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State {
        source: BeforeSource::Default,
        loaded: None,
        loading: None,
        rect: None,
        timer: Timer::default(),
    });
}

/// Connects the overlay's "take a new picture" call. Main thread, once.
pub fn init(app: &AppWindow) {
    let window = app.as_weak();
    app.global::<StudioCompare>()
        .on_capture(move |x, y, width, height| {
            STATE.with(|state| state.borrow_mut().rect = Some((x, y, width, height)));
            schedule(&window);
        });
}

/// Before is now this source (a theme was opened or saved, or the draft was discarded). Any thread.
pub fn set_source(window: &Weak<AppWindow>, source: BeforeSource) {
    let _ = window.upgrade_in_event_loop(move |app| {
        STATE.with(|state| state.borrow_mut().source = source);
        schedule(&app.as_weak());
    });
}

/// Takes a new Before picture once things have settled. Does nothing while compare is off.
fn schedule(window: &Weak<AppWindow>) {
    let window = window.clone();
    STATE.with(|state| {
        state
            .borrow()
            .timer
            .start(TimerMode::SingleShot, SETTLE, move || {
                if let Some(app) = window.upgrade() {
                    capture(&app);
                }
            });
    });
}

/// The Before theme, if it is ready: `Some(None)` is the default look. Otherwise starts loading it on a thread
/// and asks to be called again when it is there.
fn before_ready(app: &AppWindow) -> Option<Option<Loaded>> {
    let wanted = STATE.with(|state| {
        let state = state.borrow();
        if let Some((source, loaded)) = &state.loaded
            && *source == state.source
        {
            return Ok(loaded.clone());
        }
        Err(state.source.clone())
    });
    let source = match wanted {
        Ok(loaded) => return Some(loaded),
        Err(source) => source,
    };
    let BeforeSource::File(path) = &source else {
        STATE.with(|state| state.borrow_mut().loaded = Some((source.clone(), None)));
        return Some(None);
    };
    let already = STATE.with(|state| {
        let mut state = state.borrow_mut();
        let already = state.loading.as_ref() == Some(&source);
        state.loading = Some(source.clone());
        already
    });
    if !already {
        let (path, window) = (path.clone(), app.as_weak());
        let wanted = source;
        std::thread::spawn(move || {
            let mut loaded = theme_art::load(&path, &CACHE);
            if let Some(loaded) = loaded.as_mut() {
                // Sounds are not part of the picture.
                loaded.sounds = None;
            }
            let _ = window.upgrade_in_event_loop(move |app| {
                STATE.with(|state| {
                    let mut state = state.borrow_mut();
                    if state.loading.as_ref() == Some(&wanted) {
                        state.loading = None;
                    }
                    state.loaded = Some((wanted, loaded));
                });
                schedule(&app.as_weak());
            });
        });
    }
    None
}

fn capture(app: &AppWindow) {
    let global = app.global::<StudioCompare>();
    if !global.get_on() {
        return;
    }
    let Some(rect) = STATE.with(|state| state.borrow().rect) else {
        return;
    };
    let window = app.window();
    let size = window.size();
    let Some(crop) = crop_rect((size.width, size.height), window.scale_factor(), rect) else {
        return;
    };
    let Some(before) = before_ready(app) else {
        return;
    };
    let before = before.unwrap_or_default();
    global.set_capturing(true);
    let shot = theme_art::with_shown(app, &before, || window.take_snapshot());
    global.set_capturing(false);
    match shot {
        Ok(pixels) => global.set_before(Image::from_rgba8(cut(&pixels, crop))),
        Err(error) => log::warn!("The Before picture could not be taken: {error}"),
    }
}

/// The screenshot mode has no event loop: turn compare on, let the overlay report its rectangle and take the
/// picture at once (the default look is Before, so nothing is loaded on a thread).
pub fn capture_for_screenshot(app: &AppWindow) {
    app.global::<StudioCompare>().set_on(true);
    slint::platform::update_timers_and_animations();
    capture(app);
    slint::platform::update_timers_and_animations();
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn before_is_the_saved_file_or_the_default_look() {
        let dir = std::env::temp_dir().join(format!("mako-compare-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let saved = dir.join("a.makotheme");
        std::fs::write(&saved, b"x").unwrap();
        assert_eq!(before_source(Some(&saved)), BeforeSource::File(saved));
        // A new theme, or a saved file that is gone: the default look.
        assert_eq!(before_source(None), BeforeSource::Default);
        assert_eq!(
            before_source(Some(&dir.join("gone.makotheme"))),
            BeforeSource::Default
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_crop_follows_the_scale_and_stays_in_the_window() {
        let window = (1700, 960);
        assert_eq!(
            crop_rect(window, 1.0, (500.0, 100.0, 1000.0, 700.0)),
            Some(Crop {
                x: 500,
                y: 100,
                width: 1000,
                height: 700
            })
        );
        // At 150 % the picture has 1.5 pixels per logical pixel, and the edges round outward.
        assert_eq!(
            crop_rect((2550, 1440), 1.5, (100.5, 10.0, 200.0, 100.0)),
            Some(Crop {
                x: 150,
                y: 15,
                width: 301,
                height: 150
            })
        );
        // Past the window's edge: cut off.
        assert_eq!(
            crop_rect(window, 1.0, (1600.0, 900.0, 300.0, 300.0)),
            Some(Crop {
                x: 1600,
                y: 900,
                width: 100,
                height: 60
            })
        );
        // Nothing of it in the window, empty or nonsense.
        assert_eq!(crop_rect(window, 1.0, (1800.0, 0.0, 100.0, 100.0)), None);
        assert_eq!(crop_rect(window, 1.0, (10.0, 10.0, 0.0, 50.0)), None);
        assert_eq!(crop_rect(window, 1.0, (f32::NAN, 0.0, 5.0, 5.0)), None);
        assert_eq!(crop_rect(window, 0.0, (0.0, 0.0, 5.0, 5.0)), None);
    }

    #[test]
    fn cut_copies_the_rectangle() {
        let mut pixels = SharedPixelBuffer::<Rgba8Pixel>::new(4, 3);
        for (index, pixel) in pixels.make_mut_slice().iter_mut().enumerate() {
            *pixel = Rgba8Pixel::new(index as u8, 0, 0, 255);
        }
        let part = cut(
            &pixels,
            Crop {
                x: 1,
                y: 1,
                width: 2,
                height: 2,
            },
        );
        let reds: Vec<u8> = part.as_slice().iter().map(|pixel| pixel.r).collect();
        assert_eq!(reds, [5, 6, 9, 10]);
    }
}
