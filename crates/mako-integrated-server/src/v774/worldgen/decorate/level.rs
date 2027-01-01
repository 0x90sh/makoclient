use super::super::zoom::zoom;
use super::blocks::{Blocks, State};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Pos {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

impl Pos {
    pub const SIDES: [(i32, i32, i32); 6] = [
        (0, -1, 0),
        (0, 1, 0),
        (0, 0, -1),
        (0, 0, 1),
        (-1, 0, 0),
        (1, 0, 0),
    ];

    pub fn new(x: i32, y: i32, z: i32) -> Self {
        Self { x, y, z }
    }

    pub fn offset(self, x: i32, y: i32, z: i32) -> Self {
        Self::new(self.x + x, self.y + y, self.z + z)
    }

    pub fn sides(self) -> impl Iterator<Item = Self> {
        Self::SIDES
            .iter()
            .map(move |&(x, y, z)| self.offset(x, y, z))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Heightmap {
    WorldSurfaceWg,
    OceanFloorWg,
    WorldSurface,
    OceanFloor,
    MotionBlocking,
    MotionBlockingNoLeaves,
}

const HEIGHTMAPS: [(&str, Heightmap); 6] = [
    ("WORLD_SURFACE_WG", Heightmap::WorldSurfaceWg),
    ("OCEAN_FLOOR_WG", Heightmap::OceanFloorWg),
    ("WORLD_SURFACE", Heightmap::WorldSurface),
    ("OCEAN_FLOOR", Heightmap::OceanFloor),
    ("MOTION_BLOCKING", Heightmap::MotionBlocking),
    (
        "MOTION_BLOCKING_NO_LEAVES",
        Heightmap::MotionBlockingNoLeaves,
    ),
];

impl Heightmap {
    pub fn from_name(name: &str) -> Option<Self> {
        HEIGHTMAPS
            .iter()
            .find_map(|&(n, kind)| (n == name).then_some(kind))
    }

    fn counts(self, blocks: &Blocks, state: State) -> bool {
        let info = blocks.info(state);
        match self {
            Self::WorldSurfaceWg | Self::WorldSurface => !info.air,
            Self::OceanFloorWg | Self::OceanFloor => info.solid,
            Self::MotionBlocking => info.solid || info.fluid.is_some(),
            Self::MotionBlockingNoLeaves => (info.solid || info.fluid.is_some()) && !info.leaves,
        }
    }

    fn is_live(self) -> bool {
        !matches!(self, Self::WorldSurfaceWg | Self::OceanFloorWg)
    }
}

pub trait Level {
    fn min_y(&self) -> i32;
    fn height(&self) -> i32;
    fn state(&self, at: Pos) -> State;
    fn set(&mut self, blocks: &Blocks, at: Pos, state: State) -> bool;
    fn set_below_heightmaps(&mut self, at: Pos, state: State) -> bool;
    fn surface(&self, kind: Heightmap, x: i32, z: i32) -> i32;
    fn biome(&self, at: Pos) -> u16;

    fn contains_y(&self, y: i32) -> bool {
        (self.min_y()..self.min_y() + self.height()).contains(&y)
    }
}

pub struct RegionChunk {
    pub states: Vec<State>,
    pub biomes: Vec<u16>,
}

#[derive(Clone)]
pub(super) struct Column {
    pub(super) states: Vec<State>,
    pub(super) biomes: Vec<u16>,
    pub(super) surfaces: [Vec<i32>; 6],
    /// Every layer from this one up is empty.
    pub(super) top: i32,
}

impl Column {
    pub(super) fn new(
        blocks: &Blocks,
        chunk: RegionChunk,
        (min_y, height): (i32, i32),
    ) -> Result<Self, String> {
        if chunk.states.len() != height as usize * 256
            || chunk.biomes.len() != height as usize / 4 * 16
        {
            return Err("chunk with a wrong size".into());
        }
        let top = chunk
            .states
            .iter()
            .rposition(|&state| state != Blocks::AIR)
            .map_or(0, |index| index as i32 / 256 + 1);
        let surfaces = HEIGHTMAPS.map(|(_, kind)| {
            (0..256)
                .map(|cell| first_free(blocks, kind, &chunk.states, cell, top) + min_y)
                .collect()
        });
        Ok(Self {
            states: chunk.states,
            biomes: chunk.biomes,
            surfaces,
            top,
        })
    }
}

/// One block that a chunk's decoration wrote, seen from that chunk's corner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Change {
    pub(super) x: i8,
    pub(super) z: i8,
    pub(super) y: i16,
    pub(super) state: State,
    below_heightmaps: bool,
}

pub struct Region {
    origin: (i32, i32),
    size: (i32, i32),
    min_y: i32,
    height: i32,
    zoom_seed: i64,
    columns: Vec<Column>,
    center: (i32, i32),
    record: Option<Vec<Change>>,
}

impl Region {
    pub fn new(
        origin: (i32, i32),
        size: (i32, i32),
        bounds: (i32, i32),
        zoom_seed: i64,
        blocks: &Blocks,
        chunks: Vec<RegionChunk>,
    ) -> Result<Self, String> {
        let columns = chunks
            .into_iter()
            .map(|chunk| Column::new(blocks, chunk, bounds))
            .collect::<Result<_, _>>()?;
        Self::of_columns(origin, size, bounds, zoom_seed, columns)
    }

    pub(super) fn of_columns(
        origin: (i32, i32),
        size: (i32, i32),
        (min_y, height): (i32, i32),
        zoom_seed: i64,
        columns: Vec<Column>,
    ) -> Result<Self, String> {
        if size.0 < 1 || size.1 < 1 || columns.len() != (size.0 * size.1) as usize {
            return Err("chunk count does not match the region".into());
        }
        Ok(Self {
            origin,
            size,
            min_y,
            height,
            zoom_seed,
            columns,
            center: origin,
            record: None,
        })
    }

    pub(super) fn start_record(&mut self) {
        self.record = Some(Vec::new());
    }

    pub(super) fn take_record(&mut self) -> Vec<Change> {
        self.record.take().unwrap_or_default()
    }

    /// Does again what the decoration of a chunk did, as far as it lies in this region.
    pub(super) fn replay(&mut self, blocks: &Blocks, (cx, cz): (i32, i32), changes: &[Change]) {
        self.start_chunk(blocks, cx, cz);
        for change in changes {
            let at = Pos::new(
                cx * 16 + i32::from(change.x),
                i32::from(change.y),
                cz * 16 + i32::from(change.z),
            );
            if change.below_heightmaps {
                self.set_below_heightmaps(at, change.state);
            } else {
                self.set(blocks, at, change.state);
            }
        }
    }

    fn note(&mut self, at: Pos, state: State, below_heightmaps: bool) {
        let (cx, cz) = self.center;
        if let Some(record) = &mut self.record {
            record.push(Change {
                x: (at.x - cx * 16) as i8,
                z: (at.z - cz * 16) as i8,
                y: at.y as i16,
                state,
                below_heightmaps,
            });
        }
    }

    pub fn start_chunk(&mut self, blocks: &Blocks, cx: i32, cz: i32) {
        self.center = (cx, cz);
        if super::mutant() == 3 {
            return;
        }
        let Some(index) = self.column_index(cx, cz) else {
            return;
        };
        let Column {
            states,
            surfaces,
            top: highest,
            ..
        } = &mut self.columns[index];
        for ((_, kind), surface) in HEIGHTMAPS.iter().zip(surfaces) {
            if !kind.is_live() {
                continue;
            }
            for (cell, top) in surface.iter_mut().enumerate() {
                *top = first_free(blocks, *kind, states, cell, *highest) + self.min_y;
            }
        }
    }

    fn column_index(&self, cx: i32, cz: i32) -> Option<usize> {
        let (x, z) = (cx - self.origin.0, cz - self.origin.1);
        ((0..self.size.0).contains(&x) && (0..self.size.1).contains(&z))
            .then(|| (z * self.size.0 + x) as usize)
    }

    pub fn chunk(&self, cx: i32, cz: i32) -> Option<&[State]> {
        self.column_index(cx, cz)
            .map(|i| self.columns[i].states.as_slice())
    }

    pub fn chunk_biomes(&self, cx: i32, cz: i32) -> &[u16] {
        self.column_index(cx, cz)
            .map(|i| self.columns[i].biomes.as_slice())
            .unwrap_or_default()
    }

    fn writable(&self, at: Pos) -> Option<usize> {
        let (cx, cz) = (at.x >> 4, at.z >> 4);
        let near = (cx - self.center.0).abs() <= 1 && (cz - self.center.1).abs() <= 1;
        let corner = super::mutant() == 11 && cx != self.center.0 && cz != self.center.1;
        if corner || !near || !self.contains_y(at.y) {
            return None;
        }
        self.column_index(cx, cz)
    }

    fn cell(at: Pos) -> usize {
        ((at.z & 15) * 16 + (at.x & 15)) as usize
    }
}

fn first_free(blocks: &Blocks, kind: Heightmap, states: &[State], cell: usize, top: i32) -> i32 {
    (0..top)
        .rev()
        .find(|&y| kind.counts(blocks, states[y as usize * 256 + cell]))
        .map_or(0, |y| y + 1)
}

impl Level for Region {
    fn min_y(&self) -> i32 {
        self.min_y
    }

    fn height(&self) -> i32 {
        self.height
    }

    fn state(&self, at: Pos) -> State {
        if !self.contains_y(at.y) {
            return Blocks::AIR;
        }
        let Some(column) = self.column_index(at.x >> 4, at.z >> 4) else {
            return Blocks::AIR;
        };
        self.columns[column].states[(at.y - self.min_y) as usize * 256 + Self::cell(at)]
    }

    fn set_below_heightmaps(&mut self, at: Pos, state: State) -> bool {
        let Some(index) = self.writable(at) else {
            return false;
        };
        let y = at.y - self.min_y;
        let column = &mut self.columns[index];
        column.states[y as usize * 256 + Self::cell(at)] = state;
        column.top = column.top.max(y + 1);
        self.note(at, state, true);
        true
    }

    fn set(&mut self, blocks: &Blocks, at: Pos, state: State) -> bool {
        let Some(index) = self.writable(at) else {
            return false;
        };
        let cell = Self::cell(at);
        let y = at.y - self.min_y;
        let column = &mut self.columns[index];
        column.states[y as usize * 256 + cell] = state;
        column.top = column.top.max(y + 1);
        for ((_, kind), surface) in HEIGHTMAPS.iter().zip(&mut column.surfaces) {
            if !kind.is_live() {
                continue;
            }
            if kind.counts(blocks, state) {
                surface[cell] = surface[cell].max(at.y + 1);
            } else if surface[cell] == at.y + 1 {
                surface[cell] = first_free(blocks, *kind, &column.states, cell, y) + self.min_y;
            }
        }
        self.note(at, state, false);
        true
    }

    fn surface(&self, kind: Heightmap, x: i32, z: i32) -> i32 {
        let Some(index) = self.column_index(x >> 4, z >> 4) else {
            return self.min_y;
        };
        self.columns[index].surfaces[kind as usize][Self::cell(Pos::new(x, 0, z))]
    }

    fn biome(&self, at: Pos) -> u16 {
        let (qx, qy, qz) = zoom(self.zoom_seed, at.x, at.y, at.z);
        let cx = (qx >> 2).clamp(self.origin.0, self.origin.0 + self.size.0 - 1);
        let cz = (qz >> 2).clamp(self.origin.1, self.origin.1 + self.size.1 - 1);
        let y = (qy - (self.min_y >> 2)).clamp(0, self.height / 4 - 1);
        let index = (y * 16 + (qz & 3) * 4 + (qx & 3)) as usize;
        self.chunk_biomes(cx, cz)
            .get(index)
            .copied()
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    #[test]
    fn worldgen_heightmaps_stay_and_live_ones_follow() {
        let mut blocks = Blocks::new(HashMap::new());
        let stone = blocks.intern("minecraft:stone");
        let water = blocks.intern("minecraft:water[level=0]");
        let mut states = vec![Blocks::AIR; 32 * 256];
        states[..4 * 256].fill(stone);
        states[4 * 256..6 * 256].fill(water);
        let chunk = RegionChunk {
            states,
            biomes: vec![0; 8 * 16],
        };
        let mut region =
            Region::new((0, 0), (1, 1), (-16, 32), 1, &blocks, vec![chunk]).expect("region");
        assert_eq!(region.surface(Heightmap::OceanFloorWg, 3, 3), -12);
        assert_eq!(region.surface(Heightmap::WorldSurfaceWg, 3, 3), -10);
        assert!(region.set(&blocks, Pos::new(3, -5, 3), stone));
        assert_eq!(region.surface(Heightmap::OceanFloor, 3, 3), -4);
        assert_eq!(region.surface(Heightmap::OceanFloorWg, 3, 3), -12);
        assert!(region.set(&blocks, Pos::new(3, -5, 3), Blocks::AIR));
        assert_eq!(region.surface(Heightmap::OceanFloor, 3, 3), -12);
        assert_eq!(region.surface(Heightmap::MotionBlocking, 3, 3), -10);
        assert!(!region.set(&blocks, Pos::new(-1, 0, 0), stone));
        assert!(region.set_below_heightmaps(Pos::new(3, 5, 3), stone));
        assert_eq!(region.state(Pos::new(3, 5, 3)), stone);
        assert_eq!(region.surface(Heightmap::WorldSurface, 3, 3), -10);
        region.start_chunk(&blocks, 0, 0);
        assert_eq!(region.surface(Heightmap::WorldSurface, 3, 3), 6);
        assert_eq!(region.surface(Heightmap::WorldSurfaceWg, 3, 3), -10);
    }
}
