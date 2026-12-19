use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result, bail, ensure};

use crate::pack_download::valid_hash;

const PART_PREFIX: &str = ".part-";
const STALE_PART: Duration = Duration::from_secs(60 * 60);

pub struct PackCache {
    dir: PathBuf,
    limit: u64,
    max_pack: u64,
}

fn is_key(name: &str) -> bool {
    name.len() == 40 && name.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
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

struct Entry {
    used: SystemTime,
    size: u64,
    name: String,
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
        is_key(hash).then(|| self.dir.join(hash))
    }

    pub fn load(&self, hash: &str) -> Option<Vec<u8>> {
        let bytes = self.read(hash)?;
        self.evict(hash);
        Some(bytes)
    }

    fn read(&self, hash: &str) -> Option<Vec<u8>> {
        let path = self.path(hash)?;
        let file = File::open(&path).ok()?;
        let mut bytes = Vec::new();
        let read = file.take(self.max_pack + 1).read_to_end(&mut bytes);
        if read.is_err() || bytes.len() as u64 > self.max_pack || !valid_hash(&bytes, hash) {
            log::warn!("discarding a corrupt cached resource pack");
            let _ = fs::remove_file(&path);
            return None;
        }
        touch(&path);
        Some(bytes)
    }

    pub fn store(&self, hash: &str, bytes: &[u8]) -> Result<()> {
        let Some(path) = self.path(hash) else {
            bail!("resource pack hash is not a SHA-1 hex digest");
        };
        ensure!(
            bytes.len() as u64 <= self.max_pack,
            "resource pack is larger than the cache allows"
        );
        ensure!(
            valid_hash(bytes, hash),
            "resource pack SHA-1 does not match"
        );
        fs::create_dir_all(&self.dir).context("cannot create the resource pack cache")?;
        if self.read(hash).is_none() {
            let mut part = tempfile::Builder::new()
                .prefix(PART_PREFIX)
                .tempfile_in(&self.dir)
                .context("cannot create a resource pack cache file")?;
            part.write_all(bytes)
                .and_then(|()| part.as_file().sync_all())
                .context("cannot write the resource pack cache file")?;
            if let Err(err) = part.persist(&path)
                && self.read(hash).is_none()
            {
                return Err(err).context("cannot move the resource pack into the cache");
            }
        }
        self.evict(hash);
        Ok(())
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
            } else if is_key(&name) {
                entries.push(Entry {
                    used,
                    size: meta.len(),
                    name,
                });
            }
        }
        entries.sort_by(|a, b| a.used.cmp(&b.used).then_with(|| a.name.cmp(&b.name)));
        let mut total: u64 = entries.iter().map(|entry| entry.size).sum();
        for entry in entries {
            if total <= self.limit {
                break;
            }
            if entry.name == keep {
                continue;
            }
            match fs::remove_file(self.dir.join(&entry.name)) {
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
    use sha1::{Digest, Sha1};

    fn sha(bytes: &[u8]) -> String {
        Sha1::digest(bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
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
        cache.store(&hash, bytes).unwrap();
        let path = dir.path().join(&hash);
        set_used(&path, 1_000);
        assert_eq!(cache.load(&hash).as_deref(), Some(&bytes[..]));
        assert!(used(&path) > SystemTime::UNIX_EPOCH + Duration::from_secs(1_000));
    }

    #[test]
    fn miss_and_invalid_keys_return_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let cache = PackCache::new(dir.path(), 100, 50);
        assert_eq!(cache.load(&sha(b"absent")), None);
        assert_eq!(cache.load("../outside"), None);
        assert_eq!(cache.load(&sha(b"x").to_uppercase()), None);
        assert!(cache.store("../outside", b"x").is_err());
        let missing = PackCache::new(&dir.path().join("missing"), 100, 50);
        assert_eq!(missing.load(&sha(b"absent")), None);
    }

    #[test]
    fn wrong_hash_is_never_stored_or_served() {
        let dir = tempfile::tempdir().unwrap();
        let cache = PackCache::new(dir.path(), 100, 50);
        let hash = sha(b"expected");
        assert!(cache.store(&hash, b"other").is_err());
        assert!(!dir.path().join(&hash).exists());
        fs::write(dir.path().join(&hash), b"other").unwrap();
        assert_eq!(cache.load(&hash), None);
        assert!(!dir.path().join(&hash).exists());
    }

    #[test]
    fn corrupt_or_oversized_files_are_discarded() {
        let dir = tempfile::tempdir().unwrap();
        let cache = PackCache::new(dir.path(), 100, 10);
        let bytes = b"0123456789";
        let hash = sha(bytes);
        cache.store(&hash, bytes).unwrap();
        fs::write(dir.path().join(&hash), &bytes[..4]).unwrap();
        assert_eq!(cache.load(&hash), None);
        assert!(!dir.path().join(&hash).exists());
        let large = [7; 11];
        let large_hash = sha(&large);
        fs::write(dir.path().join(&large_hash), large).unwrap();
        assert_eq!(cache.load(&large_hash), None);
        assert!(!dir.path().join(&large_hash).exists());
    }

    #[test]
    fn eviction_removes_the_least_recently_used_packs_first() {
        let dir = tempfile::tempdir().unwrap();
        let cache = PackCache::new(dir.path(), 30, 10);
        let packs: Vec<[u8; 10]> = (0..4).map(|i| [i; 10]).collect();
        let hashes: Vec<String> = packs.iter().map(|pack| sha(pack)).collect();
        for (i, (pack, hash)) in packs.iter().zip(&hashes).take(3).enumerate() {
            cache.store(hash, pack).unwrap();
            set_used(&dir.path().join(hash), 1_000 + i as u64);
        }
        assert!(cache.load(&hashes[0]).is_some());
        cache.store(&hashes[3], &packs[3]).unwrap();
        let present: Vec<bool> = hashes.iter().map(|h| dir.path().join(h).exists()).collect();
        assert_eq!(present, [true, false, true, true]);
        set_used(&dir.path().join(&hashes[3]), 900);
        cache.store(&hashes[1], &packs[1]).unwrap();
        let present: Vec<bool> = hashes.iter().map(|h| dir.path().join(h).exists()).collect();
        assert_eq!(present, [true, true, true, false]);
    }

    #[test]
    fn a_hit_trims_a_folder_that_is_over_the_limit() {
        let dir = tempfile::tempdir().unwrap();
        let cache = PackCache::new(dir.path(), 30, 10);
        let packs: Vec<[u8; 10]> = (0..5).map(|i| [i; 10]).collect();
        let hashes: Vec<String> = packs.iter().map(|pack| sha(pack)).collect();
        for (i, (pack, hash)) in packs.iter().zip(&hashes).enumerate() {
            fs::write(dir.path().join(hash), pack).unwrap();
            set_used(&dir.path().join(hash), 1_000 + i as u64);
        }
        assert_eq!(cache.load(&hashes[0]).as_deref(), Some(&packs[0][..]));
        let present: Vec<bool> = hashes.iter().map(|h| dir.path().join(h).exists()).collect();
        assert_eq!(present, [true, false, false, true, true]);
    }

    #[test]
    fn total_size_stays_within_the_limit() {
        let dir = tempfile::tempdir().unwrap();
        let cache = PackCache::new(dir.path(), 25, 50);
        let too_large = [1; 26];
        let too_large_hash = sha(&too_large);
        assert!(cache.store(&too_large_hash, &too_large).is_err());
        assert!(!dir.path().join(&too_large_hash).exists());
        for i in 0..10u8 {
            let pack = [i; 10];
            cache.store(&sha(&pack), &pack).unwrap();
            let total: u64 = fs::read_dir(dir.path())
                .unwrap()
                .map(|entry| entry.unwrap().metadata().unwrap().len())
                .sum();
            assert!(total <= 25, "{total}");
            assert!(dir.path().join(sha(&pack)).exists());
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
        cache.store(&sha(b"pack"), b"pack").unwrap();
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
                    PackCache::new(dir.path(), 1 << 20, 1 << 20)
                        .store(&hash, &bytes)
                        .unwrap();
                });
            }
        });
        let cache = PackCache::new(dir.path(), 1 << 20, 1 << 20);
        assert_eq!(cache.load(&hash), Some(bytes));
        let names: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names, [std::ffi::OsString::from(&hash)]);
    }
}
