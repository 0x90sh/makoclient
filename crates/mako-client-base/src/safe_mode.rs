use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::game_options::GameOptions;
use crate::mods::Mods;

const SAFE_OPTIONS_FILE: &str = "options-safe-mode.txt";

static ACTIVE: AtomicBool = AtomicBool::new(false);
/// This run has written its options, so the file beside the real one is not from an earlier one.
static SAVED: AtomicBool = AtomicBool::new(false);

pub const NOTICE: [&str; 7] = [
    "Safe mode",
    "Mako crashed twice in a row.",
    "All mods are turned off.",
    "Graphics are back to default.",
    "Nothing was deleted.",
    "To turn them back on, open Mako",
    "Launcher and press Turn them back on.",
];

pub fn enter() {
    ACTIVE.store(true, Ordering::Relaxed);
}

pub fn active() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

pub fn options_save_path(path: Option<PathBuf>) -> Option<PathBuf> {
    if active() {
        SAVED.store(true, Ordering::Relaxed);
    }
    redirect(active(), path)
}

/// The file with the options as this run plays them: none in safe mode until it saves some.
pub fn options_load_path(path: Option<PathBuf>) -> Option<PathBuf> {
    let ours = !active() || SAVED.load(Ordering::Relaxed);
    ours.then(|| redirect(active(), path)).flatten()
}

/// The options a 1.21.11 game starts with. Each game reads them anew, so in safe mode the default
/// graphics stand in only until this run has saved options.
pub fn modern_options(path: Option<PathBuf>) -> GameOptions {
    let saved = options_load_path(path.clone());
    let mut options = GameOptions::load_modern(saved.or(path).as_deref());
    if active() && !SAVED.load(Ordering::Relaxed) {
        options.reset_graphics();
    }
    options
}

/// The player's mods, or none in safe mode.
pub fn mods(path: Option<PathBuf>) -> Mods {
    if active() {
        Mods::paused()
    } else {
        Mods::load(path)
    }
}

fn redirect(safe: bool, path: Option<PathBuf>) -> Option<PathBuf> {
    match path {
        Some(path) if safe => Some(path.with_file_name(SAFE_OPTIONS_FILE)),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_mode_saves_options_beside_the_real_file() {
        let real = PathBuf::from("config").join("options.txt");
        assert_eq!(redirect(false, Some(real.clone())), Some(real.clone()));
        assert_eq!(
            redirect(true, Some(real)),
            Some(PathBuf::from("config").join(SAFE_OPTIONS_FILE))
        );
        assert_eq!(redirect(true, None), None);
    }
}
