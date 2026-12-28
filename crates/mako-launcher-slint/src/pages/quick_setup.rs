//! Quick setup ("Optimize for your PC"): picks a mode, runs the measuring client, shows the result and undoes it.
//!
//! Same flow as `launcher/app.js` (the Tauri launcher). The measuring runs on the core's own thread; this module
//! reads its progress once a second and moves the dialog through its stages (0 intro, 1 running, 2 done,
//! 3 error).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{Result, bail};
use mako_launcher_core::preferences::GraphicsApi;
use mako_launcher_core::quick_setup::{Cap, Choice, Mode, Outcome, Progress, Report, Video};
use slint::{ComponentHandle, ModelRc, VecModel, Weak};

use crate::launcher::{self, Handle, QuickSetupView};
use crate::ui::{AccountState, ApiRow, AppWindow, ImportState, Page, QuickSetupState};

const POLL: Duration = Duration::from_secs(1);
const WAIT: &str = "Sign in and let the game files download first.";
const OTHER_VERSION: &str = "Only for Minecraft 1.8.9. Choose it on Play.";

/// The import offer is done (or there was nothing to offer): Quick setup may open by itself.
static FIRST_RUN: AtomicBool = AtomicBool::new(false);
/// The automatic offer was shown once in this run.
static OFFERED: AtomicBool = AtomicBool::new(false);

/// Start was clicked and the core has not reported `Running` yet: the progress still shows the previous run.
static AWAITING_RUN: AtomicBool = AtomicBool::new(false);

/// True while the progress is the previous run's result; leaves the waiting state once `Running` shows up.
fn is_stale(awaiting: &AtomicBool, progress: &Progress) -> bool {
    if !awaiting.load(Ordering::Acquire) {
        return false;
    }
    if matches!(progress, Progress::Running { .. }) {
        awaiting.store(false, Ordering::Release);
        return false;
    }
    true
}

pub fn first_run_reached() {
    FIRST_RUN.store(true, Ordering::Release);
}

fn mode_index(mode: Mode) -> i32 {
    match mode {
        Mode::Max => 0,
        Mode::Balanced => 1,
        Mode::PowerSaver => 2,
    }
}

fn mode_of(index: i32) -> Mode {
    match index {
        1 => Mode::Balanced,
        2 => Mode::PowerSaver,
        _ => Mode::Max,
    }
}

fn mode_label(mode: Mode) -> &'static str {
    match mode {
        Mode::Max => "Max performance",
        Mode::Balanced => "Balanced",
        Mode::PowerSaver => "Power saver",
    }
}

fn api_name(api: GraphicsApi) -> &'static str {
    match api {
        GraphicsApi::Dx12 => "DirectX 12",
        GraphicsApi::Vulkan => "Vulkan",
        GraphicsApi::Gl => "OpenGL",
        GraphicsApi::Metal => "Metal",
    }
}

fn describe_video(video: Video) -> String {
    let smooth = match video.smooth_lighting {
        0 => "smooth lighting off",
        1 => "smooth lighting min",
        2 => "smooth lighting max",
        _ => "",
    };
    let mut parts = vec![
        format!("render distance {}", video.render_distance),
        (if video.fancy { "Fancy" } else { "Fast" }).to_owned(),
    ];
    if !smooth.is_empty() {
        parts.push(smooth.to_owned());
    }
    parts.join(", ")
}

fn describe_cap(cap: Cap) -> String {
    match cap {
        Cap::Limit { fps } => format!("Frame rate capped at {fps} FPS."),
        Cap::Uncapped => "No frame rate limit, VSync off.".to_owned(),
    }
}

/// "1234" as "1,234".
fn with_commas(number: u64) -> String {
    let digits = number.to_string();
    let mut text = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

/// The sentence under the results.
fn result_line(report: &Report) -> String {
    let Some(choice) = report.choice else {
        return "No graphics API worked on this PC. Nothing was changed.".into();
    };
    if !report.applied {
        return "The settings could not be saved. Nothing was changed.".into();
    }
    format!(
        "{}: {}, {}. {}",
        mode_label(report.mode),
        api_name(choice.api),
        describe_video(choice.video),
        describe_cap(choice.cap)
    )
}

/// "Vulkan · 1,234 FPS": the last result, for Settings.
fn last_result_text(progress: &Progress) -> String {
    let Progress::Finished(report) = progress else {
        return String::new();
    };
    let Some(choice) = report.choice else {
        return String::new();
    };
    let fps = report
        .runs
        .iter()
        .filter(|run| run.api == choice.api && run.outcome == Outcome::Ok)
        .fold(0.0_f64, |best, run| best.max(run.fps));
    if fps > 0.0 {
        format!(
            "{} · {} FPS",
            api_name(choice.api),
            with_commas(fps.round() as u64)
        )
    } else {
        api_name(choice.api).to_owned()
    }
}

struct ApiLine {
    name: &'static str,
    value: String,
    failed: bool,
    best: bool,
}

/// One line per graphics API: its best run, or why it did not work.
fn api_lines(report: &Report) -> Vec<ApiLine> {
    let mut best: Vec<(GraphicsApi, Outcome, f64)> = Vec::new();
    for run in &report.runs {
        match best.iter_mut().find(|(api, _, _)| *api == run.api) {
            None => best.push((run.api, run.outcome, run.fps)),
            Some(current) if run.outcome == Outcome::Ok && run.fps > current.2 => {
                *current = (run.api, run.outcome, run.fps);
            }
            Some(_) => {}
        }
    }
    best.into_iter()
        .map(|(api, outcome, fps)| ApiLine {
            name: api_name(api),
            value: match outcome {
                Outcome::Ok => format!("{} FPS", with_commas(fps.round() as u64)),
                Outcome::Crashed => "Crashed".into(),
                Outcome::Timeout => "Did not start".into(),
                Outcome::Failed => "Not working".into(),
            },
            failed: outcome != Outcome::Ok,
            best: report.choice.is_some_and(|choice| choice.api == api),
        })
        .collect()
}

fn sentence(text: &str) -> String {
    if text.ends_with(['.', '!', '?']) {
        text.to_owned()
    } else {
        format!("{text}.")
    }
}

/// Moves the dialog the way `renderQuickSetup` does and fills the values Settings shows. Runs on the event loop.
fn show(app: &AppWindow, view: &QuickSetupView) {
    let state = app.global::<QuickSetupState>();
    let running = matches!(view.progress, Progress::Running { .. });
    state.set_summary(last_result_text(&view.progress).into());
    state.set_can_undo(view.can_undo);
    state.set_can_open(view.ready && view.for_version && !running && !view.game_running);
    state.set_wait_hint(wait_hint(view).into());
    state.set_battery(view.on_battery);
    if state.get_dialog_open() {
        advance(&state, view);
    } else {
        offer_first_run(app, view);
    }
}

/// Why "Optimize" is off, if waiting or choosing 1.8.9 helps.
fn wait_hint(view: &QuickSetupView) -> &'static str {
    if !view.for_version {
        OTHER_VERSION
    } else if view.ready {
        ""
    } else {
        WAIT
    }
}

fn advance(state: &QuickSetupState<'_>, view: &QuickSetupView) {
    let stage = state.get_stage();
    if is_stale(&AWAITING_RUN, &view.progress) {
        return;
    }
    match &view.progress {
        Progress::Running { done, total, api } => {
            let total = (*total).max(1);
            state.set_stage(1);
            state.set_percent(*done as f32 / total as f32);
            state.set_step(
                format!(
                    "Testing {}… step {} of {total}. Please do not touch the keyboard or mouse.",
                    api_name(*api),
                    done + 1
                )
                .into(),
            );
        }
        Progress::Finished(report) if stage == 1 => {
            let lines: Vec<ApiRow> = api_lines(report)
                .into_iter()
                .map(|line| ApiRow {
                    name: line.name.into(),
                    value: line.value.into(),
                    failed: line.failed,
                    best: line.best,
                })
                .collect();
            state.set_apis(ModelRc::new(VecModel::from(lines)));
            state.set_choice(result_line(report).into());
            state.set_applied(report.applied);
            state.set_stage(2);
        }
        Progress::Failed { message } if stage == 1 => {
            state.set_error(format!("Quick setup failed. {}", sentence(message)).into());
            state.set_stage(3);
        }
        Progress::Cancelled if stage == 1 => state.set_stage(0),
        _ => {}
    }
}

/// After the import offer, the dialog opens by itself once, when a player is signed in, the game files are there
/// and nothing else is open.
fn offer_first_run(app: &AppWindow, view: &QuickSetupView) {
    if !FIRST_RUN.load(Ordering::Acquire)
        || view.offered
        || !view.ready
        || !view.for_version
        || view.game_running
        || matches!(view.progress, Progress::Running { .. })
        || app.get_page() != Page::Play
        || app.global::<ImportState>().get_dialog_open()
        || app.global::<AccountState>().get_dialog_open()
        || OFFERED.swap(true, Ordering::AcqRel)
    {
        return;
    }
    let state = app.global::<QuickSetupState>();
    state.set_mode(mode_index(view.mode));
    state.set_stage(0);
    state.set_dialog_open(true);
}

struct Controller {
    launcher: Handle,
    window: Weak<AppWindow>,
}

/// Connects Quick setup to the launcher state. Call once, on the main thread, before the event loop starts.
pub fn attach(app: &AppWindow, launcher: Handle) {
    let controller = Arc::new(Controller {
        launcher,
        window: app.as_weak(),
    });
    let state = app.global::<QuickSetupState>();
    state.on_open({
        let controller = controller.clone();
        move || {
            let controller = controller.clone();
            std::thread::spawn(move || controller.open());
        }
    });
    state.on_start({
        let controller = controller.clone();
        let window = app.as_weak();
        move || {
            let Some(app) = window.upgrade() else {
                return;
            };
            let state = app.global::<QuickSetupState>();
            let mode = mode_of(state.get_mode());
            state.set_percent(0.0);
            state.set_step("Starting…".into());
            state.set_stage(1);
            AWAITING_RUN.store(true, Ordering::Release);
            let controller = controller.clone();
            std::thread::spawn(move || controller.start(mode));
        }
    });
    state.on_later({
        let controller = controller.clone();
        move || {
            controller.close();
            let controller = controller.clone();
            std::thread::spawn(move || controller.mark_offered());
        }
    });
    state.on_cancel({
        let controller = controller.clone();
        move || {
            if let Ok(launcher) = launcher::lock(&controller.launcher) {
                AWAITING_RUN.store(false, Ordering::Release);
                launcher.cancel_quick_setup();
            }
        }
    });
    state.on_undo({
        let controller = controller.clone();
        move || {
            let controller = controller.clone();
            std::thread::spawn(move || controller.undo(true));
        }
    });
    state.on_not_working({
        let controller = controller.clone();
        move || {
            let controller = controller.clone();
            std::thread::spawn(move || controller.undo(false));
        }
    });
    state.on_close({
        let controller = controller.clone();
        move || controller.close()
    });
    std::thread::spawn(move || {
        loop {
            controller.refresh();
            super::awake::wait(POLL);
        }
    });
}

impl Controller {
    fn view(&self) -> Option<QuickSetupView> {
        launcher::lock(&self.launcher)
            .ok()
            .map(|mut launcher| launcher.quick_setup_view())
    }

    fn refresh(&self) {
        if let Some(view) = self.view() {
            let _ = self
                .window
                .upgrade_in_event_loop(move |app| show(&app, &view));
        }
    }

    fn close(&self) {
        let _ = self.window.upgrade_in_event_loop(|app| {
            app.global::<QuickSetupState>().set_dialog_open(false);
        });
    }

    fn fail(&self, error: &anyhow::Error) {
        AWAITING_RUN.store(false, Ordering::Release);
        let message = sentence(&format!("{error:#}"));
        let _ = self.window.upgrade_in_event_loop(move |app| {
            let state = app.global::<QuickSetupState>();
            state.set_error(message.into());
            state.set_stage(3);
            state.set_dialog_open(true);
        });
    }

    fn mark_offered(&self) {
        let result = launcher::lock(&self.launcher)
            .and_then(|mut launcher| launcher.set_setup_choices(None, true, None));
        if let Err(error) = result {
            eprintln!("Cannot save the Quick setup choice: {error:#}");
        }
    }

    /// Opens the dialog from Settings: the saved mode, and the running stage when a run is going.
    fn open(&self) {
        let Some(view) = self.view() else {
            return;
        };
        let running = matches!(view.progress, Progress::Running { .. });
        let _ = self.window.upgrade_in_event_loop(move |app| {
            let state = app.global::<QuickSetupState>();
            state.set_mode(mode_index(view.mode));
            state.set_stage(i32::from(running));
            state.set_dialog_open(true);
            show(&app, &view);
        });
    }

    fn start(&self, mode: Mode) {
        self.mark_offered();
        if let Err(error) = launcher::start_quick_setup(&self.launcher, mode) {
            self.fail(&error);
        }
    }

    /// Restores the graphics settings from before the last run. `close` also closes the dialog (its Undo button).
    fn undo(&self, close: bool) {
        let result =
            launcher::lock(&self.launcher).and_then(|mut launcher| launcher.undo_quick_setup());
        match result {
            Ok(()) => {
                if close {
                    self.close();
                }
                self.refresh();
            }
            Err(error) => self.fail(&error),
        }
    }
}

/// Puts Quick setup into a fixed state for the screenshot mode: `quick-intro`, `quick-battery`, `quick-running`,
/// `quick-done`, `quick-failed-api` or `quick-error`.
pub fn fixture(app: &AppWindow, name: &str) -> Result<()> {
    use mako_launcher_core::quick_setup::{Measured, Mode};
    let video = Video {
        render_distance: 8,
        fancy: false,
        smooth_lighting: 1,
    };
    let run = |api, outcome, fps| Measured {
        api,
        video,
        outcome,
        fps,
        low1_fps: fps * 0.7,
        gpu: None,
    };
    let report = |second: Outcome| Report {
        mode: Mode::Max,
        runs: vec![
            run(GraphicsApi::Vulkan, Outcome::Ok, 1432.4),
            run(GraphicsApi::Gl, second, 988.0),
        ],
        choice: Some(Choice {
            api: GraphicsApi::Vulkan,
            video,
            cap: Cap::Uncapped,
        }),
        target_fps: 1432,
        on_battery: false,
        applied: true,
    };
    let state = app.global::<QuickSetupState>();
    state.set_dialog_open(true);
    let mut view = QuickSetupView {
        progress: Progress::Idle,
        can_undo: false,
        on_battery: false,
        ready: true,
        for_version: true,
        mode: Mode::Max,
        offered: true,
        game_running: false,
    };
    state.set_stage(match name {
        "quick-intro" => 0,
        "quick-battery" => {
            view.on_battery = true;
            0
        }
        "quick-running" => {
            view.progress = Progress::Running {
                done: 1,
                total: 4,
                api: GraphicsApi::Gl,
            };
            1
        }
        "quick-done" | "quick-failed-api" => {
            let second = if name == "quick-done" {
                Outcome::Ok
            } else {
                Outcome::Crashed
            };
            view.progress = Progress::Finished(report(second));
            1
        }
        "quick-error" => {
            view.progress = Progress::Failed {
                message: "The game did not start".into(),
            };
            1
        }
        other => bail!("unknown Quick setup state {other}"),
    });
    show(app, &view);
    app.set_page(Page::Play);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use mako_launcher_core::quick_setup::Measured;

    #[test]
    fn the_previous_result_is_ignored_until_the_new_run_reports() {
        let awaiting = AtomicBool::new(false);
        assert!(!is_stale(&awaiting, &Progress::Cancelled));
        awaiting.store(true, Ordering::Release);
        assert!(is_stale(&awaiting, &Progress::Cancelled));
        assert!(is_stale(
            &awaiting,
            &Progress::Failed {
                message: "old".into()
            }
        ));
        let running = Progress::Running {
            done: 0,
            total: 3,
            api: GraphicsApi::Vulkan,
        };
        assert!(!is_stale(&awaiting, &running));
        assert!(!is_stale(&awaiting, &Progress::Cancelled));
    }

    #[test]
    fn another_version_than_1_8_9_says_so_before_anything_else() {
        let view = |ready, for_version| QuickSetupView {
            progress: Progress::Idle,
            can_undo: false,
            on_battery: false,
            ready,
            for_version,
            mode: Mode::Max,
            offered: false,
            game_running: false,
        };
        assert_eq!(wait_hint(&view(true, true)), "");
        assert_eq!(wait_hint(&view(false, true)), WAIT);
        assert_eq!(wait_hint(&view(true, false)), OTHER_VERSION);
        assert_eq!(wait_hint(&view(false, false)), OTHER_VERSION);
    }

    fn video() -> Video {
        Video {
            render_distance: 12,
            fancy: true,
            smooth_lighting: 2,
        }
    }

    fn report(choice: Option<Choice>, applied: bool, runs: Vec<Measured>) -> Report {
        Report {
            mode: Mode::Balanced,
            runs,
            choice,
            target_fps: 240,
            on_battery: false,
            applied,
        }
    }

    fn run(api: GraphicsApi, outcome: Outcome, fps: f64) -> Measured {
        Measured {
            api,
            video: video(),
            outcome,
            fps,
            low1_fps: fps,
            gpu: None,
        }
    }

    #[test]
    fn numbers_get_commas() {
        assert_eq!(with_commas(7), "7");
        assert_eq!(with_commas(1234), "1,234");
        assert_eq!(with_commas(1_234_567), "1,234,567");
    }

    #[test]
    fn video_is_described_in_words() {
        assert_eq!(
            describe_video(video()),
            "render distance 12, Fancy, smooth lighting max"
        );
        assert_eq!(
            describe_cap(Cap::Limit { fps: 60 }),
            "Frame rate capped at 60 FPS."
        );
        assert_eq!(
            describe_cap(Cap::Uncapped),
            "No frame rate limit, VSync off."
        );
    }

    #[test]
    fn the_result_line_covers_every_outcome() {
        let choice = Choice {
            api: GraphicsApi::Vulkan,
            video: video(),
            cap: Cap::Uncapped,
        };
        assert_eq!(
            result_line(&report(None, false, Vec::new())),
            "No graphics API worked on this PC. Nothing was changed."
        );
        assert_eq!(
            result_line(&report(Some(choice), false, Vec::new())),
            "The settings could not be saved. Nothing was changed."
        );
        assert_eq!(
            result_line(&report(Some(choice), true, Vec::new())),
            "Balanced: Vulkan, render distance 12, Fancy, smooth lighting max. No frame rate limit, VSync off."
        );
    }

    #[test]
    fn each_api_shows_its_best_run() {
        let choice = Choice {
            api: GraphicsApi::Vulkan,
            video: video(),
            cap: Cap::Uncapped,
        };
        let finished = report(
            Some(choice),
            true,
            vec![
                run(GraphicsApi::Vulkan, Outcome::Ok, 100.0),
                run(GraphicsApi::Vulkan, Outcome::Ok, 1500.4),
                run(GraphicsApi::Gl, Outcome::Crashed, 0.0),
            ],
        );
        let lines = api_lines(&finished);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].value, "1,500 FPS");
        assert!(lines[0].best && !lines[0].failed);
        assert_eq!(lines[1].value, "Crashed");
        assert!(lines[1].failed && !lines[1].best);
        assert_eq!(
            last_result_text(&Progress::Finished(finished)),
            "Vulkan · 1,500 FPS"
        );
        assert_eq!(last_result_text(&Progress::Idle), "");
    }

    #[test]
    fn modes_round_trip() {
        for mode in [Mode::Max, Mode::Balanced, Mode::PowerSaver] {
            assert_eq!(mode_of(mode_index(mode)), mode);
        }
        assert_eq!(mode_of(9), Mode::Max);
    }

    #[test]
    fn errors_end_with_a_full_stop() {
        assert_eq!(sentence("It broke"), "It broke.");
        assert_eq!(sentence("It broke!"), "It broke!");
    }
}
