//! Which `.makotheme` the launcher has chosen, read the same way by the launcher and the game. The choice lives in
//! the launcher's `preferences.json` (`launcher_theme`, a file name in the `themes` folder next to it), so the
//! game shows the theme the player picked or made in the launcher's Theme Studio without a copy of the choice.

use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde_json::Value;

use crate::config::ModConfig;
use crate::launcher_theme::HudColors;
use crate::theme::{THEME_FILE_EXTENSION, Theme};

/// The launcher's folder name under the per-user config folder (`IDENTIFIER` in the launcher): `eu.makomc.launcher.dev`
/// in a Dev build.
pub const LAUNCHER_DIR_NAME: &str = if cfg!(feature = "dev") {
    "eu.makomc.launcher.dev"
} else {
    "eu.makomc.launcher"
};
/// Overrides the launcher config folder, for tests and the screenshot tools.
pub const LAUNCHER_DIR_ENV: &str = "MAKO_LAUNCHER_CONFIG_DIR";
pub const PREFERENCES_FILE: &str = "preferences.json";
/// The folder (inside the launcher config folder) that holds the installed themes.
pub const THEMES_DIR: &str = "themes";
/// The old place of the launcher theme: `launcher.makotheme` in the config folder.
pub const LEGACY_FILE: &str = "launcher.makotheme";
/// The launcher's preferences are small; anything larger is not read.
const MAX_PREFERENCES_BYTES: u64 = 256 * 1024;

/// The launcher's config folder: `MAKO_LAUNCHER_CONFIG_DIR`, or `eu.makomc.launcher` (`eu.makomc.launcher.dev` in a
/// Dev build) in the per-user config
/// folder (`$XDG_CONFIG_HOME` or `~/.config` on Linux, `%APPDATA%` on Windows, `~/Library/Application Support`
/// on macOS), as the launcher resolves it.
pub fn launcher_config_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os(LAUNCHER_DIR_ENV).filter(|dir| !dir.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    let home = || {
        std::env::var_os("HOME")
            .filter(|home| !home.is_empty())
            .map(PathBuf::from)
    };
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        home().map(|home| home.join("Library/Application Support"))
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|dir| dir.is_absolute())
            .or_else(|| home().map(|home| home.join(".config")))
    };
    Some(base?.join(LAUNCHER_DIR_NAME))
}

/// A theme file name that is safe to join onto the themes folder: `name.makotheme`, plain characters only.
pub fn theme_id_valid(id: &str) -> bool {
    let extension = format!(".{THEME_FILE_EXTENSION}");
    id.len() > extension.len()
        && id.ends_with(&extension)
        && !id.starts_with('.')
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
        && !id.contains("..")
}

/// What the launcher's preferences say about the look.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Choice {
    /// The chosen theme's file name, `None` for the default look.
    pub theme: Option<String>,
    /// The launcher copies the game's colours instead of showing a theme.
    pub match_game: bool,
}

impl Choice {
    /// Reads the choice from the launcher's `preferences.json`. A missing or unreadable file is the default look.
    pub fn read(launcher_dir: &Path) -> Self {
        let mut bytes = Vec::new();
        let read = std::fs::File::open(launcher_dir.join(PREFERENCES_FILE))
            .and_then(|file| file.take(MAX_PREFERENCES_BYTES + 1).read_to_end(&mut bytes));
        if read.is_err() || bytes.len() as u64 > MAX_PREFERENCES_BYTES {
            return Self::default();
        }
        let Ok(root) = serde_json::from_slice::<Value>(&bytes) else {
            return Self::default();
        };
        Self {
            theme: root
                .get("launcher_theme")
                .and_then(Value::as_str)
                .filter(|id| theme_id_valid(id))
                .map(str::to_owned),
            match_game: root
                .get("match_game_theme")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        }
    }

    /// The `.makotheme` file the game should show, if the launcher shows a theme of its own: an installed theme or
    /// the old `launcher.makotheme`. `None` when the launcher shows the default look or matches the game.
    pub fn path(&self, launcher_dir: &Path) -> Option<PathBuf> {
        if self.match_game {
            return None;
        }
        let id = self.theme.as_deref()?;
        let installed = launcher_dir.join(THEMES_DIR).join(id);
        if installed.is_file() {
            return Some(installed);
        }
        let legacy = launcher_dir.join(id);
        (id == LEGACY_FILE && legacy.is_file()).then_some(legacy)
    }
}

/// The in-game HUD colours of the theme the game shows: the applied theme file (a plain name in `themes_dir`)
/// first, else the launcher's choice when "Launcher theme" is on. Reads the file once; never call it per frame.
/// Empty (everything as it is) without a theme or a `hud` block.
pub fn hud_colors(config: &ModConfig, themes_dir: Option<&Path>) -> HudColors {
    let path = match config.theme_file() {
        Some(name) => themes_dir.map(|dir| dir.join(name)),
        None if config.launcher_theme => {
            launcher_config_dir().and_then(|dir| Choice::read(&dir).path(&dir))
        }
        None => None,
    };
    path.and_then(|path| Theme::load_file(&path).ok())
        .and_then(|theme| theme.launcher().map(|launcher| launcher.hud))
        .unwrap_or_default()
}

/// What the theme watchers of the launcher and the game compare once a second: the choice, and the chosen file's
/// time and size. Reading it costs two small file reads, never a decode.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Watched {
    pub choice: Choice,
    pub file: Option<(Option<SystemTime>, u64)>,
}

impl Watched {
    pub fn read(launcher_dir: &Path) -> Self {
        let choice = Choice::read(launcher_dir);
        let file = choice
            .path(launcher_dir)
            .and_then(|path| std::fs::metadata(path).ok())
            .map(|meta| (meta.modified().ok(), meta.len()));
        Self { choice, file }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "mako-active-theme-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(THEMES_DIR)).unwrap();
        dir
    }

    #[test]
    fn the_chosen_theme_is_found_in_the_themes_folder() {
        let dir = dir();
        std::fs::write(
            dir.join(PREFERENCES_FILE),
            r#"{"launcher_theme": "sakura.makotheme", "match_game_theme": false, "other": 1}"#,
        )
        .unwrap();
        let choice = Choice::read(&dir);
        assert_eq!(choice.theme.as_deref(), Some("sakura.makotheme"));
        assert_eq!(choice.path(&dir), None, "no file yet");
        std::fs::write(dir.join(THEMES_DIR).join("sakura.makotheme"), b"x").unwrap();
        assert_eq!(
            choice.path(&dir),
            Some(dir.join(THEMES_DIR).join("sakura.makotheme"))
        );
        let matching = Choice {
            match_game: true,
            ..choice
        };
        assert_eq!(matching.path(&dir), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn junk_and_unsafe_names_are_the_default_look() {
        let dir = dir();
        assert_eq!(Choice::read(&dir), Choice::default());
        for text in [
            "not json",
            r#"{"launcher_theme": "../../etc/passwd.makotheme"}"#,
            r#"{"launcher_theme": "a/b.makotheme"}"#,
            r#"{"launcher_theme": 3}"#,
        ] {
            std::fs::write(dir.join(PREFERENCES_FILE), text).unwrap();
            assert_eq!(Choice::read(&dir).theme, None, "{text}");
        }
        std::fs::write(dir.join(LEGACY_FILE), b"x").unwrap();
        std::fs::write(
            dir.join(PREFERENCES_FILE),
            format!(r#"{{"launcher_theme": "{LEGACY_FILE}"}}"#),
        )
        .unwrap();
        assert_eq!(Choice::read(&dir).path(&dir), Some(dir.join(LEGACY_FILE)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_watch_sees_a_new_choice_and_a_rewritten_file() {
        let dir = dir();
        let empty = Watched::read(&dir);
        assert_eq!(empty, Watched::default());
        std::fs::write(dir.join(THEMES_DIR).join("a.makotheme"), b"one").unwrap();
        std::fs::write(
            dir.join(PREFERENCES_FILE),
            r#"{"launcher_theme": "a.makotheme"}"#,
        )
        .unwrap();
        let chosen = Watched::read(&dir);
        assert_ne!(chosen, empty);
        assert_eq!(chosen.file.map(|(_, len)| len), Some(3));
        // Saved again under the same name, with other bytes.
        std::fs::write(dir.join(THEMES_DIR).join("a.makotheme"), b"longer").unwrap();
        assert_ne!(Watched::read(&dir), chosen);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_hud_colours_come_from_the_applied_theme_file() {
        let dir = dir();
        let text = r##"{"theme_version":1,"name":"T","launcher":{"hud":{"crosshair":"#112233"}}}"##;
        let theme = Theme::from_json(text).unwrap();
        theme
            .save_file(&dir.join(THEMES_DIR).join("t.makotheme"))
            .unwrap();
        let mut config = ModConfig::default();
        let themes = dir.join(THEMES_DIR);
        // No file applied and the launcher theme off: nothing changes.
        config.launcher_theme = false;
        assert!(hud_colors(&config, Some(&themes)).is_empty());
        config.set_theme_file(Some("t.makotheme"));
        assert_eq!(hud_colors(&config, Some(&themes)).crosshair, Some(0x112233));
        // A missing file or folder is the vanilla HUD.
        config.set_theme_file(Some("missing.makotheme"));
        assert!(hud_colors(&config, Some(&themes)).is_empty());
        assert!(hud_colors(&config, None).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ids_are_plain_file_names() {
        assert!(theme_id_valid("sakura.makotheme"));
        for id in [
            "",
            ".makotheme",
            "../x.makotheme",
            "a/b.makotheme",
            "a.txt",
            ".h.makotheme",
            "a b.makotheme",
        ] {
            assert!(!theme_id_valid(id), "{id}");
        }
    }
}
