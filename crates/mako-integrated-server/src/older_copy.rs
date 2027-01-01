//! An older copy beside every file of a world, and the way back to it when the file is damaged.
//! Nothing here knows a file format: each world format brings the function that reads its files.
//!
//! The order of the steps matters. The computer may stop after any of them, and then the file, or
//! else its copy, must be there under the name that the next start looks for.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::save::{SaveError, write_atomic};

const MISSING: &str = "it is missing";
const COPY_BUFFER: usize = 1024 * 1024;
const MAX_PUT_ASIDE: u32 = 1000;

#[cfg(test)]
thread_local! {
    static STEPS_LEFT: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) };
}

/// Ends this thread with a panic before the step after the next `steps` ones, like a power cut.
#[cfg(test)]
pub(crate) fn stop_after(steps: Option<u32>) {
    STEPS_LEFT.set(steps);
}

/// Comes before everything that changes the disk, so that a test can stop there.
fn step() {
    #[cfg(test)]
    STEPS_LEFT.set(
        STEPS_LEFT
            .get()
            .map(|left| left.checked_sub(1).expect("the power is off")),
    );
}

#[cfg(test)]
thread_local! {
    static RENAMES_LEFT: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) };
}

/// Lets one rename fail, the one after the next `renames`, as if another program held the file.
#[cfg(test)]
pub(crate) fn fail_rename_after(renames: u32) {
    RENAMES_LEFT.set(Some(renames));
}

fn rename(from: &Path, to: &Path) -> io::Result<()> {
    step();
    #[cfg(test)]
    if let Some(left) = RENAMES_LEFT.get() {
        RENAMES_LEFT.set(left.checked_sub(1));
        if left == 0 {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
    }
    fs::rename(from, to)
}

fn beside(path: &Path, ending: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(ending);
    PathBuf::from(name)
}

pub(crate) fn older(path: &Path) -> PathBuf {
    beside(path, ".old")
}

/// For a file that is not there: without a copy it never was, with one it got lost.
pub(crate) fn never_written(path: &Path, what: &'static str) -> Result<(), SaveError> {
    if older(path).try_exists().map_err(SaveError::io(what))? {
        return Err(SaveError::damaged(what, MISSING));
    }
    Ok(())
}

pub(crate) fn is_up_to_date(path: &Path) -> bool {
    let (Ok(file), Ok(copy)) = (fs::metadata(path), fs::metadata(older(path))) else {
        return false;
    };
    let same_time = matches!((file.modified(), copy.modified()), (Ok(a), Ok(b)) if a == b);
    file.len() == copy.len() && same_time
}

/// Makes the older copy. The one from before stays until `check` could read the new one.
pub(crate) fn keep(
    path: &Path,
    what: &'static str,
    check: impl FnOnce(&Path) -> Result<(), SaveError>,
) -> Result<(), SaveError> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(SaveError::io(what)(error)),
    };
    let copy = older(path);
    with_temporary(&copy, |temp| {
        copy_synced(file, temp).map_err(SaveError::io(what))?;
        check(temp)?;
        rename(temp, &copy).map_err(SaveError::io(what))
    })
}

/// Removes a file that has nothing to keep. The copy goes first, or the next start would take the
/// file for a lost one. If the copy cannot go, `empty` is written: what was given up must not come back.
pub(crate) fn remove(path: &Path, what: &'static str, empty: &[u8]) -> Result<(), SaveError> {
    if let Err(error) = remove_file(&older(path)) {
        log::warn!("the older copy of the {what} cannot be removed: {error}");
        return write_atomic(path, empty, what);
    }
    remove_file(path).map_err(SaveError::io(what))
}

fn remove_file(path: &Path) -> io::Result<()> {
    step();
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Writes a file, and on a full disk once more in the room of its older copy. That one may only go
/// when the file itself is good.
pub(crate) fn write_in_its_room(
    path: &Path,
    check: impl FnOnce(&Path) -> Result<(), SaveError>,
    write: impl Fn() -> Result<(), SaveError>,
) -> Result<(), SaveError> {
    let result = write();
    let full = matches!(&result, Err(SaveError::Io { source, .. }) if is_full(source));
    let copy = older(path);
    if !full || !matches!(copy.try_exists(), Ok(true)) || check(path).is_err() {
        return result;
    }
    if let Err(error) = remove_file(&copy) {
        log::warn!("the older copy cannot make room for a save: {error}");
        return result;
    }
    log::warn!("the disk is full: an older copy made room for a save");
    write()
}

fn is_full(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded
    )
}

/// The next saves need room too: each file is written beside the old one.
pub(crate) fn leaves_room(free: Option<u64>, copy: u64, world: u64) -> bool {
    free.is_none_or(|free| free.saturating_sub(copy) >= world.saturating_mul(2))
}

/// Puts the older copy in the place of the damaged file, which is kept under another name.
pub(crate) fn restore(path: &Path, what: &'static str) -> Result<(), SaveError> {
    with_temporary(path, |temp| {
        File::open(older(path))
            .and_then(|copy| copy_synced(copy, temp))
            .map_err(SaveError::io(what))?;
        let aside = put_aside(path, path).map_err(SaveError::io(what))?;
        rename(temp, path).map_err(|error| {
            put_back(aside.as_deref(), path);
            SaveError::io(what)(error)
        })
    })
}

/// Lets the world open without the file. The file and its copy are kept under other names.
pub(crate) fn leave_out(path: &Path, what: &'static str) -> Result<(), SaveError> {
    let aside = put_aside(path, path).map_err(SaveError::io(what))?;
    put_aside(&older(path), path).map_err(|error| {
        put_back(aside.as_deref(), path);
        SaveError::io(what)(error)
    })?;
    Ok(())
}

fn with_temporary(
    path: &Path,
    work: impl FnOnce(&Path) -> Result<(), SaveError>,
) -> Result<(), SaveError> {
    let temp = beside(path, ".tmp");
    let result = work(&temp);
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

/// Not `io::copy`: on some Linux disks that lets both files share their blocks, and then damage to
/// one is damage to both. The copy gets the time of the file, so it tells from when its content is.
fn copy_synced(mut from: File, to: &Path) -> io::Result<()> {
    let modified = from.metadata()?.modified();
    step();
    let mut copy = File::create(to)?;
    step();
    let mut buffer = vec![0; COPY_BUFFER];
    loop {
        match from.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => copy.write_all(&buffer[..read])?,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    if let Ok(modified) = modified {
        let _ = copy.set_modified(modified);
    }
    step();
    copy.sync_all()
}

/// Renames `from` to the next free `.damaged` name of `path`. `None` if `from` is not there.
fn put_aside(from: &Path, path: &Path) -> io::Result<Option<PathBuf>> {
    let free = (0..MAX_PUT_ASIDE)
        .map(|number| match number {
            0 => beside(path, ".damaged"),
            _ => beside(path, &format!(".damaged-{number}")),
        })
        .find(|name| {
            matches!(name.symlink_metadata(), Err(error) if error.kind() == io::ErrorKind::NotFound)
        })
        .ok_or(io::ErrorKind::AlreadyExists)?;
    match rename(from, &free) {
        Ok(()) => Ok(Some(free)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn put_back(aside: Option<&Path>, path: &Path) {
    if let Some(aside) = aside
        && let Err(error) = rename(aside, path)
    {
        log::warn!("cannot give {} its name back: {error}", aside.display());
    }
}

/// What is in a file, in words for the player.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Loss {
    /// What the older copy takes back in time.
    pub back: &'static str,
    pub without: Without,
}

/// What the player loses who opens the world without the file.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Without {
    /// The world does not open without it.
    Never,
    /// Only a missing file can be left out: an older Mako deletes it when nothing is changed any
    /// more, and does not know the copy.
    IfMissing(&'static str),
    Always(&'static str),
}

/// Why there is no older copy to use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NoCopy {
    /// There is none, or it is damaged too.
    Gone,
    /// It may be good. Nothing is asked then, because without it the player would choose wrong.
    OutOfReach(&'static str),
}

impl NoCopy {
    fn text(self) -> &'static str {
        match self {
            Self::Gone => "There is no older copy.",
            Self::OutOfReach(why) => why,
        }
    }
}

impl From<SaveError> for NoCopy {
    fn from(error: SaveError) -> Self {
        match error {
            SaveError::Newer { .. } => Self::OutOfReach("Its older copy is from a newer Mako."),
            SaveError::Unknown { .. } => Self::OutOfReach("Its older copy has an unknown format."),
            SaveError::Io { source, .. } if is_in_use(&source) => {
                Self::OutOfReach("Another program uses its older copy.")
            }
            SaveError::Io { source, .. }
                if source.kind() != io::ErrorKind::NotFound && !is_disk_failure(&source) =>
            {
                Self::OutOfReach("Its older copy cannot be accessed.")
            }
            _ => Self::Gone,
        }
    }
}

fn is_in_use(error: &io::Error) -> bool {
    const SHARING_VIOLATION: i32 = 32;
    const LOCK_VIOLATION: i32 = 33;
    let held = cfg!(windows)
        && matches!(
            error.raw_os_error(),
            Some(SHARING_VIOLATION | LOCK_VIOLATION)
        );
    held || error.kind() == io::ErrorKind::ResourceBusy
}

fn is_disk_failure(error: &io::Error) -> bool {
    const ERROR_CRC: i32 = 23;
    const ERROR_FILE_CORRUPT: i32 = 1392;
    const EIO: i32 = 5;
    match error.raw_os_error() {
        Some(code) if cfg!(windows) => matches!(code, ERROR_CRC | ERROR_FILE_CORRUPT),
        Some(code) => code == EIO,
        None => false,
    }
}

/// Which file is damaged and why. A disk that cannot read a file any more has damaged it too.
pub(crate) fn damage_in(error: &SaveError) -> Option<(&'static str, &'static str)> {
    match error {
        SaveError::Damaged { what, reason } => Some((what, reason)),
        SaveError::Io { what, source } if is_disk_failure(source) => {
            Some((what, "the disk cannot read it"))
        }
        _ => None,
    }
}

fn is_missing(path: &Path) -> bool {
    matches!(path.try_exists(), Ok(false))
}

fn copy_time(path: &Path) -> Option<SystemTime> {
    fs::metadata(older(path))
        .and_then(|copy| copy.modified())
        .ok()
}

/// What to ask the player about a damaged file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Damage {
    path: PathBuf,
    what: &'static str,
    reason: &'static str,
    missing: bool,
    copy_time: Option<SystemTime>,
    copy: Result<(), NoCopy>,
    back: &'static str,
    without: Option<&'static str>,
}

impl Damage {
    pub(crate) fn new(
        path: &Path,
        (what, reason): (&'static str, &'static str),
        loss: Loss,
        check: impl FnOnce(&Path) -> Result<(), SaveError>,
    ) -> Self {
        let copy_time = copy_time(path);
        let copy = check(&older(path)).map_err(NoCopy::from);
        let missing = is_missing(path);
        let without = match loss.without {
            _ if matches!(copy, Err(NoCopy::OutOfReach(_))) => None,
            Without::Never => None,
            Without::IfMissing(lost) => missing.then_some(lost),
            Without::Always(lost) => (missing || copy.is_err()).then_some(lost),
        };
        Self {
            path: path.into(),
            what,
            reason,
            missing,
            copy_time,
            copy,
            back: loss.back,
            without,
        }
    }

    /// The damaged file.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Neither the file nor its copy came or went since the player was asked. Then the copy does not
    /// have to be read again, which takes seconds for a large world.
    pub(crate) fn is_as_asked(&self) -> bool {
        self.missing == is_missing(&self.path) && self.copy_time == copy_time(&self.path)
    }

    /// There is an older copy, and it can be read.
    pub fn has_older_copy(&self) -> bool {
        self.copy.is_ok()
    }

    /// What is lost when the world opens without the file. `None` if it cannot.
    pub fn without(&self) -> Option<&'static str> {
        self.without
    }

    pub fn has_a_way_out(&self) -> bool {
        self.has_older_copy() || self.without.is_some()
    }

    /// The text of the question. What `without` says belongs beside its button if there is a copy.
    pub fn lines(&self, date: impl FnOnce(SystemTime) -> String) -> Vec<String> {
        let mut lines = vec![format!("The {} is damaged: {}.", self.what, self.reason)];
        match self.copy {
            Ok(()) => {
                let from = date(self.copy_time.unwrap_or(SystemTime::UNIX_EPOCH));
                lines.push(format!("Mako kept an older copy of it from {from}."));
                lines.push(self.back.into());
            }
            Err(why) => {
                lines.push(why.text().into());
                lines.extend(self.without.map(String::from));
            }
        }
        if !self.missing || self.copy.is_err() {
            lines.push("The damaged file stays in the world's folder.".into());
        }
        lines
    }

    /// The message when there is nothing to ask.
    pub fn no_way_out(&self) -> String {
        let why = self.copy.err().map_or("", NoCopy::text);
        format!("The {} is damaged: {}. {why}", self.what, self.reason)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn error(kind: io::ErrorKind) -> SaveError {
        SaveError::io("tile file")(kind.into())
    }

    #[test]
    fn a_full_disk_takes_the_room_of_the_copy_only_from_a_good_file() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("tiles.json");
        let copy = older(&path);
        let good = |_: &Path| Ok(());
        let damaged = |_: &Path| Err(SaveError::damaged("tile file", "it cannot be read"));
        let tries = std::cell::Cell::new(0);
        let full_once = || {
            tries.set(tries.get() + 1);
            match tries.get() {
                1 => Err(error(io::ErrorKind::StorageFull)),
                _ => Ok(()),
            }
        };
        fs::write(&copy, b"older").expect("write");
        assert!(write_in_its_room(&path, damaged, full_once).is_err());
        assert!(copy.exists() && tries.get() == 1);

        tries.set(0);
        let denied = || Err(error(io::ErrorKind::PermissionDenied));
        assert!(write_in_its_room(&path, good, denied).is_err());
        assert!(copy.exists());

        write_in_its_room(&path, good, full_once).expect("the second try");
        assert!(!copy.exists() && tries.get() == 2);

        tries.set(0);
        assert!(write_in_its_room(&path, good, full_once).is_err());
        assert_eq!(tries.get(), 1, "there is no room to win without a copy");
    }

    #[test]
    fn a_copy_leaves_twice_the_room_of_the_world() {
        assert!(leaves_room(Some(300), 100, 100));
        assert!(!leaves_room(Some(299), 100, 100));
        assert!(leaves_room(None, 100, 100), "a system that does not say");
    }

    #[test]
    fn a_disk_that_cannot_read_a_file_has_damaged_it() {
        let codes: &[i32] = if cfg!(windows) { &[23, 1392] } else { &[5] };
        for &code in codes {
            let error = SaveError::io("tile file")(io::Error::from_raw_os_error(code));
            let damage = Some(("tile file", "the disk cannot read it"));
            assert_eq!(damage_in(&error), damage);
            assert_eq!(NoCopy::from(error), NoCopy::Gone);
        }
        assert_eq!(damage_in(&error(io::ErrorKind::PermissionDenied)), None);
        let held = NoCopy::from(error(io::ErrorKind::PermissionDenied));
        assert!(matches!(held, NoCopy::OutOfReach(_)));
        let gone = NoCopy::from(error(io::ErrorKind::NotFound));
        assert_eq!(gone, NoCopy::Gone);
    }
}
