use std::ffi::OsStr;
use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::SystemTime;

const MAX_REPORT_BYTES: u64 = 256 * 1024;
const REPORTS_DIR: &str = "crash-reports";

pub fn client_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("MAKO_CONFIG_DIR").filter(|dir| !dir.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        if cfg!(target_os = "macos") {
            home.map(|home| home.join("Library/Application Support"))
        } else {
            std::env::var_os("XDG_CONFIG_HOME")
                .filter(|dir| !dir.is_empty())
                .map(PathBuf::from)
                .or_else(|| home.map(|home| home.join(".config")))
        }
    };
    base.map(|base| base.join("mako-client"))
}

pub fn reports_dir() -> Option<PathBuf> {
    client_dir().map(|dir| dir.join(REPORTS_DIR))
}

pub fn latest_report(dir: &Path, since: SystemTime) -> Option<PathBuf> {
    std::fs::read_dir(dir)
        .ok()?
        .filter_map(Result::ok)
        .filter(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            name.starts_with("crash-") && name.ends_with(".txt")
        })
        .filter_map(|entry| {
            let modified = entry.metadata().ok()?.modified().ok()?;
            (modified >= since).then(|| (modified, entry.path()))
        })
        .max_by_key(|(modified, _)| *modified)
        .map(|(_, path)| path)
}

pub fn read_report(path: &Path) -> io::Result<String> {
    let mut bytes = Vec::new();
    File::open(path)?
        .take(MAX_REPORT_BYTES)
        .read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn opener(target: &OsStr) -> Command {
    let mut command = if cfg!(windows) {
        let mut command = Command::new("rundll32");
        command.arg("url.dll,FileProtocolHandler");
        command
    } else if cfg!(target_os = "macos") {
        Command::new("open")
    } else {
        Command::new("xdg-open")
    };
    command.arg(target);
    command
}

pub fn open_report(path: &Path) -> io::Result<()> {
    if !path.is_absolute() || !path.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "The crash report file does not exist.",
        ));
    }
    let mut child = opener(path.as_os_str())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// Opens a folder in the system's file manager.
pub fn open_folder(path: &Path) -> io::Result<()> {
    if !path.is_absolute() || !path.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "The folder does not exist.",
        ));
    }
    let mut child = opener(path.as_os_str())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn the_newest_report_after_the_start_is_found() {
        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join("crash-old-client.txt");
        std::fs::write(&old, "old").unwrap();
        let since = SystemTime::now() + Duration::from_secs(5);
        assert_eq!(latest_report(dir.path(), since), None);
        let since = SystemTime::now() - Duration::from_secs(60);
        std::fs::write(dir.path().join("notes.txt"), "x").unwrap();
        assert_eq!(latest_report(dir.path(), since), Some(old));
    }

    #[test]
    fn a_missing_folder_has_no_report() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            latest_report(&dir.path().join("none"), SystemTime::UNIX_EPOCH),
            None
        );
    }

    #[test]
    fn a_huge_report_is_read_only_up_to_the_limit() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("crash-big-client.txt");
        std::fs::write(&path, vec![b'x'; 1024 * 1024]).unwrap();
        assert_eq!(read_report(&path).unwrap().len() as u64, MAX_REPORT_BYTES);
    }

    #[test]
    fn only_an_existing_absolute_file_can_be_opened() {
        assert!(open_report(Path::new("relative.txt")).is_err());
        let dir = tempfile::tempdir().unwrap();
        assert!(open_report(&dir.path().join("none.txt")).is_err());
        assert!(open_folder(Path::new("relative")).is_err());
        assert!(open_folder(&dir.path().join("none")).is_err());
    }
}
