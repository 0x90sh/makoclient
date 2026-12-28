use std::collections::BTreeMap;

use mako_world::{BlockState, Column, SECTION_VOLUME, SECTIONS_PER_COLUMN, Section};
use rustc_hash::FxHashMap;

pub const DEFAULT_CAP_MIB: u32 = 512;
pub const MAX_CAP_MIB: u32 = 16_384;
const MIB: usize = 1 << 20;
const SECTION_BYTES: usize = SECTION_VOLUME * 2;
const DROPPED_PER_PUT: usize = 64;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RamStats {
    pub columns: usize,
    pub bytes: usize,
    pub hits: u64,
    pub misses: u64,
}

struct Entry {
    seq: u64,
    data: Box<[u8]>,
}

#[derive(Default)]
pub struct RamStore {
    entries: FxHashMap<(i32, i32), Entry>,
    order: BTreeMap<u64, (i32, i32)>,
    bytes: usize,
    cap: usize,
    hits: u64,
    misses: u64,
}

impl RamStore {
    pub fn set_cap(&mut self, cap: usize) {
        self.cap = cap;
        self.trim();
    }

    pub fn put(&mut self, pos: (i32, i32), seq: u64, data: Box<[u8]>) {
        if data.len() > self.cap {
            return;
        }
        if let Some(old) = self.entries.get(&pos) {
            if old.seq > seq {
                return;
            }
            self.remove(pos);
        }
        self.bytes += data.len();
        self.order.insert(seq, pos);
        self.entries.insert(pos, Entry { seq, data });
        self.trim();
        if mako_sysmem::memory_is_short() {
            self.give_way();
        }
    }

    pub fn take(&mut self, pos: (i32, i32), seq: u64) -> Option<Box<[u8]>> {
        if self.entries.get(&pos).is_some_and(|entry| entry.seq == seq) {
            self.hits += 1;
            return self.remove(pos);
        }
        self.misses += 1;
        None
    }

    pub fn stats(&self) -> RamStats {
        RamStats {
            columns: self.entries.len(),
            bytes: self.bytes,
            hits: self.hits,
            misses: self.misses,
        }
    }

    fn remove(&mut self, pos: (i32, i32)) -> Option<Box<[u8]>> {
        let entry = self.entries.remove(&pos)?;
        self.order.remove(&entry.seq);
        self.bytes -= entry.data.len();
        Some(entry.data)
    }

    fn trim(&mut self) {
        while self.bytes > self.cap && self.drop_oldest() {}
    }

    /// When the machine runs out of memory, only a quarter of the store stays. Every call drops a
    /// few columns, so nobody waits long for the lock around the store.
    fn give_way(&mut self) {
        for _ in 0..DROPPED_PER_PUT {
            if self.bytes <= self.cap / 4 || !self.drop_oldest() {
                break;
            }
        }
    }

    fn drop_oldest(&mut self) -> bool {
        let Some((_, pos)) = self.order.pop_first() else {
            return false;
        };
        if let Some(entry) = self.entries.remove(&pos) {
            self.bytes -= entry.data.len();
        }
        true
    }
}

pub fn cap_bytes(setting_mib: u32, total_memory: Option<u64>) -> usize {
    let wanted = setting_mib.min(MAX_CAP_MIB) as usize * MIB;
    match total_memory.and_then(|total| usize::try_from(total / 8).ok()) {
        Some(limit) => wanted.min(limit),
        None => wanted,
    }
}

pub fn pack(column: &Column) -> Box<[u8]> {
    let mut mask = 0u16;
    let mut raw = Vec::new();
    raw.extend_from_slice(&mask.to_le_bytes());
    for (y, section) in column.sections.iter().enumerate() {
        let Some(section) = section.as_ref().filter(|section| !section.is_empty()) else {
            continue;
        };
        mask |= 1 << y;
        raw.reserve(SECTION_BYTES);
        for state in section.blocks() {
            raw.extend_from_slice(&state.0.to_le_bytes());
        }
    }
    raw[..2].copy_from_slice(&mask.to_le_bytes());
    lz4_flex::block::compress_prepend_size(&raw).into_boxed_slice()
}

pub fn unpack(data: &[u8]) -> Option<Column> {
    let raw = lz4_flex::block::decompress_size_prepended(data).ok()?;
    let (head, body) = raw.split_first_chunk::<2>()?;
    let mask = u16::from_le_bytes(*head);
    if body.len() != mask.count_ones() as usize * SECTION_BYTES {
        return None;
    }
    let mut column = Column::empty();
    let (mut sections, _) = body.as_chunks::<SECTION_BYTES>();
    for y in (0..SECTIONS_PER_COLUMN).filter(|y| mask & (1 << y) != 0) {
        let (bytes, rest) = sections.split_first()?;
        sections = rest;
        let mut states = Box::new([BlockState::AIR; SECTION_VOLUME]);
        for (slot, pair) in states.iter_mut().zip(bytes.as_chunks::<2>().0) {
            *slot = BlockState(u16::from_le_bytes(*pair));
        }
        column.sections[y] = Some(Section::from_states(states));
    }
    Some(column)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn column_with(blocks: &[(usize, usize, usize, BlockState)]) -> Column {
        let mut column = Column::empty();
        for &(x, y, z, state) in blocks {
            column.sections[y >> 4]
                .get_or_insert_with(Section::empty)
                .set(x, y & 15, z, state);
        }
        column
    }

    #[test]
    fn a_packed_column_unpacks_to_the_same_blocks() {
        let column = column_with(&[
            (0, 0, 0, BlockState::new(7, 0)),
            (5, 70, 9, BlockState::new(20, 0)),
            (15, 255, 15, BlockState::new(35, 14)),
        ]);
        let back = unpack(&pack(&column)).expect("unpack");
        for y in 0..SECTIONS_PER_COLUMN {
            let blocks = |c: &Column| c.sections[y].as_ref().map(|s| s.blocks().to_vec());
            assert_eq!(blocks(&back), blocks(&column), "section {y}");
        }
    }

    #[test]
    fn broken_data_unpacks_to_nothing() {
        let packed = pack(&column_with(&[(1, 1, 1, BlockState::new(1, 0))]));
        assert!(unpack(&packed[..packed.len() / 2]).is_none());
        assert!(unpack(&[]).is_none());
    }

    #[test]
    fn the_least_recently_left_columns_go_first() {
        let mut store = RamStore::default();
        store.set_cap(10);
        store.put((0, 0), 1, vec![0; 4].into());
        store.put((1, 0), 2, vec![0; 4].into());
        store.put((2, 0), 3, vec![0; 4].into());
        assert_eq!(store.stats().columns, 2);
        assert!(store.take((0, 0), 1).is_none());
        assert!(store.take((1, 0), 2).is_some());
        assert!(store.take((2, 0), 2).is_none());
        assert!(store.take((2, 0), 3).is_some());
        assert_eq!(
            store.stats(),
            RamStats {
                columns: 0,
                bytes: 0,
                hits: 2,
                misses: 2
            }
        );
    }

    #[test]
    fn a_short_machine_keeps_the_newest_quarter() {
        let mut store = RamStore::default();
        store.set_cap(400);
        for x in 0..400 {
            store.put((x, 0), x as u64, vec![0].into());
        }
        while store.stats().bytes > 100 {
            let before = store.stats().columns;
            store.give_way();
            assert!(before - store.stats().columns <= DROPPED_PER_PUT);
            assert!(store.stats().columns < before);
        }
        store.give_way();
        assert_eq!(store.stats().columns, 100);
        assert!(store.take((399, 0), 399).is_some());
        assert!(store.take((299, 0), 299).is_none());
    }

    #[test]
    fn an_older_copy_never_replaces_a_newer_one() {
        let mut store = RamStore::default();
        store.set_cap(100);
        store.put((0, 0), 5, vec![5].into());
        store.put((0, 0), 4, vec![4].into());
        assert_eq!(store.take((0, 0), 5).as_deref(), Some(&[5][..]));
        store.put((0, 0), 6, vec![6].into());
        store.put((0, 0), 7, vec![7, 7].into());
        assert_eq!(store.stats().bytes, 2);
        store.set_cap(1);
        assert_eq!(store.stats().columns, 0);
    }

    #[test]
    fn the_cap_follows_the_setting_and_the_machine() {
        assert_eq!(cap_bytes(512, None), 512 * MIB);
        assert_eq!(cap_bytes(512, Some(1 << 30)), 128 * MIB);
        assert_eq!(cap_bytes(0, Some(1 << 34)), 0);
    }
}
