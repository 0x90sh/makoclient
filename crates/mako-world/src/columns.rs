use rustc_hash::{FxHashMap, FxHashSet};

use crate::{BlockState, Column, ColumnPos, SECTIONS_PER_COLUMN};

const FIRST_SIDE: usize = 8;
const MAX_SIDE: usize = 256;

/// Whether blocks of this kind do something on a random tick: grass, saplings, leaves, crops, farmland, cactus
/// and sugar cane.
pub fn takes_random_ticks(state: BlockState) -> bool {
    matches!(state.id(), 2 | 6 | 18 | 59 | 60 | 81 | 83 | 141 | 142 | 161)
}

#[derive(Debug)]
pub(crate) struct Loaded {
    pub(crate) pos: ColumnPos,
    pub(crate) revision: u32,
    /// One bit per section that can hold such a block. A bit may stay when the last one is gone.
    pub(crate) ticking: u16,
    pub(crate) column: Column,
    /// Per section, the kinds of cells (inside, or at which faces) a running relight has
    /// already reported as dirty. All zero between relights.
    pub(crate) noted: [u32; SECTIONS_PER_COLUMN],
}

/// The loaded columns in a square grid that wraps around, so finding one is an index and a
/// position check instead of a hash probe. A column whose cell is taken (only possible when
/// two columns are at least a grid width apart) waits in `far`. `order` keeps the iteration
/// order a hash map keyed by position has, because some callers walk the columns with a
/// random number generator in hand.
#[derive(Debug, Default)]
pub(crate) struct Columns {
    cells: Vec<Option<Box<Loaded>>>,
    mask: i32,
    shift: u32,
    far: FxHashMap<ColumnPos, Box<Loaded>>,
    order: FxHashSet<ColumnPos>,
}

impl Columns {
    #[inline]
    fn cell(&self, pos: ColumnPos) -> usize {
        (((pos.z & self.mask) << self.shift) | (pos.x & self.mask)) as usize
    }

    #[inline]
    pub(crate) fn loaded(&self, pos: ColumnPos) -> Option<&Loaded> {
        match self.cells.get(self.cell(pos)) {
            Some(Some(loaded)) if loaded.pos == pos => Some(loaded),
            _ if self.far.is_empty() => None,
            _ => self.far.get(&pos).map(Box::as_ref),
        }
    }

    #[inline]
    pub(crate) fn get(&self, pos: ColumnPos) -> Option<&Column> {
        self.loaded(pos).map(|loaded| &loaded.column)
    }

    #[inline]
    pub(crate) fn loaded_mut(&mut self, pos: ColumnPos) -> Option<&mut Loaded> {
        let cell = self.cell(pos);
        match self.cells.get_mut(cell) {
            Some(Some(loaded)) if loaded.pos == pos => Some(loaded),
            _ if self.far.is_empty() => None,
            _ => self.far.get_mut(&pos).map(Box::as_mut),
        }
    }

    #[inline]
    pub(crate) fn get_mut(&mut self, pos: ColumnPos) -> Option<&mut Column> {
        self.loaded_mut(pos).map(|loaded| &mut loaded.column)
    }

    pub(crate) fn len(&self) -> usize {
        self.order.len()
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = (&ColumnPos, &Column)> {
        self.order
            .iter()
            .filter_map(move |pos| self.get(*pos).map(|column| (pos, column)))
    }

    pub(crate) fn all_mut(&mut self) -> impl Iterator<Item = &mut Loaded> {
        self.cells
            .iter_mut()
            .flatten()
            .chain(self.far.values_mut())
            .map(Box::as_mut)
    }

    pub(crate) fn insert(&mut self, pos: ColumnPos, revision: u32, column: Column) {
        self.order.insert(pos);
        let ticking = (0..).zip(&column.sections).fold(0, |mask, (y, section)| {
            let ticks = section
                .as_ref()
                .is_some_and(|section| section.may_contain(takes_random_ticks));
            mask | u16::from(ticks) << y
        });
        if let Some(loaded) = self.loaded_mut(pos) {
            loaded.revision = revision;
            loaded.ticking = ticking;
            loaded.column = column;
            return;
        }
        if self.cells.is_empty() {
            self.set_side(FIRST_SIDE);
        }
        while self.cells[self.cell(pos)].is_some()
            && self.cells.len() < MAX_SIDE * MAX_SIDE
            && self.order.len() * 4 > self.cells.len()
        {
            self.grow();
        }
        self.store(Box::new(Loaded {
            pos,
            revision,
            ticking,
            column,
            noted: [0; SECTIONS_PER_COLUMN],
        }));
    }

    pub(crate) fn remove(&mut self, pos: ColumnPos) -> Option<Column> {
        self.order.remove(&pos);
        let cell = self.cell(pos);
        let near = self
            .cells
            .get_mut(cell)
            .and_then(|slot| slot.take_if(|loaded| loaded.pos == pos));
        let loaded = match near {
            Some(loaded) => {
                self.refill(cell);
                loaded
            }
            None => self.far.remove(&pos)?,
        };
        Some(loaded.column)
    }

    fn refill(&mut self, cell: usize) {
        let waiting = self.far.keys().copied().find(|&pos| self.cell(pos) == cell);
        if let Some(loaded) = waiting.and_then(|pos| self.far.remove(&pos)) {
            self.cells[cell] = Some(loaded);
        }
    }

    fn store(&mut self, loaded: Box<Loaded>) {
        let cell = self.cell(loaded.pos);
        if self.cells[cell].is_none() {
            self.cells[cell] = Some(loaded);
        } else {
            self.far.insert(loaded.pos, loaded);
        }
    }

    fn set_side(&mut self, side: usize) {
        self.cells.resize_with(side * side, || None);
        self.mask = side as i32 - 1;
        self.shift = side.trailing_zeros();
    }

    fn grow(&mut self) {
        let near = std::mem::take(&mut self.cells);
        let far = std::mem::take(&mut self.far);
        self.set_side((self.mask as usize + 1) * 2);
        for loaded in near.into_iter().flatten().chain(far.into_values()) {
            self.store(loaded);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: i32, z: i32) -> ColumnPos {
        ColumnPos { x, z }
    }

    #[test]
    fn a_wide_square_of_columns_is_found_and_removed() {
        let mut columns = Columns::default();
        assert!(columns.get(at(0, 0)).is_none());
        let square: Vec<_> = (-20..20)
            .flat_map(|x| (-20..20).map(move |z| at(x, z)))
            .collect();
        for (revision, &pos) in square.iter().enumerate() {
            columns.insert(pos, revision as u32, Column::empty());
        }
        assert!(columns.far.is_empty());
        for (revision, &pos) in square.iter().enumerate() {
            assert_eq!(
                columns.loaded(pos).map(|loaded| loaded.revision),
                Some(revision as u32)
            );
        }
        assert!(columns.get(at(20, 0)).is_none());
        assert!(columns.get(at(0, -21)).is_none());
        assert_eq!(columns.iter().count(), square.len());
        assert_eq!(columns.all_mut().count(), square.len());
        for &pos in &square {
            assert!(columns.remove(pos).is_some());
            assert!(columns.remove(pos).is_none());
        }
        assert_eq!(columns.iter().count(), 0);
    }

    #[test]
    fn columns_that_share_a_cell_are_all_kept() {
        let mut columns = Columns::default();
        let far: Vec<_> = (0..5).map(|i| at(i * 4096, -i * 8192)).collect();
        for (revision, &pos) in far.iter().enumerate() {
            columns.insert(pos, revision as u32, Column::empty());
        }
        assert_eq!(columns.far.len(), 4);
        assert!(columns.remove(far[0]).is_some());
        assert_eq!(columns.far.len(), 3);
        for (revision, &pos) in far.iter().enumerate().skip(1) {
            let loaded = columns.loaded_mut(pos).expect("still loaded");
            assert_eq!((loaded.pos, loaded.revision), (pos, revision as u32));
        }
        columns.insert(far[3], 9, Column::empty());
        assert_eq!(
            columns.loaded(far[3]).map(|loaded| loaded.revision),
            Some(9)
        );
        assert_eq!(columns.iter().count(), 4);
    }

    #[test]
    fn columns_are_walked_in_the_order_of_a_hash_map() {
        let mut columns = Columns::default();
        let mut map: FxHashMap<ColumnPos, ()> = FxHashMap::default();
        for i in 0..300 {
            let pos = at(i * 7 % 41 - 20, i * 13 % 37 - 18);
            columns.insert(pos, 1, Column::empty());
            map.insert(pos, ());
            if i % 5 == 0 {
                let gone = at(i % 41 - 20, i % 37 - 18);
                assert_eq!(columns.remove(gone).is_some(), map.remove(&gone).is_some());
            }
        }
        assert!(columns.iter().map(|(pos, _)| pos).eq(map.keys()));
    }
}
