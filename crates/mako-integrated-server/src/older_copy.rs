//! An older copy beside every file of a world.
//! Nothing here knows a file format: each world format brings the function that reads its files.
//!
//! The order of the steps matters. The computer may stop after any of them, and then the file, or
//! else its copy, must be there under the name that the next start looks for.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use crate::save::{SaveError, write_atomic};

const COPY_BUFFER: usize = 1024 * 1024;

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

fn rename(from: &Path, to: &Path) -> io::Result<()> {
    step();
    fs::rename(from, to)
}

fn beside(path: &Path, ending: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(ending);
    PathBuf::from(name)
}

fn older(path: &Path) -> PathBuf {
    beside(path, ".old")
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
}
