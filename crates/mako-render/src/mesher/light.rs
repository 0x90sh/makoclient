//! The light on the corners of block faces.
//!
//! A cell is one 16 bit word: the sky level in bits 0 to 5, the block level in bits 6 to 11 and
//! one shading cell in bits 12 to 14. The sum of the four cells at a corner still fits into the
//! word, so sky light, block light and ambient occlusion of a corner are three additions.

use crate::vertex::{AO_SHIFT, BLOCK_LIGHT_SHIFT};

use super::FACE_OFFSETS;
use super::rows::{Blocks, Row, WHOLE};
use super::snapshot::{BLOCK_LEVEL_SHIFT, PAD, PAD_LAYER, PAD_VOLUME, SectionSnapshot};
use super::{FACE_CORNER_SLOTS, FACE_TANGENTS, FACES};

const LEVEL: u16 = (1 << BLOCK_LEVEL_SHIFT) - 1;
const LEVELS: u16 = LEVEL << BLOCK_LEVEL_SHIFT | LEVEL;
const SHADES_SHIFT: u32 = 2 * BLOCK_LEVEL_SHIFT;
/// The cell shades the corners beside it. Leaves do, Fancy or Fast (real 1.8.9 frames with
/// smooth lighting max, run 51073332905).
const SHADES: u16 = 1 << SHADES_SHIFT;
/// The cell shows the brightest light around it instead of its own.
const FROM_AROUND: u16 = 1 << 15;

/// The eight cells around the one a face looks at, by the first and the second tangent.
const RING: [[isize; 8]; FACES] = ring();
/// The two side cells and the far cell of every face corner in [`RING`].
const CORNER_CELLS: [[[usize; 3]; 4]; FACES] = corner_cells();

const fn ring() -> [[isize; 8]; FACES] {
    let mut out = [[0; 8]; FACES];
    let mut face = 0;
    while face < FACES {
        let [t1, t2] = FACE_TANGENTS[face];
        let mut at = 0;
        while at < 8 {
            let cell = if at < 4 { at } else { at + 1 };
            out[face][at] = (cell as isize / 3 - 1) * t1 + (cell as isize % 3 - 1) * t2;
            at += 1;
        }
        face += 1;
    }
    out
}

/// The place in the ring of the cell at the slots `a` and `b` (0 to 2 on each tangent).
const fn ring_place(a: usize, b: usize) -> usize {
    let cell = a * 3 + b;
    if cell < 4 { cell } else { cell - 1 }
}

const fn corner_cells() -> [[[usize; 3]; 4]; FACES] {
    let mut out = [[[0; 3]; 4]; FACES];
    let mut face = 0;
    while face < FACES {
        let mut corner = 0;
        while corner < 4 {
            let [a, b] = FACE_CORNER_SLOTS[face][corner];
            out[face][corner] = [ring_place(a, 1), ring_place(1, b), ring_place(a, b)];
            corner += 1;
        }
        face += 1;
    }
    out
}

/// The light of a face corner: four times the levels and the number of cells that shade it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Corner(u16);

impl Corner {
    const fn flat(cell: u16) -> Self {
        Self((cell & LEVELS) << 2)
    }

    /// The third word of a vertex of a terrain face.
    pub(super) const fn vertex_bits(self) -> u32 {
        let light = self.light();
        light.sky | light.block << BLOCK_LIGHT_SHIFT | light.ao << AO_SHIFT
    }

    pub(super) const fn light(self) -> VertexLight {
        VertexLight {
            sky: (self.0 & LEVEL) as u32 * 4,
            block: (self.0 >> BLOCK_LEVEL_SHIFT & LEVEL) as u32 * 4,
            ao: (self.0 >> SHADES_SHIFT) as u32,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct VertexLight {
    pub(super) sky: u32,
    pub(super) block: u32,
    pub(super) ao: u32,
}

fn brightest(a: u16, b: u16) -> u16 {
    let sky = (a & LEVEL).max(b & LEVEL);
    let block = (a >> BLOCK_LEVEL_SHIFT & LEVEL).max(b >> BLOCK_LEVEL_SHIFT & LEVEL);
    sky | block << BLOCK_LEVEL_SHIFT
}

/// The light of all cells of a section and around it. Layers are only read when a face of the
/// section looks at them, so buried and empty sections never touch their light.
pub(super) struct LightCells {
    cells: Box<[u16; PAD_VOLUME]>,
    ready: u32,
}

impl LightCells {
    pub(super) fn new() -> Self {
        Self {
            cells: Box::new([0; PAD_VOLUME]),
            ready: 0,
        }
    }

    pub(super) fn reset(&mut self) {
        self.ready = 0;
    }

    /// Reads the layers that light the faces of the blocks on the section's layer `y`.
    pub(super) fn ready_for(&mut self, y: usize, snap: &SectionSnapshot, blocks: &Blocks) {
        let (first, last) = if blocks.any_lit_from_around {
            (y.saturating_sub(1), (y + 3).min(PAD - 1))
        } else {
            (y, y + 2)
        };
        let wanted = (2 << last) - (1 << first);
        let mut missing = wanted & !self.ready;
        self.ready |= wanted;
        while missing != 0 {
            let layer = missing.trailing_zeros() as usize;
            missing &= missing - 1;
            self.load_layer(layer, snap, &blocks.rows);
        }
    }

    fn load_layer(&mut self, py: usize, snap: &SectionSnapshot, rows: &[Row; PAD_LAYER]) {
        let layer = &mut self.cells[py * PAD_LAYER..(py + 1) * PAD_LAYER];
        let rows = &rows[py * PAD..(py + 1) * PAD];
        for (pz, (cells, row)) in layer
            .as_chunks_mut::<PAD>()
            .0
            .iter_mut()
            .zip(rows)
            .enumerate()
        {
            snap.copy_levels(py, pz, cells);
            mark(cells, row.full | row.leaves, SHADES);
            mark(cells, row.lit_from_around, FROM_AROUND);
        }
    }

    fn cell(&self, i: usize) -> u16 {
        let own = self.cells[i];
        if own & FROM_AROUND == 0 {
            return own;
        }
        let light = FACE_OFFSETS.iter().fold(own & LEVELS, |best, offset| {
            self.cells
                .get(i.wrapping_add_signed(*offset))
                .map_or(best, |cell| brightest(best, *cell))
        });
        light | own & SHADES
    }

    /// The light of a cell without its surroundings, for a whole face or plant.
    pub(super) fn flat(&self, i: usize) -> Corner {
        Corner::flat(self.cell(i))
    }

    /// The light of the corners of a face that looks at cell `i`. `smooth` is the Smooth
    /// Lighting setting: 0 is off, 1 has no ambient occlusion.
    pub(super) fn corners(&self, i: usize, face: usize, smooth: u8) -> [Corner; 4] {
        let centre = self.cell(i);
        if smooth == 0 {
            return [Corner::flat(centre); 4];
        }
        let mut ring = [0; 8];
        let (mut any, mut all) = (centre, centre);
        for (cell, offset) in ring.iter_mut().zip(&RING[face]) {
            *cell = self.cells[i.wrapping_add_signed(*offset)];
            any |= *cell;
            all &= *cell;
        }
        if any & FROM_AROUND != 0 {
            for (cell, offset) in ring.iter_mut().zip(&RING[face]) {
                *cell = self.cell(i.wrapping_add_signed(*offset));
            }
        } else if any == all && any & SHADES == 0 {
            return [Corner::flat(centre); 4];
        }
        let mask = if smooth >= 2 { u16::MAX } else { LEVELS };
        // A cell without any light takes that of the cell in front of the face.
        let lit = |cell: u16| {
            if cell & LEVELS == 0 {
                cell | centre & LEVELS
            } else {
                cell
            }
        };
        CORNER_CELLS[face].map(|[side, other, far]| {
            let (side, other) = (ring[side], ring[other]);
            // The far cell cannot be seen past two side cells that shade.
            let far = if side & other & SHADES != 0 {
                side
            } else {
                ring[far]
            };
            Corner((centre + lit(side) + lit(other) + lit(far)) & mask)
        })
    }
}

/// Sets `bit` in the cells of a row that are set in `which`.
fn mark(cells: &mut [u16; PAD], which: u32, bit: u16) {
    match which {
        0 => {}
        WHOLE => cells.iter_mut().for_each(|cell| *cell |= bit),
        _ => {
            for (x, cell) in cells.iter_mut().enumerate() {
                *cell |= bit * (which >> x & 1) as u16;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ring_holds_the_eight_cells_beside_the_centre() {
        for face in 0..FACES {
            let [t1, t2] = FACE_TANGENTS[face];
            for (a, b) in (0..3).flat_map(|a| (0..3).map(move |b| (a, b))) {
                if (a, b) != (1, 1) {
                    let offset = (a as isize - 1) * t1 + (b as isize - 1) * t2;
                    assert_eq!(RING[face][ring_place(a, b)], offset);
                }
            }
        }
    }

    #[test]
    fn a_corner_keeps_sky_block_and_shade_apart() {
        let brightest = 15 | 15 << BLOCK_LEVEL_SHIFT | SHADES;
        let corner = Corner(brightest * 4);
        let light = VertexLight {
            sky: 240,
            block: 240,
            ao: 4,
        };
        assert_eq!(corner.light(), light);
        assert_eq!(corner.vertex_bits(), 240 | 240 << 8 | 4 << 16);
        let flat = Corner::flat(7 | 3 << BLOCK_LEVEL_SHIFT | SHADES).light();
        assert_eq!((flat.sky, flat.block, flat.ao), (7 * 16, 3 * 16, 0));
    }

    #[test]
    fn dark_cells_take_the_light_in_front_of_the_face() {
        let mut light = LightCells::new();
        let centre = PAD_VOLUME / 2 + PAD / 2;
        light.cells[centre] = 12;
        let around = light.corners(centre, 0, 2);
        assert_eq!(around, [Corner::flat(12); 4]);
        // One lit side cell and one shading, dark one.
        light.cells[centre + 1] = 8;
        light.cells[centre - 1] = SHADES;
        let sums = light.corners(centre, 0, 2).map(|corner| {
            let light = corner.light();
            (light.sky, light.ao)
        });
        let mut sorted = sums;
        sorted.sort_unstable();
        let (lit, shaded) = ((4 * (3 * 12 + 8), 0), (4 * 4 * 12, 1));
        assert_eq!(sorted, [lit, lit, shaded, shaded]);
        let plain = light.corners(centre, 0, 1).map(|corner| corner.light().ao);
        assert_eq!(plain, [0; 4]);
    }

    #[test]
    fn slabs_show_the_brightest_light_around_them() {
        let mut light = LightCells::new();
        let slab = PAD_VOLUME / 2 + PAD / 2;
        light.cells[slab] = FROM_AROUND;
        light.cells[slab + 1] = 9;
        light.cells[slab - PAD] = 4 | 11 << BLOCK_LEVEL_SHIFT;
        assert_eq!(light.cell(slab), 9 | 11 << BLOCK_LEVEL_SHIFT);
        let beside = light.corners(slab + PAD_LAYER, 0, 2);
        assert_eq!(beside, [Corner::flat(0); 4]);
        let next = light.corners(slab + PAD, 0, 2);
        assert!(next.iter().any(|corner| corner.light().block > 0));
    }
}
