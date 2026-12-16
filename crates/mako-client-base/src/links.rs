use std::ffi::OsStr;
use std::io;
use std::path::Path;
use std::process::{Command, Stdio};

const MAX_URL_CHARS: usize = 2048;

pub fn is_allowed(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    (lower.starts_with("http://") || lower.starts_with("https://"))
        && url.chars().count() <= MAX_URL_CHARS
        && !url.chars().any(|c| c.is_control() || c.is_whitespace())
}

fn opener(target: &OsStr) -> Command {
    if cfg!(windows) {
        let mut command = Command::new("rundll32");
        command.arg("url.dll,FileProtocolHandler").arg(target);
        command
    } else if cfg!(target_os = "macos") {
        let mut command = Command::new("open");
        command.arg(target);
        command
    } else {
        let mut command = Command::new("xdg-open");
        command.arg(target);
        command
    }
}

pub fn open(url: &str) -> io::Result<()> {
    if !is_allowed(url) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "only http and https links can be opened",
        ));
    }
    spawn_opener(OsStr::new(url))
}

pub fn open_file(path: &Path) -> io::Result<()> {
    if !path.is_absolute() || !path.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "the file does not exist",
        ));
    }
    spawn_opener(path.as_os_str())
}

fn spawn_opener(target: &OsStr) -> io::Result<()> {
    let mut child = opener(target)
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
    use super::*;

    #[test]
    fn only_plain_web_links_are_allowed() {
        assert!(is_allowed("https://example.com/path?q=1"));
        assert!(is_allowed("HTTP://example.com"));
        assert!(!is_allowed("file:///etc/passwd"));
        assert!(!is_allowed("javascript:alert(1)"));
        assert!(!is_allowed("ftp://example.com"));
        assert!(!is_allowed("https://exa mple.com"));
        assert!(!is_allowed("https://example.com\n--evil"));
        assert!(!is_allowed("-h"));
        assert!(!is_allowed(&format!("https://{}", "a".repeat(3000))));
        assert!(open("file:///x").is_err());
    }

    #[test]
    fn only_existing_absolute_files_can_be_opened() {
        assert!(open_file(Path::new("relative.png")).is_err());
        let missing = std::env::temp_dir().join("mako-open-missing-file.png");
        assert!(open_file(&missing).is_err());
        assert!(open_file(&std::env::temp_dir()).is_err());
    }
}
