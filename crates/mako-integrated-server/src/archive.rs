use crate::chunk::{ARENA_ORIGIN, ArenaGrid, ChunkColumn, SECTION_COUNT, air_blocks};
use crate::error::ServerError;

pub fn compress_grid(grid: &ArenaGrid) -> Result<Vec<u8>, ServerError> {
    let packed = pack_grid(grid);
    let archived =
        rkyv::to_bytes::<rkyv::rancor::Error>(&packed).map_err(|_| ServerError::Archive)?;
    Ok(lz4_flex::block::compress_prepend_size(&archived))
}

pub fn decompress_grid(bytes: &[u8]) -> Result<ArenaGrid, ServerError> {
    if bytes.is_empty() {
        return Err(ServerError::Archive);
    }
    let raw =
        lz4_flex::block::decompress_size_prepended(bytes).map_err(|_| ServerError::Decompress)?;
    let mut aligned = rkyv::util::AlignedVec::<16>::new();
    aligned.extend_from_slice(&raw);
    let packed = rkyv::from_bytes::<Vec<u8>, rkyv::rancor::Error>(&aligned)
        .map_err(|_| ServerError::Archive)?;
    unpack_grid(&packed)
}

fn pack_grid(grid: &ArenaGrid) -> Vec<u8> {
    let mut packed = Vec::new();
    let mut cells = Vec::new();
    for z in 0..9 {
        for x in 0..9 {
            let cx = ARENA_ORIGIN + x;
            let cz = ARENA_ORIGIN + z;
            let Some(chunk) = grid.chunk(cx, cz) else {
                continue;
            };
            for section_y in 0..SECTION_COUNT {
                cells.clear();
                collect_cells(&chunk, section_y, &mut cells);
                if cells.is_empty() {
                    continue;
                }
                packed.push(cx as i8 as u8);
                packed.push(cz as i8 as u8);
                packed.push(section_y as u8);
                let count = cells.len() as u16;
                packed.extend_from_slice(&count.to_le_bytes());
                for (index, state) in &cells {
                    packed.extend_from_slice(&index.to_le_bytes());
                    packed.extend_from_slice(&state.to_le_bytes());
                }
            }
        }
    }
    packed
}

fn collect_cells(chunk: &ChunkColumn, section_y: usize, cells: &mut Vec<(u16, u16)>) {
    let Some(blocks) = chunk.section(section_y) else {
        return;
    };
    for (index, &state) in blocks.iter().enumerate() {
        if state != 0 {
            cells.push((index as u16, state));
        }
    }
}

fn unpack_grid(bytes: &[u8]) -> Result<ArenaGrid, ServerError> {
    let mut grid = ArenaGrid::empty();
    let mut cursor = 0;
    while cursor < bytes.len() {
        if bytes.len() - cursor < 5 {
            return Err(ServerError::Archive);
        }
        let cx = i32::from(bytes[cursor] as i8);
        let cz = i32::from(bytes[cursor + 1] as i8);
        let section_y = usize::from(bytes[cursor + 2]);
        let count = u16::from_le_bytes([bytes[cursor + 3], bytes[cursor + 4]]);
        cursor += 5;
        let bytes_needed = usize::from(count) * 4;
        if bytes.len() - cursor < bytes_needed {
            return Err(ServerError::Archive);
        }
        let mut blocks = air_blocks();
        for _ in 0..count {
            let index = u16::from_le_bytes([bytes[cursor], bytes[cursor + 1]]);
            let state = u16::from_le_bytes([bytes[cursor + 2], bytes[cursor + 3]]);
            cursor += 4;
            let Some(slot) = blocks.get_mut(usize::from(index)) else {
                return Err(ServerError::Archive);
            };
            *slot = state;
        }
        let Some(existing) = grid.chunk(cx, cz) else {
            return Err(ServerError::Archive);
        };
        let mut owned = ChunkColumn::clone(&existing);
        if !owned.insert_section(section_y, blocks, count) {
            return Err(ServerError::Archive);
        }
        if !grid.replace_chunk(owned) {
            return Err(ServerError::Archive);
        }
    }
    Ok(grid)
}
