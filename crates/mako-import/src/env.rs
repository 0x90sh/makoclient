use std::ffi::OsString;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default)]
pub struct Env {
    pub home: Option<PathBuf>,
    pub appdata: Option<PathBuf>,
    pub minecraft_dir: Option<PathBuf>,
    pub launcher_minecraft_dir: Option<PathBuf>,
}

impl Env {
    pub fn from_process() -> Self {
        Self::from_vars(|key| std::env::var_os(key))
    }

    pub fn from_vars(get: impl Fn(&str) -> Option<OsString>) -> Self {
        let path = |key: &str| get(key).filter(|v| !v.is_empty()).map(PathBuf::from);
        let home = if cfg!(windows) {
            path("USERPROFILE").or_else(|| path("HOME"))
        } else {
            path("HOME").or_else(|| path("USERPROFILE"))
        };
        Self {
            home,
            appdata: path("APPDATA"),
            minecraft_dir: path("MAKO_MINECRAFT_DIR"),
            launcher_minecraft_dir: None,
        }
    }

    pub(crate) fn config_base(&self) -> Option<&Path> {
        if cfg!(windows) {
            self.appdata.as_deref()
        } else {
            self.home.as_deref()
        }
    }

    pub(crate) fn standard_minecraft(&self) -> Option<PathBuf> {
        self.config_base().map(|base| base.join(".minecraft"))
    }

    pub(crate) fn vanilla_minecraft(&self) -> Option<PathBuf> {
        let candidates = [
            self.minecraft_dir.clone(),
            self.standard_minecraft(),
            self.launcher_minecraft_dir.clone(),
        ];
        candidates
            .iter()
            .flatten()
            .find(|dir| dir.join("options.txt").is_file())
            .cloned()
            .or_else(|| candidates.into_iter().flatten().next())
    }
}
