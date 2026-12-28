//! The blocks of a section and of the cells around it, once as they are and once as one bit per
//! cell. A few operations on the bits tell for 16 cells at once which faces can be seen, so the
//! mesher only visits cells that draw something.

use mako_world::{BlockState, SECTION_SIZE};

use super::snapshot::{PAD, PAD_LAYER, PAD_VOLUME, SectionSnapshot, pad_index};
use super::states::{
    CUBE, CUBE_SHIFT, LAVA, LEAVES, LIT_FROM_AROUND, OCCLUDES, SPECIAL, STILL, StateBits, WATER,
};
use super::{FACES, POSITIVE_FACES};

/// All cells of a padded row.
pub(super) const WHOLE: u32 = (1 << PAD) - 1;
/// Those of the section itself.
pub(super) const INNER: u32 = WHOLE & !(1 | 1 << (PAD - 1));

const LIQUIDS: [fn(&Row) -> u32; 2] = [|row| row.water, |row| row.lava];

/// A padded row of cells along x, the cell before the section in bit 0.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Row {
    /// Cells that hide the faces of their neighbours. With Fast graphics leaves do too.
    pub(super) full: u32,
    pub(super) cubes: u32,
    pub(super) leaves: u32,
    pub(super) water: u32,
    pub(super) lava: u32,
    pub(super) still: u32,
    pub(super) special: u32,
    pub(super) lit_from_around: u32,
}

impl Row {
    fn new(states: &[BlockState; PAD], bits: &StateBits, fancy: bool) -> Self {
        let first = states[0];
        let differs = states
            .iter()
            .fold(0, |differs, s| differs | (s.0 ^ first.0));
        let mut row = if differs == 0 {
            let all = bits.of(first);
            let cells = |flag: u32| if all & flag != 0 { WHOLE } else { 0 };
            Self {
                full: cells(OCCLUDES),
                cubes: cells(CUBE),
                leaves: cells(LEAVES),
                water: cells(WATER),
                lava: cells(LAVA),
                still: cells(STILL),
                special: cells(SPECIAL),
                lit_from_around: cells(LIT_FROM_AROUND),
            }
        } else {
            Self::mixed(states, bits)
        };
        if !fancy {
            row.full |= row.leaves;
        }
        row
    }

    fn mixed(states: &[BlockState; PAD], bits: &StateBits) -> Self {
        // Most rows only hold air and cubes, so those two are gathered in one word.
        let (mut common, mut seen) = (0u64, 0);
        for (x, state) in states.iter().enumerate() {
            let state = bits.of(*state);
            common |= u64::from(state & (OCCLUDES | CUBE)) << x;
            seen |= state;
        }
        let mut row = Self {
            full: common as u32 & WHOLE,
            cubes: (common >> CUBE_SHIFT) as u32 & WHOLE,
            ..Self::default()
        };
        if seen & (LEAVES | WATER | LAVA | SPECIAL | LIT_FROM_AROUND) != 0 {
            for (x, state) in states.iter().enumerate() {
                let state = bits.of(*state);
                let cell = |flag: u32| u32::from(state & flag != 0) << x;
                row.leaves |= cell(LEAVES);
                row.water |= cell(WATER);
                row.lava |= cell(LAVA);
                row.still |= cell(STILL);
                row.special |= cell(SPECIAL);
                row.lit_from_around |= cell(LIT_FROM_AROUND);
            }
        }
        row
    }
}

pub(super) struct Blocks {
    pub(super) states: Box<[BlockState; PAD_VOLUME]>,
    pub(super) rows: Box<[Row; PAD_LAYER]>,
    pub(super) any_lit_from_around: bool,
}

impl Blocks {
    pub(super) fn new() -> Self {
        Self {
            states: Box::new([BlockState::AIR; PAD_VOLUME]),
            rows: Box::new([Row::default(); PAD_LAYER]),
            any_lit_from_around: false,
        }
    }

    pub(super) fn load(&mut self, snap: &SectionSnapshot, bits: &StateBits, fancy: bool) {
        let states = self.states.as_chunks_mut::<PAD>().0.iter_mut();
        let mut lit_from_around = 0;
        for (at, (states, row)) in states.zip(self.rows.iter_mut()).enumerate() {
            *row = if snap.copy_states(at / PAD, at % PAD, states) {
                Row::new(states, bits, fancy)
            } else {
                Row::default()
            };
            lit_from_around |= row.lit_from_around;
        }
        self.any_lit_from_around = lit_from_around != 0;
    }

    /// The cells of the section one can see through, by y and z.
    pub(super) fn open_rows(&self) -> [u16; SECTION_SIZE * SECTION_SIZE] {
        std::array::from_fn(|at| {
            let row = &self.rows[row_index(at / SECTION_SIZE, at % SECTION_SIZE)];
            !(row.full >> 1) as u16
        })
    }
}

pub(super) const fn row_index(y: usize, z: usize) -> usize {
    pad_index(0, y, z) / PAD
}

/// The faces to draw of a row of cells, by direction.
pub(super) struct RowFaces {
    /// Faces of cubes and liquids.
    pub(super) shown: [u32; FACES],
    /// Those of them that lie between two leaf blocks with Fancy graphics.
    pub(super) shared: [u32; FACES],
    /// Cells with a neighbour that hides faces.
    pub(super) covered: [u32; FACES],
    /// Liquid cells without the same liquid above them.
    pub(super) surface: u32,
    /// Those of them whose top is flat and still because everything around them is the same.
    pub(super) calm: u32,
    pub(super) special: u32,
}

impl RowFaces {
    /// `None` when nothing in the row can be seen.
    pub(super) fn new(rows: &[Row; PAD_LAYER], r: usize) -> Option<Self> {
        let row = &rows[r];
        let beside = [&rows[r + PAD], &rows[r - PAD], &rows[r - 1], &rows[r + 1]];
        let buried = beside
            .iter()
            .fold(row.full >> 1 & row.full << 1, |all, row| all & row.full);
        let candidates = (row.cubes & !buried) | row.special | row.water | row.lava;
        if candidates & INNER == 0 {
            return None;
        }
        let towards = |cells: fn(&Row) -> u32| -> [u32; FACES] {
            let [up, down, north, south] = beside.map(cells);
            [up, down, north, south, cells(row) >> 1, cells(row) << 1]
        };
        let covered = towards(|row| row.full);
        let cubes = row.cubes & INNER;
        let mut faces = Self {
            shown: covered.map(|covered| cubes & !covered),
            shared: [0; FACES],
            covered,
            surface: 0,
            calm: 0,
            special: row.special & INNER,
        };
        let leaves = row.leaves & INNER;
        if leaves != 0 {
            faces.share_leaves(leaves, towards(|row| row.leaves));
        }
        for liquid in LIQUIDS {
            let own = liquid(row) & INNER;
            if own == 0 {
                continue;
            }
            let same = towards(liquid);
            for (shown, (covered, same)) in faces.shown.iter_mut().zip(covered.iter().zip(same)) {
                *shown |= own & !(covered | same);
            }
            let surface = own & !same[0];
            if surface != 0 {
                faces.surface |= surface;
                faces.calm |= surface & calm_cells(rows, r, liquid);
            }
        }
        Some(faces)
    }

    /// Fancy leaves keep the faces between two leaf blocks, but both blocks would draw one on the
    /// same plane. The cutout pass draws both sides, so the two copies fight over depth and
    /// flicker as the camera moves. The shared face is drawn once, by the lower block, and always.
    fn share_leaves(&mut self, leaves: u32, beside: [u32; FACES]) {
        for face in 0..FACES {
            let touching = self.shown[face] & leaves & beside[face];
            if POSITIVE_FACES[face] {
                self.shared[face] = touching;
            } else {
                self.shown[face] &= !touching;
            }
        }
    }

    /// Cells that draw anything.
    pub(super) fn cells(&self) -> u32 {
        let shown = self.shown.iter().fold(0, |any, shown| any | shown);
        shown | self.surface | self.special
    }
}

/// Cells with a source or falling liquid of one kind in all nine cells around them on their
/// layer, and none of that liquid in the nine above.
fn calm_cells(rows: &[Row; PAD_LAYER], r: usize, liquid: fn(&Row) -> u32) -> u32 {
    let still = |r: usize| liquid(&rows[r]) & rows[r].still;
    let layer = still(r - 1) & still(r) & still(r + 1);
    let above = liquid(&rows[r + PAD - 1]) | liquid(&rows[r + PAD]) | liquid(&rows[r + PAD + 1]);
    layer & layer << 1 & layer >> 1 & !(above | above << 1 | above >> 1)
}

#[cfg(test)]
mod tests {
    use super::super::states::state_bits;
    use super::*;

    const STONE: BlockState = BlockState::new(1, 0);
    const LEAVES: BlockState = BlockState::new(18, 0);
    const SLAB: BlockState = BlockState::new(44, 0);
    const WATER: BlockState = BlockState::new(9, 0);

    fn row(states: [BlockState; PAD], fancy: bool) -> Row {
        Row::new(&states, state_bits(), fancy)
    }

    fn rows_of(f: impl Fn(usize) -> BlockState) -> Box<[Row; PAD_LAYER]> {
        Box::new(std::array::from_fn(|at| row([f(at); PAD], true)))
    }

    #[test]
    fn a_row_of_one_block_has_the_same_bits_as_a_mixed_one() {
        for state in (0..4096).map(BlockState) {
            for fancy in [false, true] {
                let whole = row([state; PAD], fancy);
                for hole in 0..PAD {
                    let mut states = [state; PAD];
                    states[hole] = BlockState::AIR;
                    let mixed = row(states, fancy);
                    let cut = |cells: u32| cells & !(1 << hole);
                    assert_eq!(
                        mixed,
                        Row {
                            full: cut(whole.full),
                            cubes: cut(whole.cubes),
                            leaves: cut(whole.leaves),
                            water: cut(whole.water),
                            lava: cut(whole.lava),
                            still: cut(whole.still),
                            special: cut(whole.special),
                            lit_from_around: cut(whole.lit_from_around),
                        },
                        "{state:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn fast_leaves_hide_faces_and_slabs_ask_for_light() {
        assert_eq!(row([LEAVES; PAD], true).full, 0);
        assert_eq!(row([LEAVES; PAD], false).full, WHOLE);
        let slab = row([SLAB; PAD], true);
        assert_eq!((slab.special, slab.lit_from_around), (WHOLE, WHOLE));
    }

    #[test]
    fn buried_rows_draw_nothing_and_a_gap_opens_the_cells_around_it() {
        let r = row_index(4, 4);
        assert!(RowFaces::new(&rows_of(|_| STONE), r).is_none());
        assert!(RowFaces::new(&rows_of(|_| BlockState::AIR), r).is_none());
        let above = |at: usize| {
            if at == r + PAD {
                BlockState::AIR
            } else {
                STONE
            }
        };
        let faces = RowFaces::new(&rows_of(above), r).unwrap();
        assert_eq!(faces.shown, [INNER, 0, 0, 0, 0, 0]);
        assert_eq!(faces.cells(), INNER);
    }

    #[test]
    fn deep_water_draws_nothing_and_a_wide_surface_is_calm() {
        let r = row_index(4, 4);
        let deep = RowFaces::new(&rows_of(|_| WATER), r).unwrap();
        assert_eq!(deep.cells(), 0);
        let sea = |at: usize| if at / PAD > 5 { BlockState::AIR } else { WATER };
        let faces = RowFaces::new(&rows_of(sea), r).unwrap();
        assert_eq!((faces.surface, faces.calm), (INNER, INNER));
        assert_eq!(faces.shown, [INNER, 0, 0, 0, 0, 0]);
        let shore = |at: usize| if at == r + 1 { STONE } else { sea(at) };
        let faces = RowFaces::new(&rows_of(shore), r).unwrap();
        assert_eq!((faces.surface, faces.calm), (INNER, 0));
    }
}
