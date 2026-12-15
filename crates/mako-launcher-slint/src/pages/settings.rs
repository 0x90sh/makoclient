//! The Settings page: wires the Slint `SettingsState` to the launcher's preferences.
//!
//! Every control saves on its own, as in the web launcher: the change goes through the core `preferences::save`
//! (via `Launcher::change_preferences`) on a worker thread, and the page shows "Saved." or the error. Nothing here
//! runs per frame; the page is redrawn from a `Model` when it opens and after each save.

mod model;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};

use anyhow::{Result, bail};
use mako_launcher_core::preferences::{GraphicsApi, Preferences};
use mako_launcher_core::servers::{self, Saved};
use mako_launcher_core::update::Channel;
use mako_launcher_core::versions;
use slint::{ComponentHandle, ModelRc, SharedString, VecModel, Weak};

use crate::appearance::{Appearance, ThemeEntry};
use crate::launcher::{self, Handle};
use crate::ui::{AppWindow, SettingsState};
use model::{Change, Model};

pub const NAME: &str = "settings";

const TONE_NONE: i32 = 0;
const TONE_SAVED: i32 = 1;
const TONE_ERROR: i32 = 2;

pub fn init(_app: &AppWindow) {}

struct Controller {
    launcher: Handle,
    window: Weak<AppWindow>,
    /// The model on screen: the "Start in" and "Graphics API" controls send an index, this maps it back.
    shown: Mutex<Option<Model>>,
    /// Saves and refreshes go to one worker thread, so they run in the order the player made them.
    jobs: Sender<Job>,
    /// Changes sent to the worker and not finished yet.
    pending: AtomicUsize,
    appearance: Arc<Appearance>,
    /// The installed themes, listed when the page opens and after an import (listing reads the files).
    themes: Mutex<Vec<ThemeEntry>>,
}

enum Job {
    Refresh { clear_feedback: bool },
    Change(Change),
    ImportTheme(String),
}

/// Runs the jobs one at a time, in the order they arrive, until every sender is gone.
fn work<T>(jobs: Receiver<T>, mut run: impl FnMut(T)) {
    for job in jobs {
        run(job);
    }
}

/// Connects the page to the launcher state. Call once, on the main thread, before the event loop starts.
pub fn attach(app: &AppWindow, launcher: Handle, appearance: Arc<Appearance>) {
    let (jobs, queue) = mpsc::channel();
    let controller = Arc::new(Controller {
        launcher,
        window: app.as_weak(),
        shown: Mutex::new(None),
        jobs,
        pending: AtomicUsize::new(0),
        appearance,
        themes: Mutex::new(Vec::new()),
    });
    std::thread::spawn({
        let controller = controller.clone();
        move || work(queue, |job| controller.run(job))
    });
    let state = app.global::<SettingsState>();
    state.on_refresh({
        let controller = controller.clone();
        move || controller.refresh()
    });
    state.on_name_submitted({
        let controller = controller.clone();
        move |name| controller.change(Change::PlayerName(name.trim().to_owned()))
    });
    state.on_checker_toggled({
        let controller = controller.clone();
        move |on| controller.change(Change::Checker(on))
    });
    state.on_start_picked({
        let controller = controller.clone();
        move |index| {
            let address = controller.shown.lock().ok().and_then(|shown| {
                let model = shown.as_ref()?;
                model
                    .start_values
                    .get(usize::try_from(index).ok()?)
                    .cloned()
            });
            if let Some(address) = address {
                controller.change(Change::StartServer(address));
            }
        }
    });
    state.on_keep_open_toggled({
        let controller = controller.clone();
        move |on| controller.change(Change::KeepOpen(on))
    });
    state.on_vsync_toggled({
        let controller = controller.clone();
        move |on| controller.change(Change::VerticalSync(on))
    });
    state.on_api_picked({
        let controller = controller.clone();
        move |index| {
            let api = controller.shown.lock().ok().and_then(|shown| {
                let model = shown.as_ref()?;
                model.api_values.get(usize::try_from(index).ok()?).copied()
            });
            if let Some(api) = api {
                controller.change(Change::GraphicsApi(api));
            }
        }
    });
    state.on_crash_reports_toggled({
        let controller = controller.clone();
        move |on| controller.change(Change::CrashReports(on))
    });
    state.on_daily_count_toggled({
        let controller = controller.clone();
        move |on| controller.change(Change::DailyCount(on))
    });
    state.on_analytics_toggled({
        let controller = controller.clone();
        move |on| controller.change(Change::Analytics(on))
    });
    state.on_turn_all_off({
        let controller = controller.clone();
        move || controller.change(Change::SendNothing)
    });
    state.on_auto_update_toggled({
        let controller = controller.clone();
        move |on| controller.change(Change::AutoUpdate(on))
    });
    state.on_channel_picked({
        let controller = controller.clone();
        move |index| {
            let channel = if index == 1 {
                Channel::Experimental
            } else {
                Channel::Stable
            };
            controller.change(Change::Channel(channel));
        }
    });
    state.on_theme_picked({
        let controller = controller.clone();
        move |index| {
            let theme = controller.shown.lock().ok().and_then(|shown| {
                let model = shown.as_ref()?;
                model
                    .theme_values
                    .get(usize::try_from(index).ok()?)
                    .cloned()
            });
            if let Some(theme) = theme {
                // Live preview: the window changes now, the choice is saved behind it.
                controller.appearance.select(theme.as_deref());
                controller.change(Change::LauncherTheme(theme));
            }
        }
    });
    state.on_light_toggled({
        let controller = controller.clone();
        move |on| {
            controller.appearance.set_light(on);
            controller.change(Change::LightLauncher(on));
        }
    });
    state.on_match_game_toggled({
        let controller = controller.clone();
        move |on| {
            controller.appearance.set_match_game(on);
            controller.change(Change::MatchGameTheme(on));
        }
    });
    state.on_sound_volume_changed({
        let controller = controller.clone();
        move |volume| {
            let volume = u8::try_from(volume.clamp(0, 100)).unwrap_or(0);
            controller.appearance.set_sound_volume(volume);
            controller.change(Change::SoundVolume(volume));
        }
    });
    state.on_theme_import({
        let controller = controller.clone();
        move |text| controller.import_theme(text.to_string())
    });
}

impl Controller {
    /// Reads the preferences and the saved servers and shows them. Runs when the page opens. Feedback of a save
    /// that is still queued is kept.
    fn refresh(&self) {
        let clear_feedback = self.pending.load(Ordering::Acquire) == 0;
        let _ = self.jobs.send(Job::Refresh { clear_feedback });
    }

    fn run(&self, job: Job) {
        match job {
            Job::Refresh { clear_feedback } => {
                if clear_feedback {
                    self.show_feedback(TONE_NONE, "");
                }
                self.relist();
                if let Ok(preferences) = self.preferences() {
                    self.show(&preferences, true);
                }
            }
            Job::Change(change) => {
                self.save(&change);
                self.pending.fetch_sub(1, Ordering::AcqRel);
            }
            Job::ImportTheme(text) => {
                self.import(&text);
                self.pending.fetch_sub(1, Ordering::AcqRel);
            }
        }
    }

    /// Reads the installed themes again (reads files, so only on the worker thread).
    fn relist(&self) {
        let entries = self.appearance.list();
        if let Ok(mut themes) = self.themes.lock() {
            *themes = entries;
        }
    }

    fn import_theme(&self, text: String) {
        self.pending.fetch_add(1, Ordering::AcqRel);
        if self.jobs.send(Job::ImportTheme(text)).is_err() {
            self.pending.fetch_sub(1, Ordering::AcqRel);
        }
    }

    /// Adds the theme, shows it and saves it as the choice.
    fn import(&self, text: &str) {
        self.show_feedback(TONE_NONE, "Importing…");
        match self.appearance.import(text) {
            Ok(entry) => {
                self.relist();
                self.appearance.select(Some(&entry.id));
                if self.save(&Change::LauncherTheme(Some(entry.id.clone()))) {
                    self.show_feedback(TONE_SAVED, &format!("Imported {}.", entry.name));
                    let _ = self.window.upgrade_in_event_loop(|app| {
                        app.global::<SettingsState>().set_theme_input("".into());
                    });
                }
            }
            Err(message) => self.show_feedback(TONE_ERROR, &message),
        }
    }

    fn preferences(&self) -> Result<Preferences> {
        Ok(launcher::lock(&self.launcher)?.snapshot()?.preferences)
    }

    fn change(&self, change: Change) {
        if let Err(message) = change.check() {
            self.show_feedback(TONE_ERROR, message);
            self.mark_name(true);
            return;
        }
        if matches!(change, Change::PlayerName(_)) {
            self.mark_name(false);
        }
        self.pending.fetch_add(1, Ordering::AcqRel);
        if self.jobs.send(Job::Change(change)).is_err() {
            self.pending.fetch_sub(1, Ordering::AcqRel);
        }
    }

    /// Saves one change. Returns whether it is saved (also when it changed nothing).
    fn save(&self, change: &Change) -> bool {
        // Nothing to save: the web launcher stays silent too.
        if self
            .preferences()
            .is_ok_and(|saved| !change.changes(&saved))
        {
            return true;
        }
        self.show_feedback(TONE_NONE, "Saving…");
        let result = launcher::lock(&self.launcher)
            .and_then(|mut launcher| launcher.change_preferences(|next| change.apply(next)));
        match result {
            Ok(preferences) => {
                self.show(&preferences, false);
                self.show_feedback(TONE_SAVED, "Saved.");
                true
            }
            Err(error) => {
                // Put the controls back to what is saved.
                if let Ok(preferences) = self.preferences() {
                    self.show(&preferences, false);
                    self.appearance
                        .select(preferences.launcher_theme.as_deref());
                    self.appearance.set_light(preferences.light_launcher);
                    self.appearance.set_match_game(preferences.match_game_theme);
                    self.appearance.set_sound_volume(preferences.sound_volume);
                }
                self.show_feedback(
                    TONE_ERROR,
                    &format!("Could not save {}. {error:#}", change.label()),
                );
                false
            }
        }
    }

    fn show(&self, preferences: &Preferences, with_name: bool) {
        let saved = servers::load(servers::game_config_dir().as_deref());
        let themes = self
            .themes
            .lock()
            .map(|themes| themes.clone())
            .unwrap_or_default();
        let model = Model::build(preferences, &saved, &themes);
        if let Ok(mut shown) = self.shown.lock() {
            *shown = Some(model.clone());
        }
        let _ = self
            .window
            .upgrade_in_event_loop(move |app| apply(&app, &model, with_name));
    }

    fn show_feedback(&self, tone: i32, text: &str) {
        let text = SharedString::from(text);
        let _ = self.window.upgrade_in_event_loop(move |app| {
            let state = app.global::<SettingsState>();
            state.set_feedback_tone(tone);
            state.set_feedback(text);
        });
    }

    fn mark_name(&self, invalid: bool) {
        let _ = self.window.upgrade_in_event_loop(move |app| {
            app.global::<SettingsState>().set_name_invalid(invalid);
        });
    }
}

/// Copies a model into the Slint properties. Runs on the main thread. The name field is left alone after a save,
/// so typing is not overwritten.
fn apply(app: &AppWindow, model: &Model, with_name: bool) {
    let state = app.global::<SettingsState>();
    if with_name {
        state.set_player_name(model.player_name.as_str().into());
        state.set_name_invalid(false);
    }
    state.set_launcher_version(crate::VERSION.into());
    state.set_dev_build(mako_launcher_core::account::DEV_BUILD);
    state.set_checker(model.checker);
    state.set_start_labels(strings(model.start_labels.iter().map(String::as_str)));
    state.set_start_index(index(model.start_index));
    state.set_keep_open(model.keep_open);
    state.set_vsync(model.vertical_sync);
    state.set_api_labels(strings(model.api_labels.iter().copied()));
    state.set_api_index(index(model.api_index));
    state.set_crash_reports(model.crash_reports);
    state.set_daily_count(model.daily_count);
    state.set_analytics(model.analytics);
    state.set_all_off(model.all_off);
    state.set_auto_update(model.auto_update);
    state.set_channel_index(i32::from(model.channel == Channel::Experimental));
    let game = versions::find(&model.game_version).map_or(model.game_version.as_str(), |v| v.name);
    state.set_game_version(game.into());
    state.set_theme_labels(strings(model.theme_labels.iter().map(String::as_str)));
    state.set_theme_index(index(model.theme_index));
    state.set_theme_detail(model.theme_detail.as_str().into());
    state.set_light_launcher(model.light_launcher);
    state.set_match_game_theme(model.match_game_theme);
    state.set_sound_volume(i32::from(model.sound_volume));
}

fn strings<'a>(items: impl Iterator<Item = &'a str>) -> ModelRc<SharedString> {
    ModelRc::new(VecModel::from(
        items.map(SharedString::from).collect::<Vec<_>>(),
    ))
}

fn index(value: usize) -> i32 {
    i32::try_from(value).unwrap_or(0)
}

/// A fixed state for `--screenshot --page settings --state <name>`.
pub fn fixture(app: &AppWindow, name: &str) -> Result<()> {
    let mut preferences = Preferences::default();
    let saved = [
        Saved {
            index: 0,
            name: "Hills test server".into(),
            address: "hills.example.org".into(),
            icon: None,
        },
        Saved {
            index: 1,
            name: String::new(),
            address: "mc.example.net:25570".into(),
            icon: None,
        },
    ];
    let state = app.global::<SettingsState>();
    let section = match name {
        "game" => 0,
        "servers" => {
            preferences.start_server = Some("hills.example.org".into());
            0
        }
        "performance" => 1,
        "api" => {
            preferences.graphics_api = GraphicsApi::offered().first().copied();
            1
        }
        "privacy" => 2,
        "privacy-off" => {
            preferences.crash_reports = false;
            preferences.daily_count = false;
            preferences.analytics = Some(false);
            2
        }
        "updates" => 3,
        "import" => 4,
        "about" => 5,
        "appearance" | "appearance-light" => {
            preferences.launcher_theme = Some("sakura-garden.makotheme".into());
            preferences.light_launcher = name == "appearance-light";
            6
        }
        "saved" => {
            state.set_feedback_tone(TONE_SAVED);
            state.set_feedback("Saved.".into());
            0
        }
        "error" => {
            state.set_feedback_tone(TONE_ERROR);
            state.set_feedback(model::NAME_ERROR.into());
            state.set_name_invalid(true);
            0
        }
        other => bail!(
            "unknown settings state {other}, use one of game, servers, performance, api, privacy, privacy-off, updates, import, about, appearance, appearance-light, saved, error"
        ),
    };
    state.set_section(section);
    let themes = [
        ThemeEntry {
            id: "sakura-garden.makotheme".into(),
            name: "Sakura Garden".into(),
            author: Some("Mako".into()),
            tags: vec!["nature".into(), "cute".into()],
        },
        ThemeEntry {
            id: "deep-night.makotheme".into(),
            name: "Deep Night".into(),
            author: None,
            tags: vec!["dark".into(), "minimal".into()],
        },
    ];
    let model = Model::build(&preferences, &saved, &themes);
    apply(app, &model, true);
    if name == "error" {
        state.set_name_invalid(true);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jobs_run_one_at_a_time_in_the_order_they_were_sent() {
        let (sender, queue) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            let mut seen = Vec::new();
            work(queue, |job: usize| {
                if job.is_multiple_of(100) {
                    std::thread::yield_now();
                }
                seen.push(job);
            });
            seen
        });
        for job in 0..1000 {
            sender.send(job).unwrap();
        }
        drop(sender);
        assert_eq!(worker.join().unwrap(), (0..1000).collect::<Vec<_>>());
    }
}
