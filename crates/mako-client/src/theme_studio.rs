//! "Edit theme": starts the launcher's Theme Studio as its own window (`mako-launcher --theme-studio`), with the
//! theme the game shows when there is one. The studio saves into the launcher's themes; the game picks the
//! saved theme up by itself (`launcher_look`).

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use mako_mods::active_theme::{self, Choice};

/// Set by the launcher when it starts the game (`mako_launcher_core::process::LAUNCHER_EXE_ENV`).
const LAUNCHER_EXE_ENV: &str = "MAKO_LAUNCHER_EXE";
/// The launcher's program names next to the game: installed, and as built from source.
const NAMES: [&str; 2] = ["mako-launcher", "mako-launcher-slint"];

/// The launcher program: the one that started the game, else one in the game's folder.
fn launcher_exe(from_env: Option<PathBuf>, game: Option<&Path>) -> Option<PathBuf> {
    if let Some(path) = from_env.filter(|path| path.is_file()) {
        return Some(path);
    }
    let dir = game?.parent()?;
    NAMES
        .iter()
        .map(|name| dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX)))
        .find(|path| path.is_file())
}

/// Opens the studio on `applied` (the theme file applied in the game), else on the launcher's theme. The error
/// is the sentence the game shows.
pub fn open(applied: Option<PathBuf>) -> Result<(), String> {
    let game = std::env::current_exe().ok();
    let exe = launcher_exe(
        std::env::var_os(LAUNCHER_EXE_ENV).map(PathBuf::from),
        game.as_deref(),
    )
    .ok_or("The Mako launcher was not found next to the game, so the Theme Studio cannot open.")?;
    let mut command = Command::new(exe);
    command.arg("--theme-studio");
    if let Some(theme) = applied.filter(|path| path.is_file()).or_else(|| {
        active_theme::launcher_config_dir().and_then(|dir| Choice::read(&dir).path(&dir))
    }) {
        command.arg("--theme").arg(theme);
    }
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "The Theme Studio could not be started.".to_string())?;
    // Collects the exit status when the studio closes, so it leaves no zombie process.
    let _ = std::thread::Builder::new()
        .name("theme-studio".into())
        .spawn(move || {
            let _ = child.wait();
        });
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn the_launcher_is_found_from_the_env_or_next_to_the_game() {
        let dir = tempfile::tempdir().unwrap();
        let game = dir.path().join("mako-client");
        assert_eq!(launcher_exe(None, Some(&game)), None);
        let beside = dir.path().join(format!(
            "mako-launcher-slint{}",
            std::env::consts::EXE_SUFFIX
        ));
        std::fs::write(&beside, b"x").unwrap();
        assert_eq!(launcher_exe(None, Some(&game)), Some(beside.clone()));
        let installed = dir
            .path()
            .join(format!("mako-launcher{}", std::env::consts::EXE_SUFFIX));
        std::fs::write(&installed, b"x").unwrap();
        assert_eq!(launcher_exe(None, Some(&game)), Some(installed.clone()));
        let missing = dir.path().join("gone");
        assert_eq!(
            launcher_exe(Some(missing), Some(&game)),
            Some(installed.clone())
        );
        assert_eq!(launcher_exe(Some(beside.clone()), None), Some(beside));
    }
}
