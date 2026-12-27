//! Everything the mesher reads from the world, taken on the main thread in as little time as
//! possible: the sections stay shared, only the cells of the twelve sections that touch the
//! meshed one at an edge or a corner row are copied.

use std::ops::Range;

use mako_world::light::light_tables;
use mako_world::{BlockState, Column, ColumnPos, SECTION_SIZE, Section, SectionPos, World};

pub(super) const PAD: usize = SECTION_SIZE + 2;
pub(super) const PAD_LAYER: usize = PAD * PAD;
pub(super) const PAD_VOLUME: usize = PAD * PAD * PAD;
pub(super) const BIOME_PAD: usize = SECTION_SIZE + 2;

/// A light level as the mesher sums it: sky light in the low six bits, block light above.
pub(super) const BLOCK_LEVEL_SHIFT: u32 = 6;

const FLOWER_POT: u16 = 140;
/// With more block entities than this the section is searched for pots, not the world.
const FEW_TILES: usize = 64;

/// The cells of a padded axis that lie in the section before, in the section and after it.
const PARTS: [Range<usize>; 3] = [0..1, 1..PAD - 1, PAD - 1..PAD];

/// The section a padded coordinate lies in (before, own, after) and the cell inside it.
const fn split(at: usize) -> (usize, usize) {
    match at {
        0 => (0, SECTION_SIZE - 1),
        at if at > SECTION_SIZE => (2, 0),
        at => (1, at - 1),
    }
}

pub(super) const fn pad_index(x: usize, y: usize, z: usize) -> usize {
    (y + 1) * PAD_LAYER + (z + 1) * PAD + (x + 1)
}

/// A padded row along one of the four edges of the section, from corner to corner.
#[derive(Clone)]
struct Rim {
    states: [BlockState; PAD],
    levels: [u16; PAD],
}

/// Where the cells of a padded row come from.
enum Source<'a> {
    Rim(&'a Rim),
    /// The sections before, at and after the section on x, and the row inside them.
    Line {
        sections: &'a [Option<Section>; 3],
        y: usize,
        z: usize,
    },
}

#[derive(Clone)]
pub struct SectionSnapshot {
    pub pos: SectionPos,
    /// The lines of three sections through the section itself, below, above, north and south.
    lines: [[Option<Section>; 3]; 5],
    rims: [Rim; 4],
    /// Sky light of the cells in sections that were never sent.
    outside: u16,
    /// Those cells that a block above them shades (see `World::absent_section_sky`), for the
    /// sections below, beside and above, by row on z.
    shaded: [[u32; PAD]; 3],
    pub(super) biomes: [u8; BIOME_PAD * BIOME_PAD],
    pub(super) pots: Vec<(u16, u8)>,
}

/// The line through the section (`sy`, `sz`) of the 3 x 3 around it, `None` for a rim.
const fn line_of(sy: usize, sz: usize) -> Option<usize> {
    match (sy, sz) {
        (1, 1) => Some(0),
        (0, 1) => Some(1),
        (2, 1) => Some(2),
        (1, 0) => Some(3),
        (1, 2) => Some(4),
        _ => None,
    }
}

const LINE_AT: [[usize; 2]; 5] = [[1, 1], [0, 1], [2, 1], [1, 0], [1, 2]];
const RIM_AT: [[usize; 2]; 4] = [[0, 0], [0, 2], [2, 0], [2, 2]];

/// The one place that reads whole rows of blocks.
fn row(section: &Section, y: usize, z: usize) -> [BlockState; SECTION_SIZE] {
    let start = Section::index(0, y, z);
    let mut out = [BlockState::AIR; SECTION_SIZE];
    out.copy_from_slice(&section.blocks()[start..start + SECTION_SIZE]);
    out
}

fn level_at(section: &Section, x: usize, y: usize, z: usize) -> u16 {
    let cell = Section::index(x, y, z);
    u16::from(section.sky_light().get(cell))
        | u16::from(section.block_light().get(cell)) << BLOCK_LEVEL_SHIFT
}

impl SectionSnapshot {
    fn source(&self, py: usize, pz: usize) -> Source<'_> {
        let ((sy, ly), (sz, lz)) = (split(py), split(pz));
        match line_of(sy, sz) {
            Some(line) => Source::Line {
                sections: &self.lines[line],
                y: ly,
                z: lz,
            },
            None => Source::Rim(&self.rims[sy + sz / 2]),
        }
    }

    /// The blocks of a padded row. False when it is known to hold only air.
    pub(super) fn copy_states(&self, py: usize, pz: usize, out: &mut [BlockState; PAD]) -> bool {
        let ([west, own, east], y, z) = match self.source(py, pz) {
            Source::Rim(rim) => {
                *out = rim.states;
                return true;
            }
            Source::Line { sections, y, z } => (sections, y, z),
        };
        let filled = |section: &Option<Section>| section.as_ref().is_some_and(|s| !s.is_empty());
        if !filled(west) && !filled(own) && !filled(east) {
            out.fill(BlockState::AIR);
            return false;
        }
        let single = |section: &Option<Section>, x: usize| {
            section.as_ref().map_or(BlockState::AIR, |s| s.get(x, y, z))
        };
        out[0] = single(west, SECTION_SIZE - 1);
        match own {
            Some(section) => out[1..=SECTION_SIZE].copy_from_slice(&row(section, y, z)),
            None => out[1..=SECTION_SIZE].fill(BlockState::AIR),
        }
        out[PAD - 1] = single(east, 0);
        true
    }

    /// The light levels of a padded row.
    pub(super) fn copy_levels(&self, py: usize, pz: usize, out: &mut [u16; PAD]) {
        let ([west, own, east], y, z) = match self.source(py, pz) {
            Source::Rim(rim) => {
                *out = rim.levels;
                return;
            }
            Source::Line { sections, y, z } => (sections, y, z),
        };
        let shaded = self.shaded[split(py).0][pz];
        let single = |section: &Option<Section>, x: usize, px: usize| match section {
            Some(section) => level_at(section, x, y, z),
            None => absent_level(self.outside, shaded, px),
        };
        out[0] = single(west, SECTION_SIZE - 1, 0);
        out[PAD - 1] = single(east, 0, PAD - 1);
        let middle = &mut out[1..=SECTION_SIZE];
        match own {
            Some(section) => {
                let start = Section::index(0, y, z);
                let sky = section.sky_light().row(start);
                let block = section.block_light().row(start);
                for ((level, sky), block) in middle.iter_mut().zip(sky).zip(block) {
                    *level = u16::from(sky) | u16::from(block) << BLOCK_LEVEL_SHIFT;
                }
            }
            None => {
                for (level, px) in middle.iter_mut().zip(1..) {
                    *level = absent_level(self.outside, shaded, px);
                }
            }
        }
    }
}

const fn absent_level(outside: u16, shaded: u32, px: usize) -> u16 {
    if shaded >> px & 1 != 0 { 0 } else { outside }
}

/// The columns around a section and its height.
struct Around<'a> {
    columns: [Option<&'a Column>; 9],
    y: i32,
}

impl<'a> Around<'a> {
    fn new(world: &'a World, pos: SectionPos) -> Self {
        Self {
            columns: std::array::from_fn(|at| {
                world.column(ColumnPos {
                    x: pos.x + (at % 3) as i32 - 1,
                    z: pos.z + (at / 3) as i32 - 1,
                })
            }),
            y: pos.y,
        }
    }

    fn section(&self, sx: usize, sy: usize, sz: usize) -> Option<&'a Section> {
        let y = usize::try_from(self.y + sy as i32 - 1).ok()?;
        self.columns[sz * 3 + sx]?.sections.get(y)?.as_ref()
    }

    /// The cells in absent sections that a light-blocking block above them shades. Sections
    /// above and below the world and in columns that are not loaded are never shaded.
    fn shaded(&self) -> [[u32; PAD]; 3] {
        let mut out = [[0; PAD]; 3];
        for (at, column) in self.columns.iter().enumerate() {
            let Some(column) = column else {
                continue;
            };
            for (sy, out) in out.iter_mut().enumerate() {
                let Ok(y) = usize::try_from(self.y + sy as i32 - 1) else {
                    continue;
                };
                if !matches!(column.sections.get(y), Some(None)) {
                    continue;
                }
                let above = &column.sections[y + 1..];
                if above.iter().flatten().all(Section::is_empty) {
                    continue;
                }
                let (xs, zs) = (PARTS[at % 3].clone(), PARTS[at / 3].clone());
                let mut open = [0u16; SECTION_SIZE];
                for pz in zs.clone() {
                    for px in xs.clone() {
                        open[split(pz).1] |= 1 << split(px).1;
                    }
                }
                find_open_cells(above, &mut open);
                for pz in zs {
                    for px in xs.clone() {
                        if open[split(pz).1] >> split(px).1 & 1 == 0 {
                            out[pz] |= 1 << px;
                        }
                    }
                }
            }
        }
        out
    }

    fn rim(&self, [sy, sz]: [usize; 2], outside: u16, shaded: &[[u32; PAD]; 3]) -> Rim {
        let (py, pz) = (PARTS[sy].start, PARTS[sz].start);
        let (y, z) = (split(py).1, split(pz).1);
        let mut rim = Rim {
            states: [BlockState::AIR; PAD],
            levels: std::array::from_fn(|px| absent_level(outside, shaded[sy][pz], px)),
        };
        for (sx, part) in PARTS.into_iter().enumerate() {
            let Some(section) = self.section(sx, sy, sz) else {
                continue;
            };
            for px in part {
                let x = split(px).1;
                rim.states[px] = section.get(x, y, z);
                rim.levels[px] = level_at(section, x, y, z);
            }
        }
        rim
    }

    fn biomes(&self) -> [u8; BIOME_PAD * BIOME_PAD] {
        let mut out = [mako_world::biome::PLAINS; BIOME_PAD * BIOME_PAD];
        for (pz, out) in out.as_chunks_mut::<BIOME_PAD>().0.iter_mut().enumerate() {
            let (sz, lz) = split(pz);
            for (sx, part) in PARTS.into_iter().enumerate() {
                let column = self.columns[sz * 3 + sx];
                if let Some(biomes) = column.and_then(|column| column.biomes.as_deref()) {
                    let from = lz * SECTION_SIZE + split(part.start).1;
                    out[part.clone()].copy_from_slice(&biomes[from..from + part.len()]);
                }
            }
        }
        out
    }
}

/// Clears the bits of `open` (by z, then x) over which a block in `above` takes away sky light.
fn find_open_cells(above: &[Option<Section>], open: &mut [u16; SECTION_SIZE]) {
    let tables = light_tables();
    for section in above.iter().flatten().filter(|s| !s.is_empty()) {
        for y in 0..SECTION_SIZE {
            let mut left = 0;
            for (z, open) in open.iter_mut().enumerate().filter(|(_, open)| **open != 0) {
                let states = row(section, y, z);
                let mut cells = *open;
                while cells != 0 {
                    let x = cells.trailing_zeros() as usize;
                    cells &= cells - 1;
                    if tables.opacity(states[x]) > 0 {
                        *open &= !(1 << x);
                    }
                }
                left |= *open;
            }
            if left == 0 {
                return;
            }
        }
    }
}

fn holds_a_pot(section: &Section) -> bool {
    (0..SECTION_SIZE * SECTION_SIZE).any(|at| {
        row(section, at / SECTION_SIZE, at % SECTION_SIZE)
            .iter()
            .fold(false, |found, state| found | (state.id() == FLOWER_POT))
    })
}

fn pots(world: &World, pos: SectionPos, own: &Section) -> Vec<(u16, u8)> {
    if world.tiles.is_empty() || (world.tiles.len() > FEW_TILES && !holds_a_pot(own)) {
        return Vec::new();
    }
    let size = SECTION_SIZE as i32;
    world
        .tiles
        .flower_pots()
        .filter_map(|(at, contents)| {
            let local = [
                at[0] - pos.x * size,
                at[1] - pos.y * size,
                at[2] - pos.z * size,
            ];
            let inside = local.iter().all(|c| (0..size).contains(c));
            inside.then(|| {
                let [x, y, z] = local.map(|c| c as usize);
                (pad_index(x, y, z) as u16, contents)
            })
        })
        .collect()
}

pub fn snapshot_section(world: &World, pos: SectionPos) -> Option<SectionSnapshot> {
    let own = world.section(pos).filter(|s| !s.is_empty())?;
    let around = Around::new(world, pos);
    let outside = u16::from(world.default_sky_light());
    let shaded = if world.has_sky_light() {
        around.shaded()
    } else {
        [[0; PAD]; 3]
    };
    Some(SectionSnapshot {
        pos,
        lines: LINE_AT
            .map(|[sy, sz]| std::array::from_fn(|sx| around.section(sx, sy, sz).cloned())),
        rims: RIM_AT.map(|at| around.rim(at, outside, &shaded)),
        outside,
        shaded,
        biomes: around.biomes(),
        pots: pots(world, pos, own),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const STONE: BlockState = BlockState::new(1, 0);
    const GLASS: BlockState = BlockState::new(20, 0);

    #[test]
    fn every_padded_row_has_one_source() {
        for (line, [sy, sz]) in LINE_AT.into_iter().enumerate() {
            assert_eq!(line_of(sy, sz), Some(line));
        }
        for (rim, [sy, sz]) in RIM_AT.into_iter().enumerate() {
            assert_eq!(line_of(sy, sz), None);
            assert_eq!(sy + sz / 2, rim);
        }
    }

    /// Every padded cell holds what the world has there, with sections missing on all sides, an
    /// island over nothing and a column that is not loaded.
    #[test]
    fn padded_rows_match_the_world() {
        let mut world = World::new();
        for x in -1..=1 {
            for z in -1..=1 {
                if (x, z) != (1, -1) {
                    let mut column = Column::empty();
                    let mut biomes = Box::new([0; 256]);
                    for (at, biome) in biomes.iter_mut().enumerate() {
                        *biome = (at as i32 + x * 7 + z * 31).rem_euclid(40) as u8;
                    }
                    column.biomes = (x != 0 || z == 0).then_some(biomes);
                    world.insert_column(ColumnPos { x, z }, column);
                }
            }
        }
        let mut seed = 7u32;
        for _ in 0..900 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let at = |shift: u32, span: u32| ((seed >> shift) % span) as i32;
            let state = if seed & 0x4000_0000 == 0 {
                STONE
            } else {
                GLASS
            };
            world.set_block(at(3, 48) - 16, 48 + at(9, 34), at(15, 48) - 16, state);
        }
        world.compute_light();
        for y in [2, 3, 4, 5] {
            let pos = SectionPos { x: 0, y, z: 0 };
            let Some(snap) = snapshot_section(&world, pos) else {
                continue;
            };
            for py in 0..PAD {
                for pz in 0..PAD {
                    let mut states = [STONE; PAD];
                    let mut levels = [u16::MAX; PAD];
                    let filled = snap.copy_states(py, pz, &mut states);
                    snap.copy_levels(py, pz, &mut levels);
                    assert!(filled || states.iter().all(|s| s.is_air()));
                    for px in 0..PAD {
                        let [wx, wy, wz] = [px as i32 - 1, y * 16 + py as i32 - 1, pz as i32 - 1];
                        assert_eq!(states[px], world.block(wx, wy, wz), "{wx} {wy} {wz}");
                        let there = world.section(SectionPos {
                            x: wx >> 4,
                            y: wy >> 4,
                            z: wz >> 4,
                        });
                        let sky = match there {
                            Some(_) => world.sky_light_at(wx, wy, wz),
                            None => world
                                .absent_section_sky(wx, wy, wz)
                                .unwrap_or(world.default_sky_light()),
                        };
                        let block = there.map_or(0, |_| world.block_light_at(wx, wy, wz));
                        assert_eq!(
                            levels[px],
                            u16::from(sky) | u16::from(block) << BLOCK_LEVEL_SHIFT,
                            "{wx} {wy} {wz}"
                        );
                        if py == 0 {
                            let column = world.column(ColumnPos {
                                x: wx >> 4,
                                z: wz >> 4,
                            });
                            let biome = column
                                .and_then(|c| c.biomes.as_deref())
                                .map_or(mako_world::biome::PLAINS, |biomes| {
                                    biomes[((wz & 15) * 16 + (wx & 15)) as usize]
                                });
                            assert_eq!(snap.biomes[pz * BIOME_PAD + px], biome);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn pots_are_found_among_many_block_entities() {
        let mut world = World::new();
        world.insert_column(ColumnPos { x: 0, z: 0 }, Column::empty());
        let place = |world: &mut World, at: [i32; 3], contents: u8| {
            world.set_block(at[0], at[1], at[2], BlockState::new(FLOWER_POT, 0));
            world
                .tiles
                .set_data(at, mako_world::TileData::FlowerPot { contents });
        };
        place(&mut world, [3, 5, 9], 4);
        for x in 0..16 {
            for z in 0..16 {
                place(&mut world, [x, 40, z], 1);
            }
        }
        assert!(world.tiles.len() > FEW_TILES);
        let at = |y: i32| snapshot_section(&world, SectionPos { x: 0, y, z: 0 }).unwrap();
        assert_eq!(at(0).pots, vec![(pad_index(3, 5, 9) as u16, 4)]);
        assert_eq!(at(2).pots.len(), 256);
    }
}
