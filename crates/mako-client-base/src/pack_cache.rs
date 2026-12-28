use std::fs::{self, File};
use std::io::{ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result, bail, ensure};
use mako_assets::ResourcePack;
use sha1::{Digest, Sha1};
use tempfile::NamedTempFile;

const PART_PREFIX: &str = ".part-";
/// `ResourcePack::open` takes ZIP archives by their extension.
const EXTENSION: &str = ".zip";
const STALE_PART: Duration = Duration::from_secs(60 * 60);
const READ_BUFFER: usize = 128 * 1024;
const PACK_NAME: &str = "Server Resource Pack";

pub struct PackCache {
    dir: PathBuf,
    limit: u64,
    max_pack: u64,
}

fn is_key(name: &str) -> bool {
    name.len() == 40 && name.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Whether this file of the folder is a cached pack. Older versions stored them without the extension.
fn is_pack(name: &str) -> bool {
    is_key(name.strip_suffix(EXTENSION).unwrap_or(name))
}

fn touch(path: &Path) {
    if let Err(error) = File::options()
        .write(true)
        .open(path)
        .and_then(|file| file.set_modified(SystemTime::now()))
    {
        log::warn!("cannot mark cached resource pack as used: {error}");
    }
}

fn is_digest(sha: Sha1, hash: &str) -> bool {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    sha.finalize()
        .iter()
        .flat_map(|&byte| [HEX[usize::from(byte >> 4)], HEX[usize::from(byte & 15)]])
        .eq(hash.bytes())
}

/// Whether `file` has at most `limit` bytes and this SHA-1. Reads it in pieces: a pack can be 250 MiB.
fn has_hash(mut file: impl Read, limit: u64, hash: &str) -> std::io::Result<bool> {
    let mut sha = Sha1::new();
    let mut buffer = vec![0; READ_BUFFER];
    let mut size = 0;
    loop {
        let count = match file.read(&mut buffer) {
            Ok(0) => return Ok(is_digest(sha, hash)),
            Ok(count) => count,
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        };
        size += count as u64;
        if size > limit {
            return Ok(false);
        }
        sha.update(&buffer[..count]);
    }
}

/// Opens a server's pack from its file. Its entries are read from the disk when they are needed, so the archive
/// does not stay in memory.
pub fn open_pack(path: &Path) -> mako_assets::Result<ResourcePack> {
    let mut pack = ResourcePack::open(path)?;
    pack.name = PACK_NAME.into();
    Ok(pack)
}

/// A resource pack while it arrives. It goes to a file next to the cached packs, so a large one does not fill the
/// memory; without a folder that can be written it stays in memory.
pub struct Part {
    body: Body,
    sha: Sha1,
    size: u64,
}

enum Body {
    File(NamedTempFile),
    Memory(Vec<u8>),
}

fn part_file(dir: &Path) -> std::io::Result<NamedTempFile> {
    fs::create_dir_all(dir)?;
    tempfile::Builder::new()
        .prefix(PART_PREFIX)
        .suffix(EXTENSION)
        .tempfile_in(dir)
}

impl Part {
    pub fn new(dir: Option<&Path>) -> Self {
        let file = dir.map(part_file).and_then(|file| {
            file.map_err(|error| {
                log::warn!("cannot create a resource pack file, the pack stays in memory: {error}");
            })
            .ok()
        });
        Self {
            body: file.map_or_else(|| Body::Memory(Vec::new()), Body::File),
            sha: Sha1::new(),
            size: 0,
        }
    }

    pub fn push(&mut self, bytes: &[u8]) -> Result<()> {
        match &mut self.body {
            Body::Memory(kept) => kept.extend_from_slice(bytes),
            Body::File(file) => {
                if let Err(error) = file.write_all(bytes) {
                    log::warn!("cannot write the resource pack file, it moves to memory: {error}");
                    let mut kept = Vec::new();
                    file.seek(SeekFrom::Start(0))
                        .and_then(|_| Read::by_ref(file).take(self.size).read_to_end(&mut kept))
                        .context("cannot read the resource pack back")?;
                    kept.extend_from_slice(bytes);
                    self.body = Body::Memory(kept);
                }
            }
        }
        self.sha.update(bytes);
        self.size += bytes.len() as u64;
        Ok(())
    }

    pub fn matches(&self, hash: &str) -> bool {
        is_digest(self.sha.clone(), hash)
    }

    /// Opens a pack that is not cached. Its file loses its name here and is gone once the pack is closed.
    pub fn open(self) -> mako_assets::Result<ResourcePack> {
        match self.body {
            Body::File(file) => open_pack(file.path()),
            Body::Memory(bytes) => ResourcePack::from_zip(PACK_NAME.into(), bytes),
        }
    }
}

struct Entry {
    used: SystemTime,
    size: u64,
    path: PathBuf,
}

impl PackCache {
    pub fn new(dir: &Path, limit: u64, max_pack: u64) -> Self {
        Self {
            dir: dir.to_path_buf(),
            limit,
            max_pack: max_pack.min(limit),
        }
    }

    fn path(&self, hash: &str) -> Option<PathBuf> {
        is_key(hash).then(|| self.dir.join(format!("{hash}{EXTENSION}")))
    }

    /// The file of a cached pack, once its bytes were checked.
    pub fn find(&self, hash: &str) -> Option<PathBuf> {
        let path = self.checked(hash)?;
        self.evict(hash);
        Some(path)
    }

    fn checked(&self, hash: &str) -> Option<PathBuf> {
        let path = self.path(hash)?;
        if !path.exists() {
            let _ = fs::rename(self.dir.join(hash), &path);
        }
        let file = File::open(&path).ok()?;
        if !has_hash(file, self.max_pack, hash).unwrap_or(false) {
            log::warn!("discarding a corrupt cached resource pack");
            let _ = fs::remove_file(&path);
            return None;
        }
        touch(&path);
        Some(path)
    }

    /// Moves a complete pack into the cache and gives its file there. On an error `part` can still be opened.
    ///
    /// The file is not synced to the disk: every use checks the hash again, so a file a power cut left incomplete
    /// is downloaded once more, and nobody waits for the disk before the pack loads.
    pub fn keep(&self, hash: &str, part: &mut Part) -> Result<PathBuf> {
        let path = self
            .path(hash)
            .context("resource pack hash is not a SHA-1 hex digest")?;
        ensure!(
            part.size <= self.max_pack,
            "resource pack is larger than the cache allows"
        );
        ensure!(part.matches(hash), "resource pack SHA-1 does not match");
        if self.checked(hash).is_none() {
            let file = match std::mem::replace(&mut part.body, Body::Memory(Vec::new())) {
                Body::File(file) => file,
                memory => {
                    part.body = memory;
                    bail!("the resource pack is only in memory");
                }
            };
            if let Err(error) = file.persist(&path)
                && self.checked(hash).is_none()
            {
                part.body = Body::File(error.file);
                return Err(error.error).context("cannot move the resource pack into the cache");
            }
        }
        self.evict(hash);
        Ok(path)
    }

    fn evict(&self, keep: &str) {
        let Ok(dir) = fs::read_dir(&self.dir) else {
            return;
        };
        let now = SystemTime::now();
        let mut entries = Vec::new();
        for entry in dir.flatten() {
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if !meta.is_file() {
                continue;
            }
            let used = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            if name.starts_with(PART_PREFIX) {
                if now.duration_since(used).is_ok_and(|age| age > STALE_PART) {
                    let _ = fs::remove_file(entry.path());
                }
            } else if is_pack(&name) {
                entries.push(Entry {
                    used,
                    size: meta.len(),
                    path: entry.path(),
                });
            }
        }
        entries.sort_by(|a, b| a.used.cmp(&b.used).then_with(|| a.path.cmp(&b.path)));
        let keep = self.path(keep);
        let mut total: u64 = entries.iter().map(|entry| entry.size).sum();
        for entry in entries {
            if total <= self.limit {
                break;
            }
            if Some(&entry.path) == keep.as_ref() {
                continue;
            }
            match fs::remove_file(&entry.path) {
                Ok(()) => total = total.saturating_sub(entry.size),
                Err(error) => log::warn!("cannot evict a cached resource pack: {error}"),
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn sha(bytes: &[u8]) -> String {
        Sha1::digest(bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }

    fn at(dir: &tempfile::TempDir, hash: &str) -> PathBuf {
        dir.path().join(format!("{hash}.zip"))
    }

    fn store(cache: &PackCache, hash: &str, bytes: &[u8]) -> Result<PathBuf> {
        let mut part = Part::new(Some(cache.dir.as_path()));
        part.push(bytes)?;
        cache.keep(hash, &mut part)
    }

    fn load(cache: &PackCache, hash: &str) -> Option<Vec<u8>> {
        cache.find(hash).map(|path| fs::read(path).unwrap())
    }

    fn set_used(path: &Path, seconds: u64) {
        File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(seconds))
            .unwrap();
    }

    fn used(path: &Path) -> SystemTime {
        fs::metadata(path).unwrap().modified().unwrap()
    }

    #[test]
    fn hit_returns_the_bytes_and_marks_the_pack_as_used() {
        let dir = tempfile::tempdir().unwrap();
        let cache = PackCache::new(dir.path(), 100, 50);
        let bytes = b"pack one";
        let hash = sha(bytes);
        store(&cache, &hash, bytes).unwrap();
        let path = at(&dir, &hash);
        set_used(&path, 1_000);
        assert_eq!(load(&cache, &hash).as_deref(), Some(&bytes[..]));
        assert!(used(&path) > SystemTime::UNIX_EPOCH + Duration::from_secs(1_000));
    }

    #[test]
    fn miss_and_invalid_keys_return_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let cache = PackCache::new(dir.path(), 100, 50);
        assert_eq!(load(&cache, &sha(b"absent")), None);
        assert_eq!(load(&cache, "../outside"), None);
        assert_eq!(load(&cache, &sha(b"x").to_uppercase()), None);
        assert!(store(&cache, "../outside", b"x").is_err());
        let missing = PackCache::new(&dir.path().join("missing"), 100, 50);
        assert_eq!(load(&missing, &sha(b"absent")), None);
    }

    #[test]
    fn wrong_hash_is_never_stored_or_served() {
        let dir = tempfile::tempdir().unwrap();
        let cache = PackCache::new(dir.path(), 100, 50);
        let hash = sha(b"expected");
        assert!(store(&cache, &hash, b"other").is_err());
        assert!(!at(&dir, &hash).exists());
        fs::write(at(&dir, &hash), b"other").unwrap();
        assert_eq!(load(&cache, &hash), None);
        assert!(!at(&dir, &hash).exists());
    }

    #[test]
    fn corrupt_or_oversized_files_are_discarded() {
        let dir = tempfile::tempdir().unwrap();
        let cache = PackCache::new(dir.path(), 100, 10);
        let bytes = b"0123456789";
        let hash = sha(bytes);
        store(&cache, &hash, bytes).unwrap();
        fs::write(at(&dir, &hash), &bytes[..4]).unwrap();
        assert_eq!(load(&cache, &hash), None);
        assert!(!at(&dir, &hash).exists());
        let large = [7; 11];
        let large_hash = sha(&large);
        fs::write(at(&dir, &large_hash), large).unwrap();
        assert_eq!(load(&cache, &large_hash), None);
        assert!(!at(&dir, &large_hash).exists());
    }

    #[test]
    fn eviction_removes_the_least_recently_used_packs_first() {
        let dir = tempfile::tempdir().unwrap();
        let cache = PackCache::new(dir.path(), 30, 10);
        let packs: Vec<[u8; 10]> = (0..4).map(|i| [i; 10]).collect();
        let hashes: Vec<String> = packs.iter().map(|pack| sha(pack)).collect();
        for (i, (pack, hash)) in packs.iter().zip(&hashes).take(3).enumerate() {
            store(&cache, hash, pack).unwrap();
            set_used(&at(&dir, hash), 1_000 + i as u64);
        }
        assert!(load(&cache, &hashes[0]).is_some());
        store(&cache, &hashes[3], &packs[3]).unwrap();
        let present: Vec<bool> = hashes.iter().map(|h| at(&dir, h).exists()).collect();
        assert_eq!(present, [true, false, true, true]);
        set_used(&at(&dir, &hashes[3]), 900);
        store(&cache, &hashes[1], &packs[1]).unwrap();
        let present: Vec<bool> = hashes.iter().map(|h| at(&dir, h).exists()).collect();
        assert_eq!(present, [true, true, true, false]);
    }

    #[test]
    fn a_hit_trims_a_folder_that_is_over_the_limit() {
        let dir = tempfile::tempdir().unwrap();
        let cache = PackCache::new(dir.path(), 30, 10);
        let packs: Vec<[u8; 10]> = (0..5).map(|i| [i; 10]).collect();
        let hashes: Vec<String> = packs.iter().map(|pack| sha(pack)).collect();
        for (i, (pack, hash)) in packs.iter().zip(&hashes).enumerate() {
            fs::write(at(&dir, hash), pack).unwrap();
            set_used(&at(&dir, hash), 1_000 + i as u64);
        }
        assert_eq!(load(&cache, &hashes[0]).as_deref(), Some(&packs[0][..]));
        let present: Vec<bool> = hashes.iter().map(|h| at(&dir, h).exists()).collect();
        assert_eq!(present, [true, false, false, true, true]);
    }

    #[test]
    fn total_size_stays_within_the_limit() {
        let dir = tempfile::tempdir().unwrap();
        let cache = PackCache::new(dir.path(), 25, 50);
        let too_large = [1; 26];
        let too_large_hash = sha(&too_large);
        assert!(store(&cache, &too_large_hash, &too_large).is_err());
        assert!(!at(&dir, &too_large_hash).exists());
        for i in 0..10u8 {
            let pack = [i; 10];
            store(&cache, &sha(&pack), &pack).unwrap();
            let total: u64 = fs::read_dir(dir.path())
                .unwrap()
                .map(|entry| entry.unwrap().metadata().unwrap().len())
                .sum();
            assert!(total <= 25, "{total}");
            assert!(at(&dir, &sha(&pack)).exists());
        }
    }

    #[test]
    fn stale_partial_files_are_removed_and_foreign_files_kept() {
        let dir = tempfile::tempdir().unwrap();
        let cache = PackCache::new(dir.path(), 5, 5);
        let stale = dir.path().join(".part-stale");
        let fresh = dir.path().join(".part-fresh");
        let notes = dir.path().join("notes.txt");
        fs::write(&stale, b"half").unwrap();
        fs::write(&fresh, b"half").unwrap();
        fs::write(&notes, b"not a pack at all").unwrap();
        set_used(&stale, 1_000);
        store(&cache, &sha(b"pack"), b"pack").unwrap();
        assert!(!stale.exists());
        assert!(fresh.exists());
        assert!(notes.exists());
    }

    #[test]
    fn concurrent_writers_leave_one_valid_pack() {
        let dir = tempfile::tempdir().unwrap();
        let bytes = vec![42u8; 64 * 1024];
        let hash = sha(&bytes);
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    let cache = PackCache::new(dir.path(), 1 << 20, 1 << 20);
                    store(&cache, &hash, &bytes).unwrap();
                });
            }
        });
        let cache = PackCache::new(dir.path(), 1 << 20, 1 << 20);
        assert_eq!(load(&cache, &hash), Some(bytes));
        let names: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names, [std::ffi::OsString::from(format!("{hash}.zip"))]);
    }

    #[test]
    fn a_pack_stored_without_the_extension_is_still_used() {
        let dir = tempfile::tempdir().unwrap();
        let cache = PackCache::new(dir.path(), 100, 50);
        let hash = sha(b"old pack");
        fs::write(dir.path().join(&hash), b"old pack").unwrap();
        assert_eq!(load(&cache, &hash).as_deref(), Some(&b"old pack"[..]));
        assert!(at(&dir, &hash).exists());
        assert!(!dir.path().join(&hash).exists());
        let other = sha(b"other");
        fs::write(dir.path().join(&other), b"other").unwrap();
        set_used(&dir.path().join(&other), 1_000);
        let small = PackCache::new(dir.path(), 10, 10);
        assert!(small.find(&hash).is_some());
        assert!(!dir.path().join(&other).exists());
    }

    #[test]
    fn a_part_opens_from_its_file_or_from_memory_and_leaves_nothing_behind() {
        let bytes = include_bytes!("../tests/fixtures/resource-pack.zip");
        let dir = tempfile::tempdir().unwrap();
        let blocker = dir.path().join("file");
        fs::write(&blocker, b"x").unwrap();
        for folder in [Some(dir.path()), Some(blocker.as_path()), None] {
            let mut part = Part::new(folder);
            for piece in bytes.chunks(100) {
                part.push(piece).unwrap();
            }
            assert!(part.matches(&sha(bytes)));
            assert!(!part.matches(&sha(b"other")));
            let pack = part.open().unwrap();
            assert_eq!(pack.name, PACK_NAME);
            assert_eq!(pack.description, "Resource pack download test");
        }
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
