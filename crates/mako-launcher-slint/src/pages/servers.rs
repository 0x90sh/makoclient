//! The Servers page: the saved server list of the game (`servers.json`), add, edit, remove, join and the ping.
//!
//! The list and the ping come from `mako_launcher_core::servers`, the same functions the Tauri launcher calls. The
//! Slint event loop never waits for a file or a network answer: loading, saving and pinging run on worker threads
//! and send their result back with `upgrade_in_event_loop`. A ping has a 3 second timeout in the core function and
//! at most `PING_WORKERS` run at once.

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Result, bail};
use mako_launcher_core::process;
use mako_launcher_core::servers::{self, Saved};
use slint::{
    ComponentHandle, Image, Model, ModelRc, Rgba8Pixel, SharedPixelBuffer, SharedString, VecModel,
    Weak,
};

use super::play;
use crate::launcher::{self, Handle};
use crate::ui::{AppWindow, Reach, ServerRow, ServersState};

pub const NAME: &str = "servers";

const PING_WORKERS: usize = 8;
const LOCK_POLL: Duration = Duration::from_secs(1);
const TOAST_TIME: Duration = Duration::from_millis(3500);
const MAX_NAME: usize = 32;
const MAX_ADDRESS: usize = 128;
const MAX_ICON_SIDE: u32 = 256;
const ICON_PREFIX: &str = "data:image/png;base64,";
const LOCKED_TEXT: &str = "Close the game first, or change servers in its Multiplayer screen.";

pub fn init(_app: &AppWindow) {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Status {
    Checking,
    Online(Option<i32>),
    Offline,
}

/// What the row under a server shows next to its dot, as `reachText` in the web launcher.
fn meta(status: Status) -> (Reach, String) {
    match status {
        Status::Checking => (Reach::Checking, "Checking…".into()),
        Status::Offline => (Reach::Offline, "Offline".into()),
        Status::Online(None) => (Reach::Online, "Online".into()),
        Status::Online(Some(online)) => (Reach::Online, format!("{} online", thousands(online))),
    }
}

/// `toLocaleString("en-US")` for a player count.
fn thousands(number: i32) -> String {
    let digits = number.unsigned_abs().to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3 + 1);
    if number < 0 {
        out.push('-');
    }
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// The form checks of `serverFormError` in the web launcher, with the same words.
fn form_error(name: &str, address: &str) -> Option<&'static str> {
    let name = name.trim();
    let address = address.trim();
    if name.is_empty() {
        Some("Give the server a name.")
    } else if name.chars().count() > MAX_NAME {
        Some("Keep the server name to 32 characters.")
    } else if address.is_empty() {
        Some("Type the server address.")
    } else if address.len() > MAX_ADDRESS || !servers::valid_address(address) {
        Some("That server address is not valid.")
    } else {
        None
    }
}

fn base64_value(byte: u8) -> Option<u32> {
    match byte {
        b'A'..=b'Z' => Some(u32::from(byte - b'A')),
        b'a'..=b'z' => Some(u32::from(byte - b'a') + 26),
        b'0'..=b'9' => Some(u32::from(byte - b'0') + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let text = text.trim_end_matches('=').as_bytes();
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let mut bits = 0u32;
    let mut count = 0u32;
    for &byte in text {
        bits = (bits << 6) | base64_value(byte)?;
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push(u8::try_from((bits >> count) & 0xff).ok()?);
        }
    }
    Some(out)
}

/// Decodes the icon the game saved (`data:image/png;base64,…`, already length and charset checked by the core
/// `load`) to RGBA pixels. A broken or oversized picture is dropped: the row shows the server symbol instead.
fn decode_icon(icon: &str) -> Option<SharedPixelBuffer<Rgba8Pixel>> {
    let bytes = base64_decode(icon.strip_prefix(ICON_PREFIX)?)?;
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let (width, height) = {
        let info = reader.info();
        (info.width, info.height)
    };
    if width == 0 || height == 0 || width > MAX_ICON_SIDE || height > MAX_ICON_SIDE {
        return None;
    }
    let mut data = vec![0; reader.output_buffer_size()?];
    let frame = reader.next_frame(&mut data).ok()?;
    let data = data.get(..frame.buffer_size())?;
    let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(width, height);
    let pixels = buffer.make_mut_slice();
    match frame.color_type {
        png::ColorType::Rgba => {
            for (pixel, rgba) in pixels.iter_mut().zip(data.as_chunks::<4>().0) {
                *pixel = Rgba8Pixel::new(rgba[0], rgba[1], rgba[2], rgba[3]);
            }
        }
        png::ColorType::Rgb => {
            for (pixel, rgb) in pixels.iter_mut().zip(data.as_chunks::<3>().0) {
                *pixel = Rgba8Pixel::new(rgb[0], rgb[1], rgb[2], 255);
            }
        }
        png::ColorType::GrayscaleAlpha => {
            for (pixel, ga) in pixels.iter_mut().zip(data.as_chunks::<2>().0) {
                *pixel = Rgba8Pixel::new(ga[0], ga[0], ga[0], ga[1]);
            }
        }
        png::ColorType::Grayscale => {
            for (pixel, g) in pixels.iter_mut().zip(data) {
                *pixel = Rgba8Pixel::new(*g, *g, *g, 255);
            }
        }
        png::ColorType::Indexed => return None,
    }
    Some(buffer)
}

/// One saved server as the worker threads keep it. Slint images are not `Send`, so the decoded pixels stay in a
/// shared buffer until the main thread makes the row.
#[derive(Clone)]
struct Entry {
    name: String,
    address: String,
    icon: Option<SharedPixelBuffer<Rgba8Pixel>>,
    status: Status,
}

impl Entry {
    fn new(saved: Saved) -> Self {
        Self {
            icon: saved.icon.as_deref().and_then(decode_icon),
            name: if saved.name.is_empty() {
                saved.address.clone()
            } else {
                saved.name
            },
            address: saved.address,
            status: Status::Checking,
        }
    }

    fn row(&self) -> ServerRow {
        let (reach, text) = meta(self.status);
        ServerRow {
            name: self.name.as_str().into(),
            address: self.address.as_str().into(),
            has_icon: self.icon.is_some(),
            icon: self.icon.clone().map(Image::from_rgba8).unwrap_or_default(),
            reach,
            meta: text.into(),
        }
    }
}

struct Controller {
    launcher: Handle,
    window: Weak<AppWindow>,
    entries: Mutex<Vec<Entry>>,
    /// Bumped on every list change; pings of an older list stop and are ignored.
    generation: AtomicU64,
    /// The index and address of the server the form edits, `None` for a new one.
    editing: Mutex<Option<(usize, String)>>,
    removing: Mutex<Option<(usize, String)>>,
    saving: AtomicBool,
    locked: AtomicBool,
    toasts: Arc<AtomicU64>,
}

/// Connects the page to the launcher state. Call once, on the main thread, before the event loop starts.
pub fn attach(app: &AppWindow, launcher: Handle) {
    let controller = Arc::new(Controller {
        launcher,
        window: app.as_weak(),
        entries: Mutex::new(Vec::new()),
        generation: AtomicU64::new(0),
        editing: Mutex::new(None),
        removing: Mutex::new(None),
        saving: AtomicBool::new(false),
        locked: AtomicBool::new(false),
        toasts: Arc::new(AtomicU64::new(0)),
    });
    let state = app.global::<ServersState>();
    state.on_reload({
        let controller = controller.clone();
        move || controller.reload()
    });
    state.on_add({
        let controller = controller.clone();
        move || controller.open_form(None)
    });
    state.on_edit({
        let controller = controller.clone();
        move |index| controller.open_form(usize::try_from(index).ok())
    });
    state.on_remove({
        let controller = controller.clone();
        move |index| controller.open_remove(usize::try_from(index).unwrap_or(usize::MAX))
    });
    state.on_join({
        let controller = controller.clone();
        move |index| controller.join(usize::try_from(index).unwrap_or(usize::MAX))
    });
    state.on_launch({
        let controller = controller.clone();
        move || controller.start(process::Start::Multiplayer)
    });
    state.on_save({
        let controller = controller.clone();
        move || controller.save()
    });
    state.on_cancel_form({
        let controller = controller.clone();
        move || controller.close_form()
    });
    state.on_confirm_remove({
        let controller = controller.clone();
        move || controller.confirm_remove()
    });
    state.on_cancel_remove({
        let controller = controller.clone();
        move || controller.close_remove()
    });
    controller.watch_lock();
}

impl Controller {
    /// Follows whether the game runs or starts, which locks the list (the game owns the file then).
    fn watch_lock(self: &Arc<Self>) {
        let controller = self.clone();
        std::thread::spawn(move || {
            loop {
                let busy =
                    launcher::lock(&controller.launcher).is_ok_and(|mut launcher| launcher.busy());
                if controller.locked.swap(busy, Ordering::Relaxed) != busy {
                    let _ = controller.window.upgrade_in_event_loop(move |app| {
                        app.global::<ServersState>().set_locked(busy);
                    });
                }
                std::thread::sleep(LOCK_POLL);
            }
        });
    }

    fn toast(&self, text: &str) {
        let seq = self.toasts.fetch_add(1, Ordering::Relaxed) + 1;
        let current = self.toasts.clone();
        let text = SharedString::from(text);
        let _ = self.window.upgrade_in_event_loop(move |app| {
            app.global::<ServersState>().set_toast(text);
            let window = app.as_weak();
            slint::Timer::single_shot(TOAST_TIME, move || {
                if current.load(Ordering::Relaxed) == seq
                    && let Some(app) = window.upgrade()
                {
                    app.global::<ServersState>().set_toast(SharedString::new());
                }
            });
        });
    }

    /// Reads the list from the game's folder and pings it. Called each time the page opens.
    fn reload(self: &Arc<Self>) {
        let controller = self.clone();
        std::thread::spawn(move || {
            let saved = servers::load(servers::game_config_dir().as_deref());
            controller.show(saved);
        });
    }

    /// Replaces the list, shows it with "Checking…" and starts pinging it.
    fn show(self: &Arc<Self>, saved: Vec<Saved>) {
        let list: Vec<Entry> = saved.into_iter().map(Entry::new).collect();
        let generation = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        let addresses: Arc<Vec<String>> =
            Arc::new(list.iter().map(|entry| entry.address.clone()).collect());
        if let Ok(mut entries) = self.entries.lock() {
            entries.clone_from(&list);
        }
        let _ = self.window.upgrade_in_event_loop(move |app| {
            let rows: Vec<ServerRow> = list.iter().map(Entry::row).collect();
            app.global::<ServersState>()
                .set_rows(ModelRc::new(VecModel::from(rows)));
        });
        self.ping(generation, addresses);
    }

    fn ping(self: &Arc<Self>, generation: u64, addresses: Arc<Vec<String>>) {
        let next = Arc::new(AtomicUsize::new(0));
        for _ in 0..PING_WORKERS.min(addresses.len()) {
            let controller = self.clone();
            let addresses = addresses.clone();
            let next = next.clone();
            std::thread::spawn(move || {
                loop {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    let Some(address) = addresses.get(index) else {
                        break;
                    };
                    if controller.generation.load(Ordering::SeqCst) != generation {
                        break;
                    }
                    let status = match servers::ping(address) {
                        Ok(reach) => Status::Online(reach.online),
                        Err(_) => Status::Offline,
                    };
                    controller.set_status(generation, index, address, status);
                }
            });
        }
    }

    fn set_status(&self, generation: u64, index: usize, address: &str, status: Status) {
        if self.generation.load(Ordering::SeqCst) != generation {
            return;
        }
        if let Ok(mut entries) = self.entries.lock() {
            match entries.get_mut(index) {
                Some(entry) if entry.address == address => entry.status = status,
                _ => return,
            }
        }
        let address = SharedString::from(address);
        let (reach, text) = meta(status);
        let _ = self.window.upgrade_in_event_loop(move |app| {
            let rows = app.global::<ServersState>().get_rows();
            if let Some(mut row) = rows.row_data(index)
                && row.address == address
            {
                row.reach = reach;
                row.meta = text.into();
                rows.set_row_data(index, row);
            }
        });
    }

    fn is_locked(&self) -> bool {
        self.locked.load(Ordering::Relaxed)
    }

    fn entry(&self, index: usize) -> Option<Entry> {
        self.entries
            .lock()
            .ok()
            .and_then(|entries| entries.get(index).cloned())
    }

    /// Opens the form for a new server (`None`) or for the one at `index`.
    fn open_form(self: &Arc<Self>, index: Option<usize>) {
        if self.is_locked() {
            self.toast(LOCKED_TEXT);
            return;
        }
        let current = index.and_then(|index| self.entry(index).map(|entry| (index, entry)));
        if index.is_some() && current.is_none() {
            return;
        }
        let (title, name, address) = match &current {
            Some((_, entry)) => ("Edit server", entry.name.as_str(), entry.address.as_str()),
            None => ("Add server", "", ""),
        };
        if let Ok(mut editing) = self.editing.lock() {
            *editing = current
                .as_ref()
                .map(|(index, entry)| (*index, entry.address.clone()));
        }
        if let Some(app) = self.window.upgrade() {
            let state = app.global::<ServersState>();
            state.set_form_title(title.into());
            state.set_form_name(name.into());
            state.set_form_address(address.into());
            state.set_form_error(SharedString::new());
            state.set_form_busy(false);
            state.set_form_open(true);
        }
    }

    fn close_form(&self) {
        if let Some(app) = self.window.upgrade() {
            app.global::<ServersState>().set_form_open(false);
        }
    }

    fn form_failed(&self, message: &str) {
        let message = SharedString::from(message);
        let _ = self.window.upgrade_in_event_loop(move |app| {
            let state = app.global::<ServersState>();
            state.set_form_error(message);
            state.set_form_busy(false);
        });
    }

    fn save(self: &Arc<Self>) {
        let Some(app) = self.window.upgrade() else {
            return;
        };
        let state = app.global::<ServersState>();
        let name = state.get_form_name().to_string();
        let address = state.get_form_address().to_string();
        if let Some(problem) = form_error(&name, &address) {
            state.set_form_error(problem.into());
            return;
        }
        if self.saving.swap(true, Ordering::SeqCst) {
            return;
        }
        state.set_form_error(SharedString::new());
        state.set_form_busy(true);
        let editing = self.editing.lock().ok().and_then(|editing| editing.clone());
        let controller = self.clone();
        std::thread::spawn(move || {
            let result = controller.change(|dir| match &editing {
                Some((index, current)) => servers::edit(dir, *index, current, &name, &address),
                None => servers::add(dir, &name, &address),
            });
            controller.saving.store(false, Ordering::SeqCst);
            match result {
                Ok(saved) => {
                    let _ = controller.window.upgrade_in_event_loop(|app| {
                        let state = app.global::<ServersState>();
                        state.set_form_busy(false);
                        state.set_form_open(false);
                    });
                    controller.show(saved);
                    controller.toast(if editing.is_some() {
                        "Server saved."
                    } else {
                        "Server added."
                    });
                }
                Err(error) => controller.form_failed(&format!("{error:#}")),
            }
        });
    }

    fn open_remove(self: &Arc<Self>, index: usize) {
        if self.is_locked() {
            self.toast(LOCKED_TEXT);
            return;
        }
        let Some(entry) = self.entry(index) else {
            return;
        };
        if let Ok(mut removing) = self.removing.lock() {
            *removing = Some((index, entry.address.clone()));
        }
        if let Some(app) = self.window.upgrade() {
            let state = app.global::<ServersState>();
            state.set_remove_text(
                format!(
                    "{} ({}) will be removed from your saved servers here and in the game.",
                    entry.name, entry.address
                )
                .into(),
            );
            state.set_remove_busy(false);
            state.set_remove_open(true);
        }
    }

    fn close_remove(&self) {
        if let Some(app) = self.window.upgrade() {
            app.global::<ServersState>().set_remove_open(false);
        }
    }

    fn confirm_remove(self: &Arc<Self>) {
        let Some((index, address)) = self
            .removing
            .lock()
            .ok()
            .and_then(|removing| removing.clone())
        else {
            return;
        };
        if self.saving.swap(true, Ordering::SeqCst) {
            return;
        }
        if let Some(app) = self.window.upgrade() {
            app.global::<ServersState>().set_remove_busy(true);
        }
        let controller = self.clone();
        std::thread::spawn(move || {
            let result = controller.change(|dir| servers::remove(dir, index, &address));
            controller.saving.store(false, Ordering::SeqCst);
            match result {
                Ok(saved) => {
                    let _ = controller.window.upgrade_in_event_loop(|app| {
                        let state = app.global::<ServersState>();
                        state.set_remove_busy(false);
                        state.set_remove_open(false);
                    });
                    controller.show(saved);
                    controller.toast("Server removed.");
                }
                Err(error) => {
                    let _ = controller.window.upgrade_in_event_loop(|app| {
                        app.global::<ServersState>().set_remove_busy(false);
                    });
                    controller.toast(&format!("{error:#}"));
                }
            }
        });
    }

    /// Runs one change of the list file and returns the list as it is afterwards. Refused while the game runs or
    /// starts, as in the Tauri launcher.
    fn change(&self, change: impl FnOnce(&std::path::Path) -> Result<()>) -> Result<Vec<Saved>> {
        if launcher::lock(&self.launcher)?.busy() {
            bail!(LOCKED_TEXT);
        }
        let Some(dir) = servers::game_config_dir() else {
            bail!("The game settings folder was not found.");
        };
        change(&dir)?;
        Ok(servers::load(Some(&dir)))
    }

    fn join(self: &Arc<Self>, index: usize) {
        if let Some(entry) = self.entry(index) {
            self.start(process::Start::Join(entry.address));
        }
    }

    /// Starts the game, in the multiplayer screen or straight into a server. The same steps as the Play page's
    /// button: sign-in first, then the slow checks on a worker thread, then the window closes while the game runs.
    fn start(self: &Arc<Self>, start: process::Start) {
        let window = Arc::new(play::Window(self.window.clone()));
        let controller = self.clone();
        std::thread::spawn(move || {
            let signed_out = launcher::lock(&controller.launcher)
                .and_then(|mut launcher| launcher.snapshot())
                .is_ok_and(|snapshot| {
                    let account = &snapshot.account;
                    !account.dev_build
                        && account.available
                        && !matches!(
                            account.phase,
                            mako_launcher_core::account::Phase::SignedIn { .. }
                        )
                });
            if signed_out {
                controller.toast("Sign in with a Microsoft account to play.");
                return;
            }
            match launcher::start(&controller.launcher, start) {
                Ok((_, true)) => {
                    let watched = controller.launcher.clone();
                    process::close_until_exit(window, move || {
                        launcher::lock(&watched).is_ok_and(|mut launcher| launcher.running())
                    });
                }
                Ok((_, false)) => {}
                Err(error) => controller.toast(&format!("{error:#}")),
            }
        });
    }
}

/// A fixed state for `--screenshot --page servers --state <name>`.
pub fn fixture(app: &AppWindow, name: &str) -> Result<()> {
    let state = app.global::<ServersState>();
    let sample = |name: &str, address: &str, status: Status, icon: bool| {
        let mut entry = Entry::new(Saved {
            index: 0,
            name: name.into(),
            address: address.into(),
            icon: None,
        });
        entry.status = status;
        if icon {
            let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(16, 16);
            for (index, pixel) in buffer.make_mut_slice().iter_mut().enumerate() {
                let (x, y) = (index % 16, index / 16);
                let shade = u8::try_from(80 + (x + y) * 5).unwrap_or(255);
                *pixel = Rgba8Pixel::new(40, shade, 90, 255);
            }
            entry.icon = Some(buffer);
        }
        entry.row()
    };
    let rows = match name {
        "empty" | "add" | "error" => Vec::new(),
        "list" | "edit" | "remove" | "locked" => vec![
            sample(
                "Local test server",
                "127.0.0.1:25570",
                Status::Online(Some(3)),
                false,
            ),
            sample("Practice", "practice.example", Status::Offline, false),
            sample("Bridge duels", "duels.example", Status::Checking, false),
            sample(
                "Hypixel",
                "mc.hypixel.net",
                Status::Online(Some(48_213)),
                true,
            ),
        ],
        other => bail!(
            "unknown servers state {other}, use one of list, empty, add, edit, remove, error, locked"
        ),
    };
    state.set_rows(ModelRc::new(VecModel::from(rows)));
    match name {
        "add" => state.set_form_open(true),
        "error" => {
            state.set_form_name("Practice".into());
            state.set_form_address("bad address".into());
            state.set_form_error("That server address is not valid.".into());
            state.set_form_open(true);
        }
        "edit" => {
            state.set_form_title("Edit server".into());
            state.set_form_name("Practice".into());
            state.set_form_address("practice.example".into());
            state.set_form_open(true);
        }
        "remove" => {
            state.set_remove_text("Practice (practice.example) will be removed from your saved servers here and in the game.".into());
            state.set_remove_open(true);
        }
        "locked" => state.set_locked(true),
        _ => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn player_counts_get_thousands_separators() {
        assert_eq!(thousands(0), "0");
        assert_eq!(thousands(999), "999");
        assert_eq!(thousands(1000), "1,000");
        assert_eq!(thousands(48_213), "48,213");
        assert_eq!(thousands(1_234_567), "1,234,567");
    }

    #[test]
    fn the_ping_text_matches_the_web_launcher() {
        assert_eq!(meta(Status::Checking).1, "Checking…");
        assert_eq!(meta(Status::Offline).1, "Offline");
        assert_eq!(meta(Status::Online(None)).1, "Online");
        assert_eq!(meta(Status::Online(Some(1500))).1, "1,500 online");
        assert!(meta(Status::Online(Some(1))).0 == Reach::Online);
    }

    #[test]
    fn form_checks_use_the_web_launcher_words() {
        assert_eq!(form_error(" ", "a.b"), Some("Give the server a name."));
        assert_eq!(
            form_error(&"x".repeat(33), "a.b"),
            Some("Keep the server name to 32 characters.")
        );
        assert_eq!(form_error("A", " "), Some("Type the server address."));
        assert_eq!(
            form_error("A", "bad address"),
            Some("That server address is not valid.")
        );
        assert_eq!(
            form_error("A", &"a".repeat(129)),
            Some("That server address is not valid.")
        );
        assert_eq!(form_error(" A ", " mc.example.net:25565 "), None);
    }

    #[test]
    fn base64_decodes_with_and_without_padding() {
        assert_eq!(base64_decode("TWFu").as_deref(), Some(&b"Man"[..]));
        assert_eq!(base64_decode("TWE=").as_deref(), Some(&b"Ma"[..]));
        assert_eq!(base64_decode("TQ==").as_deref(), Some(&b"M"[..]));
        assert_eq!(base64_decode("TQ").as_deref(), Some(&b"M"[..]));
        assert_eq!(base64_decode("T!"), None);
    }

    #[test]
    fn a_saved_icon_decodes_and_garbage_does_not() -> Result<()> {
        let mut png_bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut png_bytes, 2, 1);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header()?;
            writer.write_image_data(&[1, 2, 3, 255, 4, 5, 6, 128])?;
        }
        let text = encode_base64(&png_bytes);
        let icon = decode_icon(&format!("{ICON_PREFIX}{text}"));
        let Some(icon) = icon else {
            bail!("the icon did not decode");
        };
        assert_eq!((icon.width(), icon.height()), (2, 1));
        assert_eq!(icon.as_slice()[1], Rgba8Pixel::new(4, 5, 6, 128));
        assert!(decode_icon(&format!("{ICON_PREFIX}AAAA")).is_none());
        assert!(decode_icon("data:image/jpeg;base64,AAAA").is_none());
        Ok(())
    }

    fn encode_base64(bytes: &[u8]) -> String {
        const TABLE: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for chunk in bytes.chunks(3) {
            let value = chunk
                .iter()
                .enumerate()
                .fold(0u32, |acc, (i, b)| acc | (u32::from(*b) << (16 - 8 * i)));
            for i in 0..=chunk.len() {
                out.push(char::from(TABLE[((value >> (18 - 6 * i)) & 63) as usize]));
            }
            for _ in chunk.len()..3 {
                out.push('=');
            }
        }
        out
    }

    #[test]
    fn an_entry_without_a_name_shows_its_address() {
        let entry = Entry::new(Saved {
            index: 0,
            name: String::new(),
            address: "mc.example.net".into(),
            icon: None,
        });
        assert_eq!(entry.name, "mc.example.net");
        assert_eq!(entry.status, Status::Checking);
    }
}
