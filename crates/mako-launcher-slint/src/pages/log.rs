//! The client log dialog, as in the web launcher: the last 16 KB of the game's output, read again every second
//! while the dialog is open. One worker thread reads the file; it checks the size and change time first and only
//! reads when they changed, and it ends as soon as the dialog closes, so a closed dialog costs nothing.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, SystemTime};

use mako_launcher_core::{client_log, crash};
use slint::{ComponentHandle, SharedString, Weak};

use crate::launcher::{self, Handle};
use crate::ui::{AppWindow, LogState, PlayState};

/// The web launcher shows the same 16 KB.
const LIMIT: u64 = 16 * 1024;
const POLL: Duration = Duration::from_secs(1);
const MISSING: &str = "No client log is available yet.";

#[derive(Default)]
struct Watch {
    open: bool,
    running: bool,
    /// Bumped by Refresh: the worker reads the file again even when it looks unchanged.
    refresh: u64,
}

#[derive(Default)]
struct Shared {
    watch: Mutex<Watch>,
    wake: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Watch> {
        self.watch
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// Wires the dialog. Call once, on the main thread, before the event loop starts.
pub fn attach(app: &AppWindow, launcher: Handle) {
    let path = launcher::lock(&launcher)
        .map(|launcher| launcher.log_path())
        .ok();
    let shared = Arc::new(Shared::default());

    app.global::<PlayState>().on_view_log({
        let window = app.as_weak();
        let shared = shared.clone();
        let path = path.clone();
        move || {
            if let Some(app) = window.upgrade() {
                let state = app.global::<LogState>();
                state.set_status(SharedString::new());
                state.set_open(true);
            }
            open(&shared, path.clone(), window.clone());
        }
    });

    let state = app.global::<LogState>();
    state.on_close({
        let window = app.as_weak();
        let shared = shared.clone();
        move || {
            if let Some(app) = window.upgrade() {
                app.global::<LogState>().set_open(false);
            }
            let mut watch = shared.lock();
            watch.open = false;
            shared.wake.notify_all();
        }
    });
    state.on_refresh({
        let shared = shared.clone();
        move || {
            let mut watch = shared.lock();
            watch.refresh += 1;
            shared.wake.notify_all();
        }
    });
    state.on_copied({
        let window = app.as_weak();
        move || {
            if let Some(app) = window.upgrade() {
                app.global::<LogState>()
                    .set_status("Copied the log to the clipboard.".into());
            }
        }
    });
    state.on_open_folder({
        let window = app.as_weak();
        move || {
            let folder = path
                .as_deref()
                .and_then(Path::parent)
                .map(Path::to_path_buf);
            let window = window.clone();
            std::thread::spawn(move || {
                let opened = folder
                    .as_deref()
                    .map_or(Err(std::io::ErrorKind::NotFound.into()), crash::open_folder);
                if opened.is_err() {
                    let _ = window.upgrade_in_event_loop(|app| {
                        app.global::<LogState>()
                            .set_status("The log folder could not be opened.".into());
                    });
                }
            });
        }
    });
}

/// Marks the dialog open and starts the worker unless one still runs.
fn open(shared: &Arc<Shared>, path: Option<PathBuf>, window: Weak<AppWindow>) {
    let mut watch = shared.lock();
    watch.open = true;
    watch.refresh += 1;
    shared.wake.notify_all();
    if watch.running {
        return;
    }
    watch.running = true;
    drop(watch);
    let shared = shared.clone();
    std::thread::spawn(move || follow(&shared, path.as_deref(), &window));
}

fn follow(shared: &Shared, path: Option<&Path>, window: &Weak<AppWindow>) {
    let mut last: Option<Option<(u64, SystemTime)>> = None;
    let mut refreshed = 0;
    let mut watch = shared.lock();
    while watch.open {
        let forced = watch.refresh != refreshed;
        refreshed = watch.refresh;
        drop(watch);

        let stamp = path.and_then(client_log::stamp);
        if forced || last != Some(stamp) {
            last = Some(stamp);
            let text = read(path);
            let _ = window.upgrade_in_event_loop(move |app| {
                app.global::<LogState>().set_text(text.into());
            });
        }

        watch = shared.lock();
        if watch.open && watch.refresh == refreshed {
            watch = shared
                .wake
                .wait_timeout(watch, POLL)
                .map_or_else(|poisoned| poisoned.into_inner().0, |(guard, _)| guard);
        }
    }
    watch.running = false;
}

fn read(path: Option<&Path>) -> String {
    match path.map(|path| client_log::tail(path, LIMIT)) {
        Some(Ok(text)) => text,
        _ => MISSING.to_owned(),
    }
}

/// Opens the dialog with a fixed log for the screenshot mode.
pub fn fixture(app: &AppWindow) {
    let lines = [
        "[12:00:01] Mako Client 0.2.0 starting",
        "[12:00:01] GPU: AMD Radeon 780M (radv), Vulkan 1.3",
        "[12:00:02] Loaded 17 mods from the mod folder",
        "[12:00:02] Theme: Ocean",
        "[12:00:02] Window 1920x1080, vsync off, FPS cap 240",
        "[12:00:03] Signed in as Player",
        "[12:00:03] Resource pack: default",
        "[12:00:04] Title screen ready in 1.1 s",
        "[12:00:09] Connecting to play.example.net:25565",
        "[12:00:10] Joined the server, view distance 12",
        "[12:00:10] Chunk meshes: 1,936 built in 412 ms",
        "[12:00:40] FPS 612 (1% low 388)",
    ];
    let state = app.global::<LogState>();
    state.set_text(lines.join("\n").into());
    state.set_open(true);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_log_says_so() {
        assert_eq!(read(None), MISSING);
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(read(Some(&dir.path().join("client.log"))), MISSING);
        std::fs::write(dir.path().join("client.log"), "ready\n").unwrap();
        assert_eq!(read(Some(&dir.path().join("client.log"))), "ready\n");
    }

    #[test]
    fn the_worker_ends_when_the_dialog_closes() {
        let shared = Arc::new(Shared::default());
        shared.lock().open = true;
        shared.lock().running = true;
        let worker = {
            let shared = shared.clone();
            std::thread::spawn(move || follow(&shared, None, &Weak::default()))
        };
        {
            let mut watch = shared.lock();
            watch.open = false;
            shared.wake.notify_all();
        }
        worker.join().unwrap();
        assert!(!shared.lock().running);
    }
}
