//! What a block knows beyond its state: the text of a sign, the command of a command block, the
//! design of a banner, the owner of a head, the sherds of a pot. It belongs to the block and goes
//! when another block takes its place. It is saved in a file of its own beside the chunks: worlds
//! from before have none, and an older Mako leaves it alone.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::Path;

use mako_protocol::v774::nbt::{Nbt, read_network_nbt, write_network_nbt};

use super::chests::BlockKey;
use crate::save::{SaveError, write_atomic};

const FILE: &str = "block_data.bin";
const WHAT: &str = "block data file";
const MAGIC: &[u8; 4] = b"MKBD";
/// Format 2 has blocks too large for format 1. It is only written when there is one: an older Mako
/// calls such a file damaged in format 1, and leaves it alone in format 2.
const FORMAT: u16 = 2;
/// Both sides of a sign full of the longest lines the protocol allows are under 10 KiB.
const MAX_ENTRY_BYTES_1: usize = 16 * 1024;
/// A command block with the longest string that can be saved, 65,535 bytes.
pub const MAX_ENTRY_BYTES: usize = 65 * 1024;
const MAX_TOTAL_BYTES: usize = 32 * 1024 * 1024;
/// A column goes to the players in one packet, and a packet can hold 2 MiB.
const MAX_COLUMN_BYTES: usize = 1024 * 1024;
const MAX_ENTRIES: usize = 65_536;
const MAX_NAME_BYTES: usize = 256;
/// Position, two lengths and the longest name.
const MAX_FILE_BYTES: u64 = (MAX_TOTAL_BYTES + 10 + MAX_ENTRIES * (18 + MAX_NAME_BYTES)) as u64;

/// The block entity type of all three command blocks.
pub const COMMAND_BLOCK: i32 = 23;
/// Of every banner, every head and the decorated pot (`1.21.11-own-block-items`).
pub const BANNER: i32 = 20;
pub const HEAD: i32 = 16;
pub const DECORATED_POT: i32 = 42;

/// The block entity type of a block, as the real server numbers them (`1.21.11-own-signs`).
pub fn kind_of(block: &str) -> Option<i32> {
    if block.ends_with("_hanging_sign") {
        Some(8)
    } else if block.ends_with("_sign") {
        Some(7)
    } else if is_command_block(block) {
        Some(COMMAND_BLOCK)
    } else if block.ends_with("_banner") {
        Some(BANNER)
    } else if block != "piston_head" && (block.ends_with("_head") || block.ends_with("_skull")) {
        Some(HEAD)
    } else if block == "decorated_pot" {
        Some(DECORATED_POT)
    } else {
        None
    }
}

pub fn is_command_block(block: &str) -> bool {
    matches!(
        block,
        "command_block" | "chain_command_block" | "repeating_command_block"
    )
}

#[derive(Debug, Clone, PartialEq)]
struct Entry {
    /// The short name of the block it belongs to.
    block: String,
    data: Nbt,
    bytes: usize,
}

#[derive(Debug, Default, PartialEq)]
struct Column {
    blocks: BTreeMap<BlockKey, Entry>,
    bytes: usize,
}

#[derive(Debug, Default)]
pub struct BlockDataStore {
    chunks: BTreeMap<(i32, i32), Column>,
    entries: usize,
    bytes: usize,
    /// Something changed since the file was read or written.
    unsaved: bool,
}

fn chunk_of((x, _, z): BlockKey) -> (i32, i32) {
    (x >> 4, z >> 4)
}

fn encoded(data: &Nbt) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    write_network_nbt(&mut bytes, data).ok()?;
    (bytes.len() <= MAX_ENTRY_BYTES).then_some(bytes)
}

impl BlockDataStore {
    fn entry(&self, key: BlockKey) -> Option<&Entry> {
        self.chunks.get(&chunk_of(key))?.blocks.get(&key)
    }

    pub fn get(&self, key: BlockKey) -> Option<&Nbt> {
        self.entry(key).map(|entry| &entry.data)
    }

    /// Whether the store took it: it has limits, because guests fill it too.
    pub fn set(&mut self, key: BlockKey, block: &str, data: Nbt) -> bool {
        let Some(bytes) = encoded(&data).map(|bytes| bytes.len()) else {
            return false;
        };
        let before = self.entry(key).map(|entry| entry.bytes);
        let total = self.bytes - before.unwrap_or(0) + bytes;
        let column = self.chunks.get(&chunk_of(key)).map_or(0, |c| c.bytes);
        let column = column - before.unwrap_or(0) + bytes;
        if total > MAX_TOTAL_BYTES
            || column > MAX_COLUMN_BYTES
            || block.len() > MAX_NAME_BYTES
            || (before.is_none() && self.entries >= MAX_ENTRIES)
        {
            return false;
        }
        self.bytes = total;
        self.unsaved = true;
        self.entries += usize::from(before.is_none());
        let entry = Entry {
            block: block.into(),
            data,
            bytes,
        };
        let chunk = self.chunks.entry(chunk_of(key)).or_default();
        chunk.blocks.insert(key, entry);
        chunk.bytes = column;
        true
    }

    /// Another state stands at `key`; its data stays only with the same block.
    pub fn block_changed(&mut self, key: BlockKey, block: Option<&str>) {
        if self
            .entry(key)
            .is_some_and(|entry| Some(entry.block.as_str()) != block)
        {
            self.remove(key);
        }
    }

    /// Whether the block at `key` had data.
    pub fn remove(&mut self, key: BlockKey) -> bool {
        let at = chunk_of(key);
        let Some(chunk) = self.chunks.get_mut(&at) else {
            return false;
        };
        let entry = chunk.blocks.remove(&key);
        let had = entry.is_some();
        if let Some(entry) = entry {
            chunk.bytes -= entry.bytes;
            self.entries -= 1;
            self.bytes -= entry.bytes;
            self.unsaved = true;
        }
        if chunk.blocks.is_empty() {
            self.chunks.remove(&at);
        }
        had
    }

    pub fn has_chunk(&self, chunk: (i32, i32)) -> bool {
        self.chunks.contains_key(&chunk)
    }

    /// Leaves out what does not fit the world: an older Mako changes blocks without the data.
    pub fn retain(&mut self, mut fits: impl FnMut(BlockKey, &str) -> bool) {
        let gone: Vec<BlockKey> = self
            .chunks
            .values()
            .flat_map(|chunk| &chunk.blocks)
            .filter(|&(key, entry)| !fits(*key, &entry.block))
            .map(|(key, _)| *key)
            .collect();
        for key in gone {
            self.remove(key);
        }
    }

    fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.bytes + 10 + self.entries * 48);
        out.extend_from_slice(MAGIC);
        let mut entries = self.chunks.values().flat_map(|c| c.blocks.values());
        let large = entries.any(|entry| entry.bytes > MAX_ENTRY_BYTES_1);
        let format: u16 = if large { FORMAT } else { 1 };
        out.extend_from_slice(&format.to_le_bytes());
        out.extend_from_slice(&(self.entries as u32).to_le_bytes());
        for (&(x, y, z), entry) in self.chunks.values().flat_map(|c| &c.blocks) {
            for value in [x, y, z] {
                out.extend_from_slice(&value.to_le_bytes());
            }
            // `set` has measured both.
            let data = encoded(&entry.data).unwrap_or_default();
            out.extend_from_slice(&(entry.block.len() as u16).to_le_bytes());
            out.extend_from_slice(entry.block.as_bytes());
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(&data);
        }
        out
    }

    fn decode(bytes: &[u8]) -> Result<Self, SaveError> {
        let short = || SaveError::damaged(WHAT, "it is cut short");
        let mut rest = bytes;
        let mut take = |len: usize| {
            let (head, tail) = rest.split_at_checked(len).ok_or_else(short)?;
            rest = tail;
            Ok::<_, SaveError>(head)
        };
        if take(4)? != MAGIC {
            return Err(SaveError::damaged(WHAT, "it is not a block data file"));
        }
        let found = u16::from_le_bytes(number(take(2)?)?);
        if found > FORMAT {
            return Err(SaveError::Newer {
                what: WHAT,
                found: found.into(),
            });
        }
        if found == 0 {
            return Err(SaveError::Unknown {
                what: WHAT,
                found: found.into(),
            });
        }
        let count = u32::from_le_bytes(number(take(4)?)?) as usize;
        if count > MAX_ENTRIES {
            return Err(SaveError::damaged(WHAT, "too many blocks"));
        }
        let mut store = Self::default();
        for _ in 0..count {
            let mut at = [0; 3];
            for value in &mut at {
                *value = i32::from_le_bytes(number(take(4)?)?);
            }
            let len = usize::from(u16::from_le_bytes(number(take(2)?)?));
            let block = std::str::from_utf8(take(len)?)
                .map_err(|_| SaveError::damaged(WHAT, "a block has no name"))?;
            let len = u32::from_le_bytes(number(take(4)?)?) as usize;
            if len > MAX_ENTRY_BYTES {
                return Err(SaveError::damaged(WHAT, "a block is too large"));
            }
            let data = read_network_nbt(&mut take(len)?)
                .map_err(|_| SaveError::damaged(WHAT, "a block cannot be read"))?;
            store.set((at[0], at[1], at[2]), block, data);
        }
        store.unsaved = false;
        Ok(store)
    }

    /// An empty store for a world without the file. A damaged file is kept beside it.
    pub fn load(dir: &Path) -> Result<Self, SaveError> {
        let path = dir.join(FILE);
        let read = match fs::metadata(&path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(SaveError::io(WHAT)(error)),
            Ok(file) if file.len() > MAX_FILE_BYTES => {
                Err(SaveError::damaged(WHAT, "it is too large"))
            }
            Ok(_) => fs::read(&path)
                .map_err(SaveError::io(WHAT))
                .and_then(|bytes| Self::decode(&bytes)),
        };
        match read {
            Err(error @ SaveError::Damaged { .. }) => {
                let aside = path.with_extension("bin.damaged");
                log::error!(
                    "{} is damaged ({error}); keeping it as {}",
                    path.display(),
                    aside.display()
                );
                fs::rename(&path, &aside).map_err(SaveError::io(WHAT))?;
                Ok(Self::default())
            }
            other => other,
        }
    }

    pub fn save(&mut self, dir: &Path) -> Result<(), SaveError> {
        if !self.unsaved {
            return Ok(());
        }
        let path = dir.join(FILE);
        if self.entries > 0 {
            write_atomic(&path, &self.encode(), WHAT)?;
        } else if let Err(error) = fs::remove_file(&path)
            && error.kind() != io::ErrorKind::NotFound
        {
            return Err(SaveError::io(WHAT)(error));
        }
        self.unsaved = false;
        Ok(())
    }
}

fn number<const N: usize>(bytes: &[u8]) -> Result<[u8; N], SaveError> {
    bytes
        .try_into()
        .map_err(|_| SaveError::damaged(WHAT, "it is cut short"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(line: &str) -> Nbt {
        Nbt::Compound(vec![("line".into(), Nbt::String(line.into()))])
    }

    #[test]
    fn data_goes_with_its_block() {
        let mut store = BlockDataStore::default();
        assert!(store.set((-1, 70, 17), "oak_sign", text("a")));
        assert!(store.set((-2, 71, 17), "oak_wall_hanging_sign", text("b")));
        assert!(store.has_chunk((-1, 1)));
        assert_eq!(store.entries, 2);
        store.block_changed((-1, 70, 17), Some("oak_sign"));
        assert_eq!(store.get((-1, 70, 17)), Some(&text("a")));
        store.block_changed((-1, 70, 17), Some("stone"));
        store.block_changed((-2, 71, 17), None);
        assert_eq!((store.entries, store.bytes), (0, 0));
        assert!(store.chunks.is_empty());
    }

    #[test]
    fn the_store_has_limits() {
        let mut store = BlockDataStore::default();
        assert!(!store.set((0, 0, 0), "oak_sign", text(&"x".repeat(MAX_ENTRY_BYTES))));
        store.entries = MAX_ENTRIES;
        assert!(!store.set((0, 0, 0), "oak_sign", text("a")));
        // A column that every player can still be sent, however full its signs are.
        store.entries = 0;
        let full = text(&"x".repeat(10_000));
        let fitted = (0..200).take_while(|&y| store.set((3, y, 3), "oak_sign", full.clone()));
        assert_eq!(fitted.count(), 104);
        assert!(store.set((3, 7, 3), "oak_sign", text("shorter")));
        assert!(
            store.set((3, 104, 3), "oak_sign", full.clone()),
            "there is room again"
        );
        assert!(!store.set((4, 105, 4), "oak_sign", full.clone()));
        assert!(store.set((16, 105, 4), "oak_sign", full), "the next column");
        let column = &store.chunks[&(0, 0)];
        let blocks = column.blocks.values();
        let bytes: usize = blocks
            .map(|entry| encoded(&entry.data).unwrap().len())
            .sum();
        assert_eq!(bytes, column.bytes);
        store.bytes = MAX_TOTAL_BYTES;
        assert!(!store.set((0, 0, 0), "oak_sign", text("a")));
    }

    /// The longest command the screen takes, in letters of three bytes that fit into a string.
    #[test]
    fn a_long_command_is_kept_in_a_format_that_older_versions_leave_alone() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        let mut store = BlockDataStore::default();
        store.set((0, 5, 2), "command_block", text("say hi"));
        assert_eq!(store.encode()[4..6], [1, 0]);
        let long = text(&"x".repeat(32_500));
        assert!(store.set((1, 5, 2), "command_block", long.clone()));
        assert_eq!(store.encode()[4..6], [2, 0]);
        store.save(dir).unwrap();
        let read = BlockDataStore::load(dir).unwrap();
        assert_eq!(read.get((1, 5, 2)), Some(&long));
        assert_eq!(read.chunks, store.chunks);
        // More bytes than a string can have.
        let huge = text(&"\u{20ac}".repeat(32_500));
        assert!(!store.set((2, 5, 2), "command_block", huge));
    }

    #[test]
    fn the_file_keeps_everything_and_survives_nonsense() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        assert_eq!(BlockDataStore::load(dir).unwrap().entries, 0);
        let mut store = BlockDataStore::default();
        store.set((1, -60, 3), "oak_sign", text("ü 😀"));
        store.set((-30, 5, 9), "birch_sign", text("b"));
        store.save(dir).unwrap();
        let read = BlockDataStore::load(dir).unwrap();
        assert_eq!(read.chunks, store.chunks);
        assert_eq!((read.entries, read.bytes), (2, store.bytes));

        let whole = store.encode();
        for len in 0..whole.len() {
            assert!(BlockDataStore::decode(&whole[..len]).is_err());
        }
        // A file of a later Mako stays where it is.
        let mut newer = whole.clone();
        newer[4] = 9;
        fs::write(dir.join(FILE), &newer).unwrap();
        assert!(matches!(
            BlockDataStore::load(dir),
            Err(SaveError::Newer { found: 9, .. })
        ));
        assert_eq!(fs::read(dir.join(FILE)).unwrap(), newer);
        fs::write(dir.join(FILE), &whole[..20]).unwrap();
        assert_eq!(BlockDataStore::load(dir).unwrap().entries, 0);
        assert!(dir.join("block_data.bin.damaged").exists());

        store.save(dir).unwrap();
        assert!(
            !dir.join(FILE).exists(),
            "nothing changed since the last time"
        );
        store.set((1, -60, 3), "oak_sign", text("c"));
        store.save(dir).unwrap();
        let mut read = BlockDataStore::load(dir).unwrap();
        assert!(!read.unsaved);
        read.retain(|_, _| false);
        read.save(dir).unwrap();
        assert!(!dir.join(FILE).exists());
    }
}
