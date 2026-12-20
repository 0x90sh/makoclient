use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, PipeReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

pub const LIMIT: u64 = 4 * 1024 * 1024;
const MAX_LINE: u64 = 64 * 1024;

pub struct ClientLog {
    path: PathBuf,
    file: File,
    written: u64,
    limit: u64,
}

fn previous(path: &Path) -> PathBuf {
    path.with_extension("1.log")
}

fn remove_if_exists(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

impl ClientLog {
    pub fn create(path: &Path, limit: u64) -> io::Result<Self> {
        if path.exists() {
            remove_if_exists(&previous(path))?;
            fs::rename(path, previous(path))?;
        }
        Ok(Self {
            path: path.to_path_buf(),
            file: File::create(path)?,
            written: 0,
            limit,
        })
    }

    fn rotate(&mut self) -> io::Result<()> {
        remove_if_exists(&previous(&self.path))?;
        fs::rename(&self.path, previous(&self.path))?;
        self.file = File::create(&self.path)?;
        self.written = 0;
        Ok(())
    }

    pub fn write_text(&mut self, text: &str) -> io::Result<()> {
        let redacted = mako_auth::redact(text);
        let bytes = redacted.as_bytes();
        if self.written > 0 && self.written + bytes.len() as u64 > self.limit {
            self.rotate()?;
        }
        self.file.write_all(bytes)?;
        self.file.flush()?;
        self.written += bytes.len() as u64;
        Ok(())
    }
}

pub fn pump(reader: PipeReader, mut log: ClientLog) {
    let mut reader = BufReader::new(reader);
    let mut line = Vec::new();
    loop {
        line.clear();
        match reader.by_ref().take(MAX_LINE).read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {
                if log.write_text(&String::from_utf8_lossy(&line)).is_err() {
                    break;
                }
            }
        }
    }
}

/// The size of a log file and when it last changed, so a viewer can skip reading a log that did not change.
pub fn stamp(path: &Path) -> Option<(u64, std::time::SystemTime)> {
    let meta = fs::metadata(path).ok()?;
    Some((meta.len(), meta.modified().ok()?))
}

/// The last `limit` bytes of a log as text. When the start is cut, the cut first line is left out, so the view
/// starts on a whole line.
pub fn tail(path: &Path, limit: u64) -> io::Result<String> {
    let mut file = File::open(path)?;
    let length = file.metadata()?.len();
    let start = length.saturating_sub(limit);
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = Vec::new();
    file.take(limit).read_to_end(&mut bytes)?;
    let mut from = 0;
    if start > 0
        && let Some(newline) = bytes.iter().position(|&byte| byte == b'\n')
    {
        from = newline + 1;
    }
    Ok(String::from_utf8_lossy(&bytes[from..]).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_previous_run_is_kept_as_client_1_log() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("client.log");
        fs::write(&path, "old run").unwrap();
        let mut log = ClientLog::create(&path, 1024).unwrap();
        log.write_text("new run\n").unwrap();
        assert_eq!(fs::read_to_string(previous(&path)).unwrap(), "old run");
        assert_eq!(fs::read_to_string(&path).unwrap(), "new run\n");
    }

    #[test]
    fn the_current_run_is_capped_and_rotated() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("client.log");
        let mut log = ClientLog::create(&path, 100).unwrap();
        for index in 0..50 {
            log.write_text(&format!("line {index:03}\n")).unwrap();
        }
        let expected: String = (33..44).map(|index| format!("line {index:03}\n")).collect();
        assert_eq!(fs::read_to_string(previous(&path)).unwrap(), expected);
        let current: String = (44..50).map(|index| format!("line {index:03}\n")).collect();
        assert_eq!(fs::read_to_string(&path).unwrap(), current);
    }

    #[test]
    fn tokens_never_reach_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("client.log");
        let mut log = ClientLog::create(&path, LIMIT).unwrap();
        log.write_text("join accessToken=SECRET-VALUE ok\n")
            .unwrap();
        log.write_text("bearer eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.c2ln\n")
            .unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(!text.contains("SECRET-VALUE"));
        assert!(!text.contains("eyJhbGci"));
        assert!(text.contains("[redacted]"));
    }

    #[test]
    fn the_pump_writes_every_line_and_stops_at_the_end_of_the_pipe() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("client.log");
        let (reader, mut writer) = std::io::pipe().unwrap();
        let log = ClientLog::create(&path, LIMIT).unwrap();
        let worker = std::thread::spawn(move || pump(reader, log));
        writer
            .write_all(b"first\nsecond refresh_token=ABC\n")
            .unwrap();
        drop(writer);
        worker.join().unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert_eq!(text, "first\nsecond refresh_token=[redacted]\n");
    }

    #[test]
    fn the_tail_starts_on_a_whole_line() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("client.log");
        fs::write(&path, "first line\nsecond\nthird\n").unwrap();
        assert_eq!(tail(&path, 1024).unwrap(), "first line\nsecond\nthird\n");
        assert_eq!(tail(&path, 14).unwrap(), "second\nthird\n");
        assert_eq!(tail(&path, 13).unwrap(), "third\n");
        assert!(tail(&dir.path().join("none.log"), 16).is_err());
        assert_eq!(stamp(&path).map(|(len, _)| len), Some(24));
        assert_eq!(stamp(&dir.path().join("none.log")), None);
    }
}
