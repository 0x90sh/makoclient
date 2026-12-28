//! Make Backup in the Edit World screen: the world's folder as one zip in the folder for
//! backups, next to the worlds.

use std::fs::{self, File};
use std::io::{self, BufWriter};
use std::path::{Path, PathBuf};

use mako_integrated_server::v774::SaveLock;
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

/// The folder the backups of the worlds in `saves` go to.
pub fn folder(saves: &Path) -> PathBuf {
    saves.with_file_name("backups-1.21.11")
}

/// Worlds hold a few dozen files; more are no world.
const MAX_FILES: usize = 100_000;
const MAX_DEPTH: usize = 16;
/// Holds the world while it is open, and is no part of it.
const LOCK: &str = "session.lock";

#[derive(Debug, PartialEq, Eq)]
pub struct Backup {
    pub name: String,
    pub bytes: u64,
}

impl Backup {
    /// The size as the toast says it, in whole megabytes and at least one.
    pub fn megabytes(&self) -> u64 {
        self.bytes.div_ceil(1024 * 1024).max(1)
    }
}

/// Packs `world` into `<time>_<its folder name>.zip` in `to`. An unfinished file is taken away
/// again.
pub fn make(world: &Path, to: &Path, time: &str) -> io::Result<Backup> {
    let folder = world
        .file_name()
        .ok_or_else(|| io::Error::other("a world without a folder name"))?
        .to_string_lossy()
        .into_owned();
    // Nobody writes to the world while it is packed; a Mako that has it open keeps its lock.
    let _lock = SaveLock::acquire(world).map_err(io::Error::other)?;
    let mut files = Vec::new();
    collect(world, 0, &mut files)?;
    fs::create_dir_all(to)?;
    let (name, file) = free_file(to, &format!("{time}_{folder}"))?;
    let path = to.join(&name);
    let written = write(world, &folder, &files, file).and_then(|()| fs::metadata(&path));
    match written {
        Ok(data) => Ok(Backup {
            name,
            bytes: data.len(),
        }),
        Err(error) => {
            let _ = fs::remove_file(&path);
            Err(error)
        }
    }
}

/// A new file for the backup, with a number behind the name when there is one already.
fn free_file(to: &Path, stem: &str) -> io::Result<(String, File)> {
    for number in 0..1000 {
        let name = match number {
            0 => format!("{stem}.zip"),
            _ => format!("{stem}_{number}.zip"),
        };
        match File::create_new(to.join(&name)) {
            Ok(file) => return Ok((name, file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::from(io::ErrorKind::AlreadyExists))
}

fn collect(dir: &Path, depth: usize, files: &mut Vec<PathBuf>) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        if kind.is_dir() {
            if depth >= MAX_DEPTH {
                return Err(io::Error::other(
                    "the world has too many folders in folders",
                ));
            }
            collect(&entry.path(), depth + 1, files)?;
        } else if !kind.is_file() {
            let name = entry.file_name();
            return Err(io::Error::other(format!("{name:?} is a link")));
        } else if entry.file_name() != LOCK {
            if files.len() >= MAX_FILES {
                return Err(io::Error::other("the world has too many files"));
            }
            files.push(entry.path());
        }
    }
    Ok(())
}

fn write(world: &Path, folder: &str, files: &[PathBuf], file: File) -> io::Result<()> {
    let mut zip = ZipWriter::new(BufWriter::new(file));
    let options = SimpleFileOptions::default().large_file(true);
    for path in files {
        let inside = path.strip_prefix(world).map_err(io::Error::other)?;
        let mut entry = folder.to_owned();
        for part in inside.components() {
            entry.push('/');
            entry.push_str(&part.as_os_str().to_string_lossy());
        }
        zip.start_file(entry, options)?;
        io::copy(&mut File::open(path)?, &mut zip)?;
    }
    zip.finish()?
        .into_inner()
        .map_err(io::IntoInnerError::into_error)?
        .sync_all()
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use super::*;

    #[test]
    fn a_backup_holds_the_whole_world_but_its_lock() {
        let root = std::env::temp_dir().join(format!("mako-backup-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let world = root.join("saves-1.21.11/My World");
        fs::create_dir_all(world.join("players")).unwrap();
        fs::write(world.join("world.json"), "meta").unwrap();
        fs::write(world.join("players/a.json"), "player").unwrap();
        fs::write(world.join(LOCK), "").unwrap();
        let to = folder(world.parent().unwrap());
        assert_eq!(to, root.join("backups-1.21.11"));
        let first = make(&world, &to, "2026-12-27_17-00-00").unwrap();
        assert_eq!(first.name, "2026-12-27_17-00-00_My World.zip");
        assert_eq!(first.megabytes(), 1);
        let second = make(&world, &to, "2026-12-27_17-00-00").unwrap();
        assert_eq!(second.name, "2026-12-27_17-00-00_My World_1.zip");
        let file = File::open(to.join(&first.name)).unwrap();
        let mut zip = zip::ZipArchive::new(file).unwrap();
        let mut names: Vec<String> = zip
            .file_names()
            .map(|name| name.unwrap().into_owned())
            .collect();
        names.sort();
        assert_eq!(names, ["My World/players/a.json", "My World/world.json"]);
        let mut text = String::new();
        zip.by_name("My World/players/a.json")
            .unwrap()
            .read_to_string(&mut text)
            .unwrap();
        assert_eq!(text, "player");
        assert!(make(&root.join("gone"), &to, "x").is_err());
        // A second Mako has the world open and may write to it at any moment.
        let open = mako_integrated_server::v774::SaveLock::acquire(&world).unwrap();
        assert!(make(&world, &to, "open").is_err());
        drop(open);
        assert!(!to.join("open_My World.zip").exists());
        // Nothing is left out without a word.
        let mut deep = world.clone();
        for level in 0..MAX_DEPTH + 2 {
            deep.push(level.to_string());
        }
        fs::create_dir_all(&deep).unwrap();
        fs::write(deep.join("far.json"), "far").unwrap();
        assert!(make(&world, &to, "deep").is_err());
        fs::remove_dir_all(&root).unwrap();
    }
}
