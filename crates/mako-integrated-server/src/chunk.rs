use std::sync::Arc;

use crate::blocks::{AIR, collision_box};

pub const ARENA_ORIGIN: i32 = -4;
pub const ARENA_CHUNKS: i32 = 9;
pub const SECTION_COUNT: usize = 16;
pub const SECTION_VOLUME: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BlockPos {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

pub trait BlockSink {
    fn set_block(&mut self, pos: BlockPos, state: u16);
}

pub trait BlockView {
    fn block_at(&self, x: i32, y: i32, z: i32) -> u16;
}

struct Section {
    blocks: Box<[u16; SECTION_VOLUME]>,
    non_air: u16,
}

impl Clone for Section {
    fn clone(&self) -> Self {
        Self {
            blocks: self.blocks.clone(),
            non_air: self.non_air,
        }
    }
}

impl Section {
    fn air() -> Self {
        Self {
            blocks: air_blocks(),
            non_air: 0,
        }
    }

    fn get(&self, index: usize) -> u16 {
        self.blocks[index]
    }

    fn set(&mut self, index: usize, state: u16) {
        let previous = self.blocks[index];
        if previous == state {
            return;
        }
        match (previous == AIR, state == AIR) {
            (true, false) => self.non_air = self.non_air.saturating_add(1),
            (false, true) => self.non_air = self.non_air.saturating_sub(1),
            _ => {}
        }
        self.blocks[index] = state;
    }
}

pub struct ChunkColumn {
    cx: i32,
    cz: i32,
    sections: [Option<Section>; SECTION_COUNT],
}

impl Clone for ChunkColumn {
    fn clone(&self) -> Self {
        Self {
            cx: self.cx,
            cz: self.cz,
            sections: self.sections.clone(),
        }
    }
}

impl std::fmt::Debug for ChunkColumn {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ChunkColumn")
            .field("cx", &self.cx)
            .field("cz", &self.cz)
            .field("filled", &self.filled_sections())
            .finish()
    }
}

impl ChunkColumn {
    pub fn air(cx: i32, cz: i32) -> Self {
        Self {
            cx,
            cz,
            sections: std::array::from_fn(|_| None),
        }
    }

    pub fn cx(&self) -> i32 {
        self.cx
    }

    pub fn cz(&self) -> i32 {
        self.cz
    }

    pub fn filled_sections(&self) -> usize {
        self.sections
            .iter()
            .filter(|section| section.is_some())
            .count()
    }

    // The blocks of one 16-block layer, in y, z, x order; `None` when it is all air.
    pub fn section(&self, section_y: usize) -> Option<&[u16; SECTION_VOLUME]> {
        let section = self.sections.get(section_y)?.as_ref()?;
        Some(&section.blocks)
    }

    // Sets all 256 blocks of one height at once.
    pub(crate) fn fill_layer(&mut self, y: usize, state: u16) {
        if state == AIR || y >= SECTION_COUNT * 16 {
            return;
        }
        let section = self.sections[y / 16].get_or_insert_with(Section::air);
        let start = (y % 16) * 256;
        let layer = &mut section.blocks[start..start + 256];
        let filled = layer.iter().filter(|&&block| block != AIR).count() as u16;
        layer.fill(state);
        section.non_air = section.non_air - filled + 256;
    }

    pub fn get(&self, x: i32, y: i32, z: i32) -> u16 {
        let Some(index) = local_index(self.cx, self.cz, x, y, z) else {
            return AIR;
        };
        self.sections[index.section]
            .as_ref()
            .map(|section| section.get(index.block))
            .unwrap_or(AIR)
    }

    pub fn set(&mut self, x: i32, y: i32, z: i32, state: u16) -> bool {
        let Some(index) = local_index(self.cx, self.cz, x, y, z) else {
            return false;
        };
        if state == AIR {
            let Some(section) = self.sections[index.section].as_mut() else {
                return true;
            };
            section.set(index.block, AIR);
            if section.non_air == 0 {
                self.sections[index.section] = None;
            }
            return true;
        }
        if self.sections[index.section].is_none() {
            self.sections[index.section] = Some(Section::air());
        }
        let Some(section) = self.sections[index.section].as_mut() else {
            return false;
        };
        section.set(index.block, state);
        true
    }

    pub fn copy_from(&mut self, other: &ChunkColumn) {
        self.cx = other.cx;
        self.cz = other.cz;
        for (dest, source) in self.sections.iter_mut().zip(other.sections.iter()) {
            match source {
                None => *dest = None,
                Some(section) => match dest {
                    Some(existing) => {
                        existing.blocks.copy_from_slice(&section.blocks[..]);
                        existing.non_air = section.non_air;
                    }
                    None => *dest = Some(section.clone()),
                },
            }
        }
    }

    pub fn export_non_air<S: BlockSink>(&self, sink: &mut S) {
        for (section_y, section) in self.sections.iter().enumerate() {
            let Some(section) = section else {
                continue;
            };
            if section.non_air == 0 {
                continue;
            }
            let base_y = section_y as i32 * 16;
            for index in 0..SECTION_VOLUME {
                let state = section.blocks[index];
                if state == AIR {
                    continue;
                }
                let local_x = (index & 15) as i32;
                let local_z = ((index >> 4) & 15) as i32;
                let local_y = (index >> 8) as i32;
                sink.set_block(
                    BlockPos {
                        x: self.cx * 16 + local_x,
                        y: base_y + local_y,
                        z: self.cz * 16 + local_z,
                    },
                    state,
                );
            }
        }
    }

    pub(crate) fn insert_section(
        &mut self,
        section_y: usize,
        blocks: Box<[u16; SECTION_VOLUME]>,
        non_air: u16,
    ) -> bool {
        if section_y >= SECTION_COUNT {
            return false;
        }
        self.sections[section_y] = Some(Section { blocks, non_air });
        true
    }
}

struct LocalIndex {
    section: usize,
    block: usize,
}

pub(crate) fn air_blocks() -> Box<[u16; SECTION_VOLUME]> {
    match vec![AIR; SECTION_VOLUME].into_boxed_slice().try_into() {
        Ok(blocks) => blocks,
        Err(blocks) => {
            let mut array = Box::new([AIR; SECTION_VOLUME]);
            let count = blocks.len().min(SECTION_VOLUME);
            array[..count].copy_from_slice(&blocks[..count]);
            array
        }
    }
}

fn local_index(cx: i32, cz: i32, x: i32, y: i32, z: i32) -> Option<LocalIndex> {
    if !(0..256).contains(&y) || x.div_euclid(16) != cx || z.div_euclid(16) != cz {
        return None;
    }
    let local_x = x.rem_euclid(16) as usize;
    let local_y = (y as usize) % 16;
    let local_z = z.rem_euclid(16) as usize;
    Some(LocalIndex {
        section: (y as usize) / 16,
        block: (local_y << 8) | (local_z << 4) | local_x,
    })
}

fn grid_index(coord: i32) -> Option<usize> {
    let index = coord - ARENA_ORIGIN;
    if (0..ARENA_CHUNKS).contains(&index) {
        Some(index as usize)
    } else {
        None
    }
}

#[derive(Clone)]
pub struct ArenaGrid {
    chunks: [[Arc<ChunkColumn>; ARENA_CHUNKS as usize]; ARENA_CHUNKS as usize],
}

impl std::fmt::Debug for ArenaGrid {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ArenaGrid")
            .field("chunks", &ARENA_CHUNKS)
            .finish()
    }
}

impl ArenaGrid {
    pub fn empty() -> Self {
        Self {
            chunks: std::array::from_fn(|z| {
                std::array::from_fn(|x| {
                    Arc::new(ChunkColumn::air(
                        ARENA_ORIGIN + x as i32,
                        ARENA_ORIGIN + z as i32,
                    ))
                })
            }),
        }
    }

    pub fn block(&self, x: i32, y: i32, z: i32) -> u16 {
        self.chunk_arc(x.div_euclid(16), z.div_euclid(16))
            .map(|chunk| chunk.get(x, y, z))
            .unwrap_or(AIR)
    }

    pub fn set_block(&mut self, x: i32, y: i32, z: i32, state: u16) -> bool {
        let Some(slot) = self.slot(x, z) else {
            return false;
        };
        Arc::make_mut(slot).set(x, y, z, state)
    }

    pub fn chunk(&self, cx: i32, cz: i32) -> Option<Arc<ChunkColumn>> {
        let ix = grid_index(cx)?;
        let iz = grid_index(cz)?;
        Some(Arc::clone(&self.chunks[iz][ix]))
    }

    pub fn restore_from(&mut self, template: &ArenaGrid) -> Vec<Arc<ChunkColumn>> {
        let mut restored = Vec::new();
        for iz in 0..ARENA_CHUNKS as usize {
            for ix in 0..ARENA_CHUNKS as usize {
                let template_chunk = &template.chunks[iz][ix];
                let live = &mut self.chunks[iz][ix];
                if Arc::ptr_eq(template_chunk, live) {
                    continue;
                }
                restore_cow(template_chunk, live);
                if !Arc::ptr_eq(template_chunk, live) {
                    *live = Arc::clone(template_chunk);
                }
                restored.push(Arc::clone(live));
            }
        }
        restored
    }

    pub fn for_each_chunk(&self, mut visit: impl FnMut(Arc<ChunkColumn>)) {
        for row in &self.chunks {
            for chunk in row {
                visit(Arc::clone(chunk));
            }
        }
    }

    pub(crate) fn replace_chunk(&mut self, chunk: ChunkColumn) -> bool {
        let (Some(ix), Some(iz)) = (grid_index(chunk.cx), grid_index(chunk.cz)) else {
            return false;
        };
        self.chunks[iz][ix] = Arc::new(chunk);
        true
    }

    fn chunk_arc(&self, cx: i32, cz: i32) -> Option<&Arc<ChunkColumn>> {
        let ix = grid_index(cx)?;
        let iz = grid_index(cz)?;
        Some(&self.chunks[iz][ix])
    }

    fn slot(&mut self, x: i32, z: i32) -> Option<&mut Arc<ChunkColumn>> {
        let ix = grid_index(x.div_euclid(16))?;
        let iz = grid_index(z.div_euclid(16))?;
        Some(&mut self.chunks[iz][ix])
    }
}

impl BlockView for ArenaGrid {
    fn block_at(&self, x: i32, y: i32, z: i32) -> u16 {
        self.block(x, y, z)
    }
}

pub fn restore_cow(template: &Arc<ChunkColumn>, live: &mut Arc<ChunkColumn>) {
    if Arc::ptr_eq(template, live) {
        return;
    }
    if Arc::strong_count(live) == 1 {
        Arc::make_mut(live).copy_from(template);
    } else {
        *live = Arc::clone(template);
    }
}

pub fn collision_at(view: &impl BlockView, x: i32, y: i32, z: i32) -> Option<mako_physics::Aabb> {
    collision_box(view.block_at(x, y, z), x, y, z)
}
