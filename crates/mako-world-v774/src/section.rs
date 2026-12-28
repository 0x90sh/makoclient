//! The blocks of a 16 by 16 by 16 section: one state, a palette with packed indices, or a state
//! a cell.

use mako_protocol::v774::chunk::SECTION_BLOCKS;
use rustc_hash::{FxHashMap, FxHashSet};

use crate::BlockState;

pub(crate) const SMALL_PALETTE: usize = 256;
/// Palettes up to this long are searched in order, longer ones through a map.
const SHORT_PALETTE: usize = 16;
/// The bytes of a section at one bit a cell.
const ONE_BIT_BYTES: usize = SECTION_BLOCKS / 8;

pub(crate) fn cell(x: usize, y: usize, z: usize) -> usize {
    (y << 8) | (z << 4) | x
}

/// A palette index for every cell of a section, packed at 1, 2, 4 or 8 bits, the first cell in
/// the lowest bits of the first byte.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackedCells(Box<[u8]>);

impl PackedCells {
    /// The binary logarithm of the bits a cell that a palette of `len` states needs.
    fn shift_for(len: usize) -> usize {
        match len {
            0..=2 => 0,
            3..=4 => 1,
            5..=16 => 2,
            _ => 3,
        }
    }

    fn zeroed(shift: usize) -> Self {
        Self(vec![0; ONE_BIT_BYTES << shift].into_boxed_slice())
    }

    /// Four bits a cell, laid out like the packet's own longs of four bits a cell.
    pub(crate) fn from_nibble_longs(longs: impl Iterator<Item = u64>) -> Self {
        let mut cells = Self::zeroed(2);
        for (bytes, long) in cells.0.as_chunks_mut::<8>().0.iter_mut().zip(longs) {
            *bytes = long.to_le_bytes();
        }
        cells
    }

    /// Packs one index a cell, each below `len`.
    pub(crate) fn pack(indices: &[u8; SECTION_BLOCKS], len: usize) -> Self {
        let mut cells = Self::zeroed(Self::shift_for(len));
        match cells.shift() {
            0 => join::<8>(indices, &mut cells.0),
            1 => join::<4>(indices, &mut cells.0),
            2 => join::<2>(indices, &mut cells.0),
            _ => cells.0.copy_from_slice(indices),
        }
        cells
    }

    /// The palette index of every cell.
    pub fn unpack(&self, out: &mut [u8; SECTION_BLOCKS]) {
        match self.shift() {
            0 => split::<8>(&self.0, out),
            1 => split::<4>(&self.0, out),
            2 => split::<2>(&self.0, out),
            _ => out.copy_from_slice(&self.0),
        }
    }

    /// The same cells at the width a palette of `len` states needs.
    pub(crate) fn resized(self, len: usize) -> Self {
        if self.shift() == Self::shift_for(len) {
            return self;
        }
        let mut indices = [0; SECTION_BLOCKS];
        self.unpack(&mut indices);
        Self::pack(&indices, len)
    }

    pub(crate) fn bytes(&self) -> &[u8] {
        &self.0
    }

    pub(crate) fn bytes_mut(&mut self) -> &mut [u8] {
        &mut self.0
    }

    #[inline]
    fn shift(&self) -> usize {
        (self.0.len() / ONE_BIT_BYTES).trailing_zeros() as usize & 3
    }

    /// How many states the cells can tell apart.
    fn capacity(&self) -> usize {
        1 << (1 << self.shift())
    }

    #[inline]
    pub(crate) fn get(&self, i: usize) -> usize {
        let shift = self.shift();
        let bit = i << shift;
        let mask = (1usize << (1 << shift)) - 1;
        (usize::from(self.0[bit >> 3]) >> (bit & 7)) & mask
    }

    fn set(&mut self, i: usize, index: usize) {
        let shift = self.shift();
        let bit = i << shift;
        let mask = (1usize << (1 << shift)) - 1;
        let byte = &mut self.0[bit >> 3];
        *byte = ((usize::from(*byte) & !(mask << (bit & 7))) | (index << (bit & 7))) as u8;
    }

    /// The indices of the sixteen cells from `first` on, which starts a row.
    fn row(&self, first: usize) -> [u8; 16] {
        let shift = self.shift();
        let bytes = &self.0[(first << shift) >> 3..][..2 << shift];
        let mask = ((1usize << (1 << shift)) - 1) as u8;
        std::array::from_fn(|x| {
            let bit = x << shift;
            (bytes[bit >> 3] >> (bit & 7)) & mask
        })
    }

    /// Marks the cells of `word` that hold `index`, each in its lowest bit. `ones` has the lowest
    /// bit of every cell set.
    fn matching(&self, word: u64, ones: u64, index: usize) -> u64 {
        let mut differs = word ^ (ones * index as u64);
        let mut step = 1;
        while step < 1 << self.shift() {
            differs |= differs >> step;
            step *= 2;
        }
        !differs & ones
    }

    fn ones(&self) -> u64 {
        u64::MAX / ((1u64 << (1 << self.shift())) - 1)
    }

    fn holds(&self, index: usize) -> bool {
        let ones = self.ones();
        self.0
            .as_chunks::<8>()
            .0
            .iter()
            .any(|&word| self.matching(u64::from_le_bytes(word), ones, index) != 0)
    }

    /// Turns every `from` into `to`.
    fn replace(&mut self, from: usize, to: usize) {
        let ones = self.ones();
        for at in 0..self.0.len() / 8 {
            let word = u64::from_le_bytes(self.0.as_chunks::<8>().0[at]);
            let swapped = word ^ (self.matching(word, ones, from) * (from ^ to) as u64);
            self.0.as_chunks_mut::<8>().0[at] = swapped.to_le_bytes();
        }
    }
}

/// Packs `PER` cells into each byte.
fn join<const PER: usize>(indices: &[u8; SECTION_BLOCKS], out: &mut [u8]) {
    for (byte, cells) in out.iter_mut().zip(indices.as_chunks::<PER>().0) {
        *byte = 0;
        for (i, index) in cells.iter().enumerate() {
            *byte |= index << (i * (8 / PER));
        }
    }
}

fn split<const PER: usize>(bytes: &[u8], out: &mut [u8; SECTION_BLOCKS]) {
    let mask = (1u8 << (8 / PER)) - 1;
    for (byte, cells) in bytes.iter().zip(out.as_chunks_mut::<PER>().0) {
        for (i, cell) in cells.iter_mut().enumerate() {
            *cell = (byte >> (i * (8 / PER))) & mask;
        }
    }
}

/// A section's blocks. `Uniform` is used whenever all cells hold one state
/// and a palette never keeps a state no cell uses, but the palette order may
/// differ between equal sections: equality compares the blocks.
#[derive(Debug, Clone)]
pub enum Section {
    Uniform(BlockState),
    Palette {
        palette: Box<[BlockState]>,
        cells: PackedCells,
    },
    Direct(Box<[BlockState; SECTION_BLOCKS]>),
}

impl Section {
    pub fn from_states(states: &[BlockState; SECTION_BLOCKS]) -> Self {
        let first = states[0];
        if states.iter().all(|&s| s == first) {
            return Self::Uniform(first);
        }
        let mut palette = vec![first];
        let mut lookup: FxHashMap<BlockState, u8> = FxHashMap::default();
        let mut indices = [0u8; SECTION_BLOCKS];
        // Blocks come in runs: most cells hold what the one before them holds.
        let mut last = (first, 0u8);
        for (slot, &state) in indices.iter_mut().zip(states) {
            if state != last.0 {
                let known = if palette.len() <= SHORT_PALETTE {
                    palette.iter().position(|&s| s == state).map(|i| i as u8)
                } else {
                    lookup.get(&state).copied()
                };
                let index = match known {
                    Some(index) => index,
                    None if palette.len() == SMALL_PALETTE => {
                        return Self::Direct(Box::new(*states));
                    }
                    None => {
                        let index = palette.len();
                        palette.push(state);
                        if palette.len() > SHORT_PALETTE {
                            let from = if lookup.is_empty() { 0 } else { index };
                            for (i, &state) in palette.iter().enumerate().skip(from) {
                                lookup.insert(state, i as u8);
                            }
                        }
                        index as u8
                    }
                };
                last = (state, index);
            }
            *slot = last.1;
        }
        let cells = PackedCells::pack(&indices, palette.len());
        Self::Palette {
            palette: palette.into_boxed_slice(),
            cells,
        }
    }

    /// Every cell's state, in the order `from_states` takes them.
    pub fn states(&self) -> Box<[BlockState; SECTION_BLOCKS]> {
        match self {
            Self::Uniform(state) => Box::new([*state; SECTION_BLOCKS]),
            Self::Palette { palette, cells } => {
                let mut indices = [0; SECTION_BLOCKS];
                cells.unpack(&mut indices);
                let mut states = Box::new([0; SECTION_BLOCKS]);
                for (state, index) in states.iter_mut().zip(indices) {
                    *state = palette[usize::from(index)];
                }
                states
            }
            Self::Direct(states) => states.clone(),
        }
    }

    #[inline]
    pub fn get(&self, x: usize, y: usize, z: usize) -> BlockState {
        self.at(cell(x & 15, y & 15, z & 15))
    }

    #[inline]
    pub(crate) fn at(&self, i: usize) -> BlockState {
        match self {
            Self::Uniform(state) => *state,
            Self::Palette { palette, cells } => palette[cells.get(i)],
            Self::Direct(states) => states[i],
        }
    }

    /// The sixteen states of the row at `y` and `z`, by x: cheaper than sixteen `get`s.
    pub fn row(&self, y: usize, z: usize) -> [BlockState; 16] {
        let first = cell(0, y & 15, z & 15);
        match self {
            Self::Uniform(state) => [*state; 16],
            Self::Palette { palette, cells } => {
                cells.row(first).map(|index| palette[usize::from(index)])
            }
            Self::Direct(states) => std::array::from_fn(|x| states[first + x]),
        }
    }

    /// Calls `found` with every cell that holds one of `states`, in cell order.
    pub(crate) fn cells_holding(
        &self,
        states: &FxHashSet<BlockState>,
        mut found: impl FnMut(usize),
    ) {
        match self {
            Self::Uniform(state) => {
                if states.contains(state) {
                    (0..SECTION_BLOCKS).for_each(found);
                }
            }
            Self::Palette { palette, cells } => {
                if !palette.iter().any(|state| states.contains(state)) {
                    return;
                }
                let wanted: Vec<bool> = palette.iter().map(|s| states.contains(s)).collect();
                for i in 0..SECTION_BLOCKS {
                    if wanted[cells.get(i)] {
                        found(i);
                    }
                }
            }
            Self::Direct(cells) => {
                for (i, state) in cells.iter().enumerate() {
                    if states.contains(state) {
                        found(i);
                    }
                }
            }
        }
    }

    pub fn set(&mut self, x: usize, y: usize, z: usize, state: BlockState) {
        let i = cell(x & 15, y & 15, z & 15);
        match self {
            Self::Uniform(old) => {
                if *old != state {
                    let mut cells = PackedCells::zeroed(0);
                    cells.set(i, 1);
                    *self = Self::Palette {
                        palette: Box::new([*old, state]),
                        cells,
                    };
                }
            }
            Self::Palette { palette, cells } => {
                let old = cells.get(i);
                if palette[old] == state {
                    return;
                }
                if let Some(new) = palette.iter().position(|&s| s == state) {
                    cells.set(i, new);
                    if !cells.holds(old) {
                        self.forget(old);
                    }
                    return;
                }
                // Any other index: only the cells that keep `old` are to be found.
                cells.set(i, old ^ 1);
                let still_used = cells.holds(old);
                if !still_used {
                    cells.set(i, old);
                    palette[old] = state;
                } else if palette.len() == SMALL_PALETTE {
                    let mut states = self.states();
                    states[i] = state;
                    *self = Self::Direct(states);
                } else {
                    let new = palette.len();
                    let mut states = std::mem::take(palette).into_vec();
                    states.reserve_exact(1);
                    states.push(state);
                    *palette = states.into_boxed_slice();
                    if new == cells.capacity() {
                        let narrow = std::mem::replace(cells, PackedCells(Box::default()));
                        *cells = narrow.resized(new + 1);
                    }
                    cells.set(i, new);
                }
            }
            Self::Direct(states) => {
                let old = std::mem::replace(&mut states[i], state);
                if old != state && !states.contains(&old) {
                    *self = Self::from_states(states);
                }
            }
        }
    }

    /// Drops palette entry `index`, which no cell uses any more; the last entry takes its place.
    fn forget(&mut self, index: usize) {
        let Self::Palette { palette, cells } = self else {
            return;
        };
        let mut states = std::mem::take(palette).into_vec();
        let last = states.len() - 1;
        states.swap_remove(index);
        if let [only] = states[..] {
            *self = Self::Uniform(only);
            return;
        }
        if index != last {
            cells.replace(last, index);
        }
        *palette = states.into_boxed_slice();
    }
}

impl PartialEq for Section {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Uniform(a), Self::Uniform(b)) => a == b,
            (
                Self::Palette { palette, cells },
                Self::Palette {
                    palette: other_palette,
                    cells: other_cells,
                },
            ) if palette == other_palette && cells == other_cells => true,
            _ => (0..SECTION_BLOCKS).all(|i| self.at(i) == other.at(i)),
        }
    }
}

impl Eq for Section {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_and_state_lists_agree_with_single_reads() {
        for kinds in [1, 2, 3, 5, 17, 300] {
            let states: [BlockState; SECTION_BLOCKS] =
                std::array::from_fn(|i| ((i * 7) ^ (i >> 5)) as u32 % kinds + 9);
            let section = Section::from_states(&states);
            assert_eq!(*section.states(), states, "{kinds}");
            for y in 0..16 {
                for z in 0..16 {
                    let single: [BlockState; 16] = std::array::from_fn(|x| section.get(x, y, z));
                    assert_eq!(section.row(y, z), single, "{kinds}: {y} {z}");
                    assert_eq!(single[..], states[cell(0, y, z)..][..16]);
                }
            }
        }
    }

    #[test]
    fn cells_use_no_more_bits_than_their_palette_needs() {
        for (kinds, bytes) in [
            (2, 512),
            (3, 1024),
            (4, 1024),
            (5, 2048),
            (16, 2048),
            (17, 4096),
        ] {
            let states: [BlockState; SECTION_BLOCKS] = std::array::from_fn(|i| i as u32 % kinds);
            let Section::Palette { cells, .. } = Section::from_states(&states) else {
                panic!("{kinds} states need a palette");
            };
            assert_eq!(cells.bytes().len(), bytes, "{kinds}");
        }
    }

    #[test]
    fn a_growing_and_shrinking_palette_keeps_every_other_cell() {
        let mut states = [0; SECTION_BLOCKS];
        let mut section = Section::Uniform(0);
        // Past each width (2, 4, 16 and 256 states), then back to one state.
        for i in 0..300 {
            states[i * 13] = i as u32;
            let i = i * 13;
            section.set(i & 15, i >> 8, (i >> 4) & 15, states[i]);
            assert_eq!(*section.states(), states, "{i}");
        }
        assert!(matches!(section, Section::Direct(_)));
        for i in 0..300 {
            let i = i * 13;
            states[i] = 0;
            section.set(i & 15, i >> 8, (i >> 4) & 15, 0);
            assert_eq!(*section.states(), states, "{i}");
        }
        assert_eq!(section, Section::Uniform(0));
        assert!(matches!(section, Section::Uniform(0)));
    }
}
