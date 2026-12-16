use mako_world::{BlockState, Column, LightData, SECTION_VOLUME, SECTIONS_PER_COLUMN, Section};

use crate::error::{Error, Result};

const BLOCK_BYTES: usize = SECTION_VOLUME * 2;
const LIGHT_BYTES: usize = SECTION_VOLUME / 2;
const BIOME_BYTES: usize = 256;

pub const MAX_COLUMN_DATA: usize =
    SECTIONS_PER_COLUMN * (BLOCK_BYTES + 2 * LIGHT_BYTES) + BIOME_BYTES;

pub fn has_sky_light(dimension: i32) -> bool {
    !matches!(dimension, -1 | 1)
}

pub fn column_data_len(mask: u16, ground_up: bool, sky_light: bool) -> usize {
    let sections = mask.count_ones() as usize;
    let per_section = BLOCK_BYTES + LIGHT_BYTES + if sky_light { LIGHT_BYTES } else { 0 };
    sections * per_section + if ground_up { BIOME_BYTES } else { 0 }
}

pub fn decode_column_from(
    cursor: &mut &[u8],
    mask: u16,
    ground_up: bool,
    sky_light: bool,
) -> Result<Column> {
    let needed = column_data_len(mask, ground_up, sky_light);
    if cursor.len() < needed {
        return Err(Error::ChunkDataLength {
            expected: needed,
            actual: cursor.len(),
        });
    }
    let (data, rest) = cursor.split_at(needed);
    *cursor = rest;

    let sections = mask.count_ones() as usize;
    let (blocks, rest) = data.split_at(sections * BLOCK_BYTES);
    let (block_light, rest) = rest.split_at(sections * LIGHT_BYTES);
    let sky_bytes = if sky_light { sections * LIGHT_BYTES } else { 0 };
    let (sky_light_data, _) = rest.split_at(sky_bytes);
    let mut block_arrays = blocks.as_chunks::<BLOCK_BYTES>().0.iter();
    let mut block_light = block_light.as_chunks::<LIGHT_BYTES>().0.iter();
    let mut sky_light_arrays = sky_light_data.as_chunks::<LIGHT_BYTES>().0.iter();
    let mut column = Column::empty();
    for (index, slot) in column.sections.iter_mut().enumerate() {
        if mask >> index & 1 == 1 {
            let bytes = block_arrays
                .next()
                .ok_or(Error::InvalidChunk("missing section"))?;
            let mut section = section_from_bytes(bytes)?;
            let block = block_light
                .next()
                .ok_or(Error::InvalidChunk("missing block light"))?;
            let sky = match sky_light_arrays.next() {
                Some(sky) => LightData::from_bytes(sky),
                None => LightData::Uniform(0),
            };
            section.set_light(LightData::from_bytes(block), sky);
            *slot = Some(section);
        }
    }

    if ground_up {
        let mut biomes = Box::new([0u8; BIOME_BYTES]);
        biomes.copy_from_slice(&data[needed - BIOME_BYTES..]);
        column.biomes = Some(biomes);
    }
    Ok(column)
}

pub fn decode_column(data: &[u8], mask: u16, ground_up: bool, sky_light: bool) -> Result<Column> {
    let mut cursor = data;
    decode_column_from(&mut cursor, mask, ground_up, sky_light)
}

fn section_from_bytes(bytes: &[u8; BLOCK_BYTES]) -> Result<Section> {
    let states: Vec<BlockState> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| BlockState(u16::from_le_bytes(*pair)))
        .collect();
    let states: Box<[BlockState; SECTION_VOLUME]> = states
        .into_boxed_slice()
        .try_into()
        .map_err(|_| Error::InvalidChunk("section size"))?;
    Ok(Section::from_states(states))
}

pub fn encode_column(column: &Column, ground_up: bool, sky_light: bool) -> (u16, Vec<u8>) {
    let mut mask = 0u16;
    let mut out = Vec::new();
    for (index, section) in column.sections.iter().enumerate() {
        if let Some(section) = section {
            mask |= 1 << index;
            for state in section.blocks().iter() {
                out.extend_from_slice(&state.0.to_le_bytes());
            }
        }
    }
    for section in column.sections.iter().flatten() {
        section.block_light().write_to(&mut out);
    }
    if sky_light {
        for section in column.sections.iter().flatten() {
            section.sky_light().write_to(&mut out);
        }
    }
    if ground_up {
        match &column.biomes {
            Some(biomes) => out.extend_from_slice(&biomes[..]),
            None => out.resize(out.len() + BIOME_BYTES, 0),
        }
    }
    (mask, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_column() -> Column {
        let mut column = Column::empty();
        for index in [0usize, 3, 4, 15] {
            let mut section = Section::empty();
            for y in 0..16 {
                for z in 0..16 {
                    for x in 0..16 {
                        let id = ((x + y * 3 + z * 5 + index * 7) % 200) as u16;
                        section.set(x, y, z, BlockState::new(id, ((x + z) % 16) as u8));
                    }
                }
            }
            let mut block = LightData::Uniform(0);
            let mut sky = LightData::Uniform(15);
            if index == 3 {
                for cell in 0..SECTION_VOLUME {
                    block.set(cell, (cell % 16) as u8);
                    sky.set(cell, ((cell / 7) % 16) as u8);
                }
            }
            if index == 4 {
                sky = LightData::Uniform(0);
                block.set(100, 12);
            }
            section.set_light(block, sky);
            column.sections[index] = Some(section);
        }
        let mut biomes = Box::new([0u8; 256]);
        for (i, b) in biomes.iter_mut().enumerate() {
            *b = (i % 40) as u8;
        }
        column.biomes = Some(biomes);
        column
    }

    fn assert_same(a: &Column, b: &Column, sky_light: bool) {
        for i in 0..SECTIONS_PER_COLUMN {
            match (&a.sections[i], &b.sections[i]) {
                (None, None) => {}
                (Some(x), Some(y)) => {
                    assert_eq!(x.blocks()[..], y.blocks()[..]);
                    assert_eq!(x.block_light(), y.block_light());
                    if sky_light {
                        assert_eq!(x.sky_light(), y.sky_light());
                    }
                }
                _ => panic!("section {i} presence differs"),
            }
        }
        assert_eq!(a.biomes, b.biomes);
    }

    #[test]
    fn round_trip_with_sky_light() {
        let column = sample_column();
        let (mask, data) = encode_column(&column, true, true);
        assert_eq!(mask, 0b1000_0000_0001_1001);
        assert_eq!(data.len(), column_data_len(mask, true, true));
        let decoded = decode_column(&data, mask, true, true).unwrap();
        assert_same(&column, &decoded, true);

        let s0 = decoded.sections[0].as_ref().unwrap();
        assert_eq!(s0.get(0, 0, 0), BlockState::new(0, 0));
        assert_eq!(
            s0.get(15, 15, 15),
            column.sections[0].as_ref().unwrap().get(15, 15, 15)
        );
        let s3 = decoded.sections[3].as_ref().unwrap();
        let s4 = decoded.sections[4].as_ref().unwrap();
        assert_eq!(s3.get(15, 15, 0), BlockState::new(81, 15));
        assert_eq!(s4.get(0, 0, 0), BlockState::new(28, 0));
        assert!(decoded.sections[1].is_none());
    }

    #[test]
    fn round_trip_without_sky_light_nether() {
        assert!(!has_sky_light(-1));
        assert!(!has_sky_light(1));
        assert!(has_sky_light(0));
        let column = sample_column();
        let (mask, data) = encode_column(&column, true, false);
        assert_eq!(data.len(), column_data_len(mask, true, false));
        assert!(data.len() < column_data_len(mask, true, true));
        let decoded = decode_column(&data, mask, true, false).unwrap();
        assert_same(&column, &decoded, false);
    }

    #[test]
    fn partial_update_has_no_biomes() {
        let column = sample_column();
        let (mask, data) = encode_column(&column, false, true);
        let decoded = decode_column(&data, mask, false, true).unwrap();
        assert!(decoded.biomes.is_none());
        assert!(decoded.sections[15].is_some());
    }

    #[test]
    fn little_endian_block_values() {
        let mut data = vec![0u8; column_data_len(1, false, false)];
        data[0] = 0x34;
        data[1] = 0x12;
        let column = decode_column(&data, 1, false, false).unwrap();
        assert_eq!(column.sections[0].as_ref().unwrap().get(0, 0, 0).0, 0x1234);
    }

    #[test]
    fn short_data_is_rejected() {
        let column = sample_column();
        let (mask, data) = encode_column(&column, true, true);
        for cut in [1, 256, 2048, data.len() - 1] {
            let err = decode_column(&data[..data.len() - cut], mask, true, true).unwrap_err();
            assert!(matches!(err, Error::ChunkDataLength { .. }));
        }
        assert!(matches!(
            decode_column(&[], 1, false, true),
            Err(Error::ChunkDataLength { .. })
        ));
    }

    #[test]
    fn extra_data_after_the_column_is_ignored() {
        let column = sample_column();
        let (mask, mut data) = encode_column(&column, true, true);
        data.extend_from_slice(&[0, 7, 9]);
        let decoded = decode_column(&data, mask, true, true).unwrap();
        assert_eq!(encode_column(&decoded, true, true).1.len(), data.len() - 3);
    }

    #[test]
    fn full_mask_length_is_bounded() {
        assert_eq!(column_data_len(0xffff, true, true), MAX_COLUMN_DATA);
        assert_eq!(column_data_len(0, true, true), 256);
        assert_eq!(column_data_len(0, false, true), 0);
    }

    #[test]
    fn sequential_columns_share_one_buffer() {
        let a = sample_column();
        let (mask_a, mut data) = encode_column(&a, true, true);
        let (mask_b, data_b) = encode_column(&Column::empty(), true, true);
        data.extend_from_slice(&data_b);
        let mut cursor = &data[..];
        let first = decode_column_from(&mut cursor, mask_a, true, true).unwrap();
        let second = decode_column_from(&mut cursor, mask_b, true, true).unwrap();
        assert!(cursor.is_empty());
        assert_same(&a, &first, true);
        assert!(second.sections.iter().all(Option::is_none));
        assert!(second.biomes.is_some());
    }
}
