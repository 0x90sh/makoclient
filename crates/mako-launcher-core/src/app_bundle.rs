//! Replacing the whole `.app` on macOS. A code signature covers the complete bundle, so nothing inside it is ever
//! changed: the new app is unpacked next to the old one, checked, and then exchanged with it in one step. The old
//! app stays in the work folder until the new launcher has shown its window; otherwise the next start undoes it.

use std::ffi::{OsStr, OsString};
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;

use flate2::read::GzDecoder;
use rustix::fs::{Access, CWD, RenameFlags};
use rustix::io::Errno;
use serde::{Deserialize, Serialize};
use tar::EntryType;
use thiserror::Error;

const PROGRAMS: &str = "Contents/MacOS";
const CLIENT: &str = "mako-client";
const UNPACK: &str = "unpack";
/// The new app before the exchange, the old one after it.
const OTHER: &str = "app";
const JOURNAL: &str = "journal.json";
const FAILED: &str = "failed-version";
const MAX_SMALL_FILE: u64 = 4096;
const MAX_ENTRIES: usize = 4096;
const MAX_UNPACKED_BYTES: u64 = 2 * 1024 * 1024 * 1024;

#[derive(Debug, Error)]
pub enum AppError {
    #[error("the app archive is not valid: {0}")]
    Invalid(String),
    #[error("the code signature is not valid: {0}")]
    Signature(String),
    #[error("disk error: {0}")]
    Io(#[from] io::Error),
}

fn invalid(what: impl Into<String>) -> AppError {
    AppError::Invalid(what.into())
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum State {
    /// The new app is in place but has not run yet.
    Installed,
    /// The new launcher started and has not shown its window yet.
    Starting,
}

#[derive(Debug, Deserialize, Serialize)]
struct Journal {
    to: String,
    state: State,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Resumed {
    Nothing,
    /// This is the first start of a new version.
    Starting,
    /// The new version never showed its window; the old app is back in place and has to be opened.
    RolledBack,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppBundle {
    root: PathBuf,
    launcher: OsString,
}

impl AppBundle {
    /// The app this launcher runs from, at the place the player keeps it.
    pub fn current() -> Option<Self> {
        static CURRENT: OnceLock<Option<AppBundle>> = OnceLock::new();
        CURRENT
            .get_or_init(|| {
                let exe = fs::canonicalize(std::env::current_exe().ok()?).ok()?;
                Self::from_exe(&exe, mount_table).filter(|app| app.executable().is_file())
            })
            .clone()
    }

    /// `mounts` gives the output of `mount`. It is only asked for an app that macOS runs from a random read-only
    /// folder (App Translocation), to find out where the app really is.
    pub fn from_exe(exe: &Path, mounts: impl FnOnce() -> Option<String>) -> Option<Self> {
        let launcher = exe.file_name()?.to_owned();
        let programs = exe.parent().filter(|dir| dir.ends_with(PROGRAMS))?;
        let root = programs.parent()?.parent()?;
        if root.extension() != Some(OsStr::new("app")) {
            return None;
        }
        let translocated = root
            .components()
            .any(|part| part.as_os_str() == "AppTranslocation");
        let root = if translocated {
            original_place(&mounts()?, root)?
        } else {
            root.to_path_buf()
        };
        Some(Self { root, launcher })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn executable(&self) -> PathBuf {
        self.root.join(PROGRAMS).join(&self.launcher)
    }

    /// False on a disk image and where this user may not change the app.
    pub fn replaceable(&self) -> bool {
        let writable = |path: &Path| rustix::fs::access(path, Access::WRITE_OK).is_ok();
        self.root.parent().is_some_and(writable) && writable(&self.root)
    }

    /// Next to the app: the exchange only works inside one volume.
    fn work(&self) -> PathBuf {
        let mut name = OsString::from(".");
        name.push(self.root.file_name().unwrap_or_default());
        name.push(".update");
        self.root.with_file_name(name)
    }

    /// Puts the app from a verified `.app.tar.gz` in the place of this one. `verify` checks its code signature
    /// before anything is exchanged. A failure leaves the installed app as it was.
    pub fn install(
        &self,
        version: &str,
        archive: &[u8],
        verify: impl FnOnce(&Path) -> Result<(), AppError>,
    ) -> Result<(), AppError> {
        self.clean()?;
        let work = self.work();
        create_private(&work)?;
        let result = self.replace(&work, version, archive, verify);
        if result.is_err() {
            let _ = self.clean();
        }
        result
    }

    fn replace(
        &self,
        work: &Path,
        version: &str,
        archive: &[u8],
        verify: impl FnOnce(&Path) -> Result<(), AppError>,
    ) -> Result<(), AppError> {
        let folder = work.join(UNPACK);
        create_private(&folder)?;
        let unpacked = unpack(archive, &folder)?;
        self.check(&unpacked)?;
        verify(&unpacked)?;
        let next = work.join(OTHER);
        fs::rename(&unpacked, &next)?;
        write_journal(work, version, State::Installed)?;
        exchange(&next, &self.root)?;
        let _ = remove(&folder);
        Ok(())
    }

    /// The launcher and the client have to be where this version looks for them.
    fn check(&self, app: &Path) -> Result<(), AppError> {
        if !app.join("Contents/Info.plist").is_file() {
            return Err(invalid("no Info.plist"));
        }
        for program in [self.launcher.as_os_str(), OsStr::new(CLIENT)] {
            let path = app.join(PROGRAMS).join(program);
            let runs = fs::symlink_metadata(&path)
                .is_ok_and(|file| file.is_file() && file.permissions().mode() & 0o111 != 0);
            if !runs || !is_mach_o(&path)? {
                return Err(invalid(format!("no program {}", program.display())));
            }
        }
        Ok(())
    }

    /// Call at every start, before the window opens.
    pub fn resume(&self, version: &str) -> Result<Resumed, AppError> {
        let work = self.work();
        if self.failed_version().as_deref() == Some(version) {
            remove(&work.join(FAILED))?;
        }
        match read_journal(&work) {
            Some(journal) if journal.to == version => match journal.state {
                State::Installed => {
                    write_journal(&work, version, State::Starting)?;
                    Ok(Resumed::Starting)
                }
                State::Starting => {
                    self.undo()?;
                    Ok(Resumed::RolledBack)
                }
            },
            _ => {
                self.clean()?;
                Ok(Resumed::Nothing)
            }
        }
    }

    /// Puts the app from before the last update back, unless that update was confirmed. False when there is none.
    pub fn undo(&self) -> Result<bool, AppError> {
        let work = self.work();
        let Some(journal) = read_journal(&work) else {
            return Ok(false);
        };
        let old = work.join(OTHER);
        if !old.join(PROGRAMS).join(&self.launcher).is_file() {
            return Err(invalid("the app from before the update is gone"));
        }
        write_file(&work, FAILED, journal.to.as_bytes())?;
        exchange(&old, &self.root)?;
        let _ = self.clean();
        Ok(true)
    }

    /// The new version works: the old app goes away.
    pub fn confirm(&self, version: &str) -> io::Result<()> {
        let work = self.work();
        let starting = read_journal(&work)
            .is_some_and(|journal| journal.to == version && journal.state == State::Starting);
        if !starting {
            return Ok(());
        }
        remove(&work.join(JOURNAL))?;
        remove(&work)
    }

    /// The version whose first start failed. It is not installed again by itself.
    pub fn failed_version(&self) -> Option<String> {
        let text = String::from_utf8(read_small(&self.work().join(FAILED))?).ok()?;
        semver::Version::parse(text.trim())
            .ok()
            .map(|version| version.to_string())
    }

    /// Removes everything but the failed version. The journal goes first: without it nothing is undone.
    fn clean(&self) -> io::Result<()> {
        let work = self.work();
        remove(&work.join(JOURNAL))?;
        remove(&work.join(OTHER))?;
        remove(&work.join(UNPACK))?;
        match fs::remove_dir(&work) {
            Err(error)
                if !matches!(
                    error.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::DirectoryNotEmpty
                ) =>
            {
                Err(error)
            }
            _ => Ok(()),
        }
    }

    /// Opens the app as Finder does. An error means that macOS refused to start it.
    pub fn open(&self, args: &[OsString]) -> io::Result<()> {
        let mut command = Command::new("/usr/bin/open");
        command.arg("-n").arg(&self.root);
        if !args.is_empty() {
            command.arg("--args").args(args);
        }
        let output = command.stdin(Stdio::null()).output()?;
        if output.status.success() {
            Ok(())
        } else {
            Err(io::Error::other(message(&output.stderr)))
        }
    }
}

/// `codesign` ships with macOS. Apple silicon kills a program whose signature is broken, so a damaged app must not
/// take the place of a working one.
pub fn verify_signature(app: &Path) -> Result<(), AppError> {
    let output = Command::new("/usr/bin/codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(app)
        .stdin(Stdio::null())
        .output()?;
    if output.status.success() {
        Ok(())
    } else {
        Err(AppError::Signature(message(&output.stderr)))
    }
}

fn message(stderr: &[u8]) -> String {
    String::from_utf8_lossy(stderr).trim().to_owned()
}

fn mount_table() -> Option<String> {
    let output = Command::new("/sbin/mount")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    String::from_utf8(output.stdout).ok()
}

/// App Translocation mounts the real app, or its folder, at the random place: `<real> on <place> (nullfs, …)`.
fn original_place(mounts: &str, root: &Path) -> Option<PathBuf> {
    mounts.lines().find_map(|line| {
        let (places, options) = line.rsplit_once(" (")?;
        if !options.starts_with("nullfs") {
            return None;
        }
        places.match_indices(" on ").find_map(|(at, separator)| {
            let place = Path::new(&places[at + separator.len()..]);
            if !place.is_absolute() || !root.starts_with(place) {
                return None;
            }
            let real = Path::new(&places[..at]);
            let name = root.file_name()?;
            Some(if real.file_name() == Some(name) {
                real.to_path_buf()
            } else {
                real.join(name)
            })
        })
    })
}

fn create_private(dir: &Path) -> io::Result<()> {
    match DirBuilder::new().mode(0o700).create(dir) {
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            if fs::symlink_metadata(dir)?.is_dir() {
                Ok(())
            } else {
                Err(error)
            }
        }
        result => result,
    }
}

fn remove(path: &Path) -> io::Result<()> {
    let result = match fs::symlink_metadata(path) {
        Ok(found) if found.is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
        Err(error) => Err(error),
    };
    match result {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

fn write_file(dir: &Path, name: &str, bytes: &[u8]) -> io::Result<()> {
    let temp = dir.join(format!("{name}.tmp"));
    let mut file = File::create(&temp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    fs::rename(&temp, dir.join(name))
}

fn read_small(path: &Path) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)
        .ok()?
        .take(MAX_SMALL_FILE)
        .read_to_end(&mut bytes)
        .ok()?;
    Some(bytes)
}

fn write_journal(work: &Path, version: &str, state: State) -> io::Result<()> {
    let journal = Journal {
        to: version.to_owned(),
        state,
    };
    let bytes = serde_json::to_vec(&journal).map_err(io::Error::other)?;
    write_file(work, JOURNAL, &bytes)
}

fn read_journal(work: &Path) -> Option<Journal> {
    serde_json::from_slice(&read_small(&work.join(JOURNAL))?).ok()
}

fn is_mach_o(path: &Path) -> io::Result<bool> {
    let mut magic = [0; 4];
    match File::open(path)?.read_exact(&mut magic) {
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(false),
        result => result?,
    }
    // Universal, universal with 64-bit offsets, and a single 64-bit architecture.
    Ok(matches!(
        magic,
        [0xca, 0xfe, 0xba, 0xbe | 0xbf] | [0xcf, 0xfa, 0xed, 0xfe]
    ))
}

/// Swaps two folders in one step. Volumes without that (HFS+) get two renames.
fn exchange(other: &Path, installed: &Path) -> io::Result<()> {
    match rustix::fs::renameat_with(CWD, other, CWD, installed, RenameFlags::EXCHANGE) {
        Ok(()) => Ok(()),
        Err(error) if [Errno::NOTSUP, Errno::INVAL, Errno::NOSYS].contains(&error) => {
            exchange_in_steps(other, installed)
        }
        Err(error) => Err(error.into()),
    }
}

fn exchange_in_steps(other: &Path, installed: &Path) -> io::Result<()> {
    let aside = other.with_extension("aside");
    remove(&aside)?;
    fs::rename(installed, &aside)?;
    if let Err(error) = fs::rename(other, installed) {
        fs::rename(&aside, installed)?;
        return Err(error);
    }
    let _ = fs::rename(&aside, other);
    Ok(())
}

/// Unpacks one `Name.app` into the empty folder `into`. Only plain files and folders are taken, so nothing can
/// point or land outside of it.
fn unpack(archive: &[u8], into: &Path) -> Result<PathBuf, AppError> {
    let mut archive = tar::Archive::new(GzDecoder::new(archive).take(MAX_UNPACKED_BYTES));
    let mut app: Option<OsString> = None;
    for (count, entry) in archive.entries()?.enumerate() {
        let mut entry = entry?;
        if count >= MAX_ENTRIES {
            return Err(invalid("too many files"));
        }
        let kind = entry.header().entry_type();
        if kind == EntryType::XGlobalHeader {
            continue;
        }
        let path = plain_path(&entry.path()?)?;
        let Some(top) = path.iter().next() else {
            continue;
        };
        if Path::new(top).extension() != Some(OsStr::new("app"))
            || app.as_deref().is_some_and(|app| app != top)
        {
            return Err(invalid("not exactly one app"));
        }
        app.get_or_insert_with(|| top.to_owned());
        let target = into.join(&path);
        match kind {
            EntryType::Directory => {
                fs::create_dir_all(&target)?;
                fs::set_permissions(&target, fs::Permissions::from_mode(0o755))?;
            }
            EntryType::Regular => {
                let runs = entry.header().mode()? & 0o111 != 0;
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent)?;
                }
                let mut file = OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .mode(0o600)
                    .open(&target)?;
                io::copy(&mut entry, &mut file)?;
                file.set_permissions(fs::Permissions::from_mode(if runs { 0o755 } else { 0o644 }))?;
                file.sync_all()?;
            }
            _ => return Err(invalid(format!("{} is not a plain file", path.display()))),
        }
    }
    app.map(|name| into.join(name))
        .ok_or_else(|| invalid("no app"))
}

fn plain_path(path: &Path) -> Result<PathBuf, AppError> {
    let mut plain = PathBuf::new();
    for part in path.components() {
        match part {
            Component::Normal(name) => plain.push(name),
            Component::CurDir => {}
            _ => return Err(invalid(format!("the path {}", path.display()))),
        }
    }
    Ok(plain)
}

#[cfg(test)]
#[path = "app_bundle_tests.rs"]
mod tests;
