use std::path::PathBuf;
#[cfg(windows)]
use std::{fs, io::Write};

use mako_auth::Secret;
use zeroize::Zeroizing;

const SERVICE: &str = if cfg!(feature = "dev") {
    "eu.makomc.launcher.dev"
} else {
    "eu.makomc.launcher"
};
const ITEM: &str = "microsoft-refresh-token";
const PIECE_BYTES: usize = 2048;
const MAX_PIECES: usize = 8;

pub trait Items: Send + Sync {
    fn get(&self, name: &str) -> Result<Option<Vec<u8>>, String>;
    fn set(&self, name: &str, value: &[u8]) -> Result<(), String>;
    fn delete(&self, name: &str) -> Result<(), String>;
}

struct SystemKeychain;

fn entry(name: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new(SERVICE, name).map_err(|error| error.to_string())
}

impl Items for SystemKeychain {
    fn get(&self, name: &str) -> Result<Option<Vec<u8>>, String> {
        match entry(name)?.get_secret() {
            Ok(value) => Ok(Some(value)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(error) => Err(error.to_string()),
        }
    }

    fn set(&self, name: &str, value: &[u8]) -> Result<(), String> {
        entry(name)?
            .set_secret(value)
            .map_err(|error| error.to_string())
    }

    fn delete(&self, name: &str) -> Result<(), String> {
        match entry(name)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(error) => Err(error.to_string()),
        }
    }
}

/// Windows' Credential Manager has a fixed size for all programs together. The official Minecraft launcher alone can
/// fill it, and then it takes no new entry from anyone. So a sign-in it refuses goes into the backup.
#[cfg(any(windows, test))]
struct WithBackup {
    first: Box<dyn Items>,
    backup: Box<dyn Items>,
}

#[cfg(any(windows, test))]
impl Items for WithBackup {
    /// `set` keeps one copy. Should an old one be left in `first`, the backup is the newer of the two.
    fn get(&self, name: &str) -> Result<Option<Vec<u8>>, String> {
        match self.backup.get(name) {
            Ok(None) => self.first.get(name),
            found => found,
        }
    }

    fn set(&self, name: &str, value: &[u8]) -> Result<(), String> {
        if self.first.set(name, value).is_ok() {
            return self.backup.delete(name);
        }
        self.backup.set(name, value)?;
        let _ = self.first.delete(name);
        Ok(())
    }

    fn delete(&self, name: &str) -> Result<(), String> {
        self.first.delete(name).and(self.backup.delete(name))
    }
}

/// One file for each item, encrypted for this Windows user, as the Credential Manager does it.
#[cfg(windows)]
struct EncryptedFiles {
    folder: PathBuf,
}

#[cfg(windows)]
impl EncryptedFiles {
    fn path(&self, name: &str) -> PathBuf {
        self.folder.join(format!("{name}.bin"))
    }
}

#[cfg(windows)]
impl Items for EncryptedFiles {
    fn get(&self, name: &str) -> Result<Option<Vec<u8>>, String> {
        match fs::read(self.path(name)) {
            Ok(locked) => mako_sysmem::user_secret::unprotect(&locked, name.as_bytes())
                .map(Some)
                .map_err(|error| error.to_string()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.to_string()),
        }
    }

    fn set(&self, name: &str, value: &[u8]) -> Result<(), String> {
        let save = || -> std::io::Result<()> {
            let locked = mako_sysmem::user_secret::protect(value, name.as_bytes())?;
            fs::create_dir_all(&self.folder)?;
            let mut file = tempfile::NamedTempFile::new_in(&self.folder)?;
            file.write_all(&locked)?;
            file.as_file().sync_all()?;
            file.persist(self.path(name))?;
            Ok(())
        };
        save().map_err(|error| error.to_string())
    }

    fn delete(&self, name: &str) -> Result<(), String> {
        match fs::remove_file(self.path(name)) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.to_string()),
            _ => Ok(()),
        }
    }
}

fn piece_name(account: Option<&str>, index: usize) -> String {
    let base = match account {
        Some(uuid) => format!("{ITEM}.{uuid}"),
        None => ITEM.to_string(),
    };
    if index == 0 {
        base
    } else {
        format!("{base}.{index}")
    }
}

pub fn valid_profile_id(id: &str) -> bool {
    (1..=36).contains(&id.len()) && id.bytes().all(|c| c.is_ascii_hexdigit() || c == b'-')
}

pub struct TokenStore {
    items: Box<dyn Items>,
}

impl TokenStore {
    pub fn new(items: Box<dyn Items>) -> Self {
        Self { items }
    }

    /// The system's password store. On Windows with a backup in `folder`.
    pub fn system(folder: PathBuf) -> Self {
        #[cfg(windows)]
        let items = WithBackup {
            first: Box::new(SystemKeychain),
            backup: Box::new(EncryptedFiles { folder }),
        };
        #[cfg(not(windows))]
        let (items, _) = (SystemKeychain, folder);
        Self::new(Box::new(items))
    }

    pub fn load(&self, account: Option<&str>) -> Result<Option<Secret>, String> {
        let mut bytes = Zeroizing::new(Vec::new());
        for index in 0..MAX_PIECES {
            match self.items.get(&piece_name(account, index))? {
                Some(piece) => bytes.extend_from_slice(&Zeroizing::new(piece)),
                None if index == 0 => return Ok(None),
                None => break,
            }
        }
        let text = std::str::from_utf8(&bytes).map_err(|_| "The saved sign-in is damaged.")?;
        if text.is_empty() {
            return Ok(None);
        }
        Ok(Some(Secret::new(text.to_string())))
    }

    pub fn save(&self, account: Option<&str>, token: &Secret) -> Result<(), String> {
        if account.is_some_and(|id| !valid_profile_id(id)) {
            return Err("The account id is not valid.".into());
        }
        let pieces: Vec<&[u8]> = token.expose().as_bytes().chunks(PIECE_BYTES).collect();
        if pieces.is_empty() || pieces.len() > MAX_PIECES {
            return Err("The sign-in is too large for the system keychain.".into());
        }
        for (index, piece) in pieces.iter().enumerate() {
            self.items.set(&piece_name(account, index), piece)?;
        }
        for index in pieces.len()..MAX_PIECES {
            self.items.delete(&piece_name(account, index))?;
        }
        Ok(())
    }

    pub fn delete(&self, account: Option<&str>) -> Result<(), String> {
        for index in 0..MAX_PIECES {
            self.items.delete(&piece_name(account, index))?;
        }
        Ok(())
    }
}

#[cfg(test)]
pub mod tests {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    use super::*;

    #[derive(Clone, Default)]
    pub struct MemoryItems(pub Arc<Mutex<HashMap<String, Vec<u8>>>>);

    impl Items for MemoryItems {
        fn get(&self, name: &str) -> Result<Option<Vec<u8>>, String> {
            Ok(self.0.lock().unwrap().get(name).cloned())
        }

        fn set(&self, name: &str, value: &[u8]) -> Result<(), String> {
            assert!(value.len() <= 2560, "Credential Manager limit");
            self.0.lock().unwrap().insert(name.into(), value.to_vec());
            Ok(())
        }

        fn delete(&self, name: &str) -> Result<(), String> {
            self.0.lock().unwrap().remove(name);
            Ok(())
        }
    }

    /// The system's store when it has no room: it still reads and deletes, but takes nothing new.
    struct Full(MemoryItems);

    impl Items for Full {
        fn get(&self, name: &str) -> Result<Option<Vec<u8>>, String> {
            self.0.get(name)
        }

        fn set(&self, _: &str, _: &[u8]) -> Result<(), String> {
            Err("full".into())
        }

        fn delete(&self, name: &str) -> Result<(), String> {
            self.0.delete(name)
        }
    }

    fn with_backup(first: impl Items + 'static, backup: impl Items + 'static) -> TokenStore {
        TokenStore::new(Box::new(WithBackup {
            first: Box::new(first),
            backup: Box::new(backup),
        }))
    }

    #[test]
    fn a_full_system_store_does_not_lose_the_sign_in() {
        let (system, backup) = (MemoryItems::default(), MemoryItems::default());
        let account = Some("aaaa");
        with_backup(system.clone(), backup.clone())
            .save(account, &Secret::new("old".into()))
            .unwrap();
        assert!(backup.0.lock().unwrap().is_empty());

        let new = Secret::new("n".repeat(PIECE_BYTES + 1));
        let full = with_backup(Full(system.clone()), backup.clone());
        full.save(account, &new).unwrap();
        assert_eq!(full.load(account).unwrap(), Some(new));
        assert!(system.0.lock().unwrap().is_empty(), "the old one is gone");

        let roomy = with_backup(system.clone(), backup.clone());
        let newest = Secret::new("newest".into());
        roomy.save(account, &newest).unwrap();
        assert_eq!(roomy.load(account).unwrap(), Some(newest));
        assert!(backup.0.lock().unwrap().is_empty(), "only one copy is kept");
    }

    #[test]
    fn removing_an_account_clears_both_stores() {
        let (system, backup) = (MemoryItems::default(), MemoryItems::default());
        for items in [&system, &backup] {
            items.set(&piece_name(Some("aaaa"), 0), b"token").unwrap();
        }
        with_backup(system.clone(), backup.clone())
            .delete(Some("aaaa"))
            .unwrap();
        assert!(system.0.lock().unwrap().is_empty());
        assert!(backup.0.lock().unwrap().is_empty());
    }

    #[test]
    fn a_sign_in_that_fits_nowhere_is_an_error() {
        let store = with_backup(Full(MemoryItems::default()), Full(MemoryItems::default()));
        assert!(store.save(None, &Secret::new("x".into())).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn a_backup_file_holds_no_readable_token_and_fits_only_its_own_account() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("sign-in");
        let files = EncryptedFiles {
            folder: path.clone(),
        };
        assert_eq!(files.get("one").unwrap(), None);
        files.delete("one").unwrap();
        files.set("one", b"first").unwrap();
        files.set("one", b"M.C5-secret").unwrap();
        assert_eq!(files.get("one").unwrap().unwrap(), b"M.C5-secret");
        assert_eq!(std::fs::read_dir(&path).unwrap().count(), 1);

        let stored = std::fs::read(path.join("one.bin")).unwrap();
        assert!(!stored.windows(6).any(|part| part == b"secret"));
        std::fs::write(path.join("two.bin"), &stored).unwrap();
        assert!(files.get("two").is_err());
        std::fs::write(path.join("one.bin"), b"damaged").unwrap();
        assert!(files.get("one").is_err());
        files.delete("one").unwrap();
        assert_eq!(files.get("one").unwrap(), None);
    }

    #[test]
    fn long_tokens_are_split_and_joined_and_old_pieces_are_removed() {
        let items = MemoryItems::default();
        let store = TokenStore::new(Box::new(items.clone()));
        assert_eq!(store.load(None).unwrap(), None);
        let long = Secret::new("M.C5".repeat(1500));
        store.save(None, &long).unwrap();
        assert_eq!(items.0.lock().unwrap().len(), 3);
        assert_eq!(store.load(None).unwrap(), Some(long));
        let short = Secret::new("short-token".into());
        store.save(None, &short).unwrap();
        assert_eq!(items.0.lock().unwrap().len(), 1);
        assert_eq!(store.load(None).unwrap(), Some(short));
        store.delete(None).unwrap();
        assert!(items.0.lock().unwrap().is_empty());
        assert_eq!(store.load(None).unwrap(), None);
        assert!(
            store
                .save(None, &Secret::new("x".repeat(PIECE_BYTES * MAX_PIECES + 1)))
                .is_err()
        );
    }

    #[test]
    fn each_account_has_its_own_entry_and_the_old_single_entry_stays_apart() {
        let items = MemoryItems::default();
        let store = TokenStore::new(Box::new(items.clone()));
        let (first, second) = (Some("aaaa"), Some("bbbb"));
        store.save(first, &Secret::new("one".into())).unwrap();
        store.save(second, &Secret::new("two".into())).unwrap();
        store.save(None, &Secret::new("old".into())).unwrap();
        assert_eq!(store.load(first).unwrap(), Some(Secret::new("one".into())));
        assert_eq!(store.load(second).unwrap(), Some(Secret::new("two".into())));
        assert_eq!(store.load(None).unwrap(), Some(Secret::new("old".into())));
        store.delete(first).unwrap();
        assert_eq!(store.load(first).unwrap(), None);
        assert_eq!(store.load(second).unwrap(), Some(Secret::new("two".into())));
        assert!(store.save(Some("../x"), &Secret::new("x".into())).is_err());
    }

    #[test]
    fn account_entries_are_named_after_the_profile_and_removal_deletes_every_piece() {
        let items = MemoryItems::default();
        let store = TokenStore::new(Box::new(items.clone()));
        let uuid = "069a79f444e94726a5befca90e38aaf5";
        let other = "853c80ef3c3749fdaa49938b674adae6";
        store
            .save(Some(uuid), &Secret::new("R".repeat(PIECE_BYTES * 2 + 1)))
            .unwrap();
        store
            .save(Some(other), &Secret::new("other".into()))
            .unwrap();
        let mut names: Vec<String> = items.0.lock().unwrap().keys().cloned().collect();
        names.sort();
        assert_eq!(
            names,
            [
                format!("{ITEM}.{uuid}"),
                format!("{ITEM}.{uuid}.1"),
                format!("{ITEM}.{uuid}.2"),
                format!("{ITEM}.{other}"),
            ]
        );
        store.delete(Some(uuid)).unwrap();
        let names: Vec<String> = items.0.lock().unwrap().keys().cloned().collect();
        assert_eq!(names, [format!("{ITEM}.{other}")]);
        store.delete(Some(other)).unwrap();
        assert!(items.0.lock().unwrap().is_empty());
    }
}
