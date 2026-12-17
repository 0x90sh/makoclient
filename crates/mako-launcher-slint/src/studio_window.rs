//! The Theme Studio as its own window: `mako-launcher --theme-studio [--theme <file>]` opens only the studio.
//! The launcher's Settings button and the game's "Edit theme" start it as a second process, so the studio can
//! stay open beside the game. Saving writes the theme and the choice; the launcher and the game pick both up
//! by themselves (`Appearance::watch`, the game's `launcher_look`).

use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;

use anyhow::{Context, Result};
use slint::ComponentHandle;

use crate::ui::{Page, SettingsState};
use crate::{appearance, launcher, pages};

pub const FLAG: &str = "--theme-studio";
pub const THEME_FLAG: &str = "--theme";

/// The studio this launcher started, so a second click does not open a second window.
static OPENED: Mutex<Option<Child>> = Mutex::new(None);

/// Starts the studio window from the launcher. False when no process could be started; the caller then opens
/// the studio inside its own window.
pub fn open(theme: Option<&std::path::Path>) -> bool {
    let Ok(mut opened) = OPENED.lock() else {
        return false;
    };
    if let Some(child) = opened.as_mut()
        && matches!(child.try_wait(), Ok(None))
    {
        // Still open: it comes to the front when the player clicks it; nothing new is started.
        return true;
    }
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let mut command = Command::new(exe);
    command.arg(FLAG);
    if let Some(theme) = theme {
        command.arg(THEME_FLAG).arg(theme);
    }
    match command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(child) => {
            *opened = Some(child);
            true
        }
        Err(error) => {
            eprintln!("Cannot start the Theme Studio window: {error}");
            false
        }
    }
}

/// `--theme-studio` and its `--theme <file>`: `None` when the studio is not asked for.
pub fn parse(args: &[String]) -> Result<Option<Option<PathBuf>>> {
    if !args.iter().any(|arg| arg == FLAG) {
        return Ok(None);
    }
    let mut theme = None;
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            FLAG => {}
            THEME_FLAG => {
                theme = Some(PathBuf::from(
                    rest.next().context("--theme needs a .makotheme file")?,
                ));
            }
            other => anyhow::bail!("unknown argument {other} for {FLAG}"),
        }
    }
    Ok(Some(theme))
}

/// Runs the studio window until it is closed. It does not take the launcher's single-instance lock, checks no
/// updates and restores no accounts: it only edits themes and saves the choice.
pub fn run(theme: Option<PathBuf>) -> Result<()> {
    let app = crate::new_app()?;
    app.set_studio_only(true);
    app.set_page(Page::Settings);
    let folders = launcher::Folders::for_user()?;
    let state: launcher::Handle =
        std::sync::Arc::new(Mutex::new(launcher::Launcher::for_studio()?));
    let preferences = launcher::lock(&state)
        .and_then(|mut launcher| launcher.snapshot())
        .map(|snapshot| snapshot.preferences)
        .unwrap_or_default();
    let look = appearance::attach(&app, &folders.config, &preferences);
    let studio = pages::attach_studio(&app, state, look);
    pages::studio_demo(&app);
    let settings = app.global::<SettingsState>();
    settings.set_studio_open(true);
    match theme {
        Some(path) => studio.load(path),
        None => settings.invoke_studio_opened(),
    }
    app.window().on_close_requested(|| {
        let _ = slint::quit_event_loop();
        slint::CloseRequestResponse::HideWindow
    });
    app.show().context("show the Theme Studio window")?;
    slint::run_event_loop_until_quit().context("run the Theme Studio window")?;
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|arg| (*arg).to_owned()).collect()
    }

    #[test]
    fn the_studio_flags_are_read() {
        assert!(parse(&args(&[])).unwrap().is_none());
        assert_eq!(parse(&args(&["--theme-studio"])).unwrap(), Some(None));
        assert_eq!(
            parse(&args(&["--theme-studio", "--theme", "/t/a.makotheme"])).unwrap(),
            Some(Some(PathBuf::from("/t/a.makotheme")))
        );
        assert!(parse(&args(&["--theme-studio", "--theme"])).is_err());
        assert!(parse(&args(&["--theme-studio", "--page", "mods"])).is_err());
    }
}
