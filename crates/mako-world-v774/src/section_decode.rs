//! Turns the section data of a chunk packet into [`Section`]s and [`BiomeSection`]s.

use mako_protocol::codec::{read_u8, read_var_int};
use mako_protocol::v774::chunk::{
    MAX_SECTIONS, Palette, PalettedContainer, SECTION_BIOMES, SECTION_BLOCKS,
};

use crate::section::{PackedCells, SMALL_PALETTE, Section};
use crate::{AIR, BiomeId, BiomeSection, BlockState};

const MAX_BITS: usize = 32;
const MAX_PALETTE: usize = 4096;
/// Containers with at least this many bits a cell hold ids instead of palette indices.
const DIRECT_BLOCKS: usize = 9;
const DIRECT_BIOMES: usize = 4;

/// Reads the sections of a chunk packet without building the packet's containers first. `None`
/// for anything that is not exactly `count` good sections: the caller then takes the packet
/// apart the slow way, which names the error.
pub(crate) fn read_sections(
    mut data: &[u8],
    count: usize,
) -> Option<(Vec<Section>, Vec<BiomeSection>)> {
    if count > MAX_SECTIONS {
        return None;
    }
    let mut sections = Vec::with_capacity(count);
    let mut biomes = Vec::with_capacity(count);
    let mut ids = Vec::new();
    for _ in 0..count {
        // The number of blocks that are not air comes first.
        data = data.get(2..)?;
        sections.push(read_blocks(&mut data, &mut ids)?);
        biomes.push(read_biomes(&mut data, &mut ids)?);
    }
    data.is_empty().then_some((sections, biomes))
}

/// Reads one container: its bits a cell, its longs, and its palette into `ids` (one id for no
/// bits, nothing when the cells hold ids themselves).
fn read_container<'a>(
    data: &mut &'a [u8],
    ids: &mut Vec<i32>,
    entries: usize,
    direct_from: usize,
) -> Option<(usize, &'a [[u8; 8]])> {
    let bits = usize::from(read_u8(data).ok()?);
    ids.clear();
    if bits == 0 {
        ids.push(read_var_int(data).ok()?);
        return Some((0, &[]));
    }
    if bits > MAX_BITS {
        return None;
    }
    if bits < direct_from {
        let len = usize::try_from(read_var_int(data).ok()?).ok()?;
        if len > MAX_PALETTE {
            return None;
        }
        for _ in 0..len {
            ids.push(read_var_int(data).ok()?);
        }
    }
    let (longs, rest) = data.split_at_checked(entries.div_ceil(64 / bits) * 8)?;
    *data = rest;
    Some((bits, longs.as_chunks::<8>().0))
}

fn read_blocks(data: &mut &[u8], ids: &mut Vec<i32>) -> Option<Section> {
    let (bits, longs) = read_container(data, ids, SECTION_BLOCKS, DIRECT_BLOCKS)?;
    let longs = longs.iter().map(|&long| u64::from_be_bytes(long));
    if bits == 0 {
        uniform(*ids.first()?)
    } else if bits < DIRECT_BLOCKS {
        from_indices(bits, ids, longs)
    } else {
        let mut states = Box::new([AIR; SECTION_BLOCKS]);
        read_ids(bits, longs, &mut states[..])?;
        Some(Section::from_states(&states))
    }
}

fn read_biomes(data: &mut &[u8], ids: &mut Vec<i32>) -> Option<BiomeSection> {
    let (bits, longs) = read_container(data, ids, SECTION_BIOMES, DIRECT_BIOMES)?;
    if bits == 0 {
        return Some(BiomeSection::Uniform(
            BiomeId::try_from(*ids.first()?).ok()?,
        ));
    }
    let mut biomes = [0; SECTION_BIOMES];
    read_ids(
        bits,
        longs.iter().map(|&long| u64::from_be_bytes(long)),
        &mut biomes,
    )?;
    if bits < DIRECT_BIOMES {
        for biome in &mut biomes {
            *biome = u32::try_from(*ids.get(*biome as usize)?).ok()?;
        }
    }
    Some(BiomeSection::from_ids(&biomes))
}

/// Writes the raw value of every cell to `out`, `None` when one is no id (a negative number).
fn read_ids(bits: usize, longs: impl Iterator<Item = u64>, out: &mut [u32]) -> Option<()> {
    let mask = u32::MAX >> (32 - bits);
    for (cells, mut long) in out.chunks_mut(64 / bits).zip(longs) {
        for cell in cells {
            *cell = long as u32 & mask;
            long >>= bits;
        }
    }
    (bits < 32 || out.iter().all(|&id| i32::try_from(id).is_ok())).then_some(())
}

fn uniform(id: i32) -> Option<Section> {
    Some(Section::Uniform(BlockState::try_from(id).ok()?))
}

/// `None` when an index is outside the palette or a used state id is negative.
pub(crate) fn section_from_container(blocks: &PalettedContainer) -> Option<Section> {
    match &blocks.palette {
        Palette::Single(id) => uniform(*id),
        Palette::Indirect(ids) if (1..=8).contains(&blocks.bits) => {
            let bits = usize::from(blocks.bits);
            if blocks.data.len() < SECTION_BLOCKS.div_ceil(64 / bits) {
                return None;
            }
            from_indices(bits, ids, blocks.data.iter().map(|&long| long as u64))
        }
        _ => from_cells(blocks),
    }
}

fn from_cells(blocks: &PalettedContainer) -> Option<Section> {
    let mut states = Box::new([AIR; SECTION_BLOCKS]);
    for (i, state) in states.iter_mut().enumerate() {
        *state = BlockState::try_from(blocks.get(i)?).ok()?;
    }
    Some(Section::from_states(&states))
}

/// A section from palette indices of one to eight bits; `longs` holds all of them.
fn from_indices(bits: usize, ids: &[i32], longs: impl Iterator<Item = u64>) -> Option<Section> {
    let mut used = [false; SMALL_PALETTE];
    // Vanilla servers send at least four bits, which most sections need: those stay as they are.
    if bits == 4 {
        let mut cells = PackedCells::from_nibble_longs(longs);
        let mut pairs = [false; 256];
        for &byte in cells.bytes() {
            pairs[usize::from(byte)] = true;
        }
        for (pair, _) in pairs.iter().enumerate().filter(|(_, seen)| **seen) {
            used[pair & 15] = true;
            used[pair >> 4] = true;
        }
        let palette = UsedPalette::new(&used, ids)?;
        if let [only] = palette.states[..] {
            return Some(Section::Uniform(only));
        }
        if palette.renumbered {
            let slot = |index: usize| palette.slots[index];
            let pairs: [u8; 256] = std::array::from_fn(|b| slot(b & 15) | (slot(b >> 4) << 4));
            for byte in cells.bytes_mut() {
                *byte = pairs[usize::from(*byte)];
            }
        }
        return Some(Section::Palette {
            cells: cells.resized(palette.states.len()),
            palette: palette.states.into_boxed_slice(),
        });
    }

    let mask = ((1u16 << bits) - 1) as u8;
    let mut indices = [0u8; SECTION_BLOCKS];
    for (cells, mut long) in indices.chunks_mut(64 / bits).zip(longs) {
        for index in cells {
            *index = long as u8 & mask;
            used[usize::from(*index)] = true;
            long >>= bits;
        }
    }
    let palette = UsedPalette::new(&used, ids)?;
    if let [only] = palette.states[..] {
        return Some(Section::Uniform(only));
    }
    if palette.renumbered {
        for index in &mut indices {
            *index = palette.slots[usize::from(*index)];
        }
    }
    Some(Section::Palette {
        cells: PackedCells::pack(&indices, palette.states.len()),
        palette: palette.states.into_boxed_slice(),
    })
}

/// The packet's palette without the unused and repeated entries servers may send, which
/// `Section` does not allow.
struct UsedPalette {
    states: Vec<BlockState>,
    /// The new place of each entry of the packet's palette.
    slots: [u8; SMALL_PALETTE],
    renumbered: bool,
}

impl UsedPalette {
    fn new(used: &[bool; SMALL_PALETTE], ids: &[i32]) -> Option<Self> {
        let mut palette = Self {
            states: Vec::with_capacity(ids.len().min(SMALL_PALETTE)),
            slots: [0; SMALL_PALETTE],
            renumbered: false,
        };
        for wire in (0..SMALL_PALETTE).filter(|&wire| used[wire]) {
            let state = BlockState::try_from(*ids.get(wire)?).ok()?;
            let known = if palette.states.contains(&state) {
                palette.states.iter().position(|&known| known == state)
            } else {
                None
            };
            let slot = known.unwrap_or_else(|| {
                palette.states.push(state);
                palette.states.len() - 1
            });
            palette.slots[wire] = slot as u8;
            palette.renumbered |= slot != wire;
        }
        Some(palette)
    }
}

#[cfg(test)]
mod tests {
    use mako_protocol::codec::{write_i64, write_u8, write_var_int};

    use super::*;
    use crate::tests::assert_canonical;

    fn container(bits: u8, ids: Option<&[i32]>, raw: impl Fn(usize) -> u64) -> PalettedContainer {
        let bytes = container_bytes(bits, ids, raw);
        PalettedContainer::read(&mut bytes.as_slice(), SECTION_BLOCKS, 9).unwrap()
    }

    fn container_bytes(bits: u8, ids: Option<&[i32]>, raw: impl Fn(usize) -> u64) -> Vec<u8> {
        let mut bytes = Vec::new();
        write_u8(&mut bytes, bits);
        if let Some(ids) = ids {
            write_var_int(&mut bytes, ids.len() as i32);
            for &id in ids {
                write_var_int(&mut bytes, id);
            }
        }
        let per_long = 64 / usize::from(bits);
        for long in 0..SECTION_BLOCKS.div_ceil(per_long) {
            let mut value = 0u64;
            for slot in 0..per_long {
                let i = long * per_long + slot;
                if i < SECTION_BLOCKS {
                    value |= raw(i) << (slot * usize::from(bits));
                }
            }
            write_i64(&mut bytes, value as i64);
        }
        bytes
    }

    fn check(blocks: &PalettedContainer) -> Section {
        let cells: Vec<BlockState> = (0..SECTION_BLOCKS)
            .map(|i| BlockState::try_from(blocks.get(i).unwrap()).unwrap())
            .collect();
        let section = section_from_container(blocks).unwrap();
        assert_canonical(&section, cells.as_slice().try_into().unwrap());
        section
    }

    fn scattered(i: usize) -> usize {
        (i.wrapping_mul(2_654_435_761) >> 7) ^ i
    }

    #[test]
    fn every_palette_width_reads_the_same_blocks_as_the_packet() {
        for bits in 1..=8u8 {
            let len = 1usize << bits;
            let ids: Vec<i32> = (0..len as i32).map(|id| id * 3 + 1).collect();
            let section = check(&container(bits, Some(&ids), |i| {
                (scattered(i) % len) as u64
            }));
            assert!(matches!(section, Section::Palette { .. }), "{bits} bits");
        }
    }

    #[test]
    fn direct_states_read_the_same_blocks_as_the_packet() {
        let many = check(&container(15, None, |i| i as u64));
        assert!(matches!(many, Section::Direct(_)));
        let few = check(&container(15, None, |i| (i % 7) as u64));
        assert!(matches!(few, Section::Palette { .. }));
    }

    #[test]
    fn unused_and_repeated_palette_entries_are_dropped() {
        let ids = [40, 7, 40, 9, 7, -1, 12];
        let section = check(&container(4, Some(&ids), |i| [1, 2, 0, 4, 6][i % 5]));
        assert!(matches!(&section, Section::Palette { palette, .. } if palette.len() == 3));
        assert_eq!(
            check(&container(4, Some(&ids), |i| [0, 2][i % 2])),
            Section::Uniform(40)
        );
    }

    #[test]
    fn bad_indices_and_negative_states_are_refused() {
        let past_the_palette = container(4, Some(&[1, 2]), |i| u64::from(i == 4095) * 2);
        assert!(section_from_container(&past_the_palette).is_none());
        let negative = container(4, Some(&[1, -5]), |i| u64::from(i == 9));
        assert!(section_from_container(&negative).is_none());
        let mut short = container(4, Some(&[1, 2]), |_| 0);
        short.data.pop();
        assert!(section_from_container(&short).is_none());
    }

    /// Reads section data both ways: straight, and through the packet's containers.
    fn check_data(data: &[u8], count: usize) -> Option<Vec<Section>> {
        let slow = mako_protocol::v774::chunk::read_sections(data, count)
            .ok()
            .and_then(|containers| {
                containers
                    .iter()
                    .map(|c| {
                        Some((
                            section_from_container(&c.blocks)?,
                            BiomeSection::from_container(&c.biomes)?,
                        ))
                    })
                    .collect::<Option<(Vec<_>, Vec<_>)>>()
            });
        let fast = read_sections(data, count);
        assert_eq!(fast, slow);
        fast.map(|(sections, _)| sections)
    }

    #[test]
    fn recorded_chunks_read_alike_with_and_without_containers() {
        use mako_protocol::Packet;
        use mako_protocol::v774::chunk::ChunkData;
        for (packet, count) in [
            (
                &include_bytes!("../tests/data/chunk_sky_overworld.bin")[..],
                24,
            ),
            (&include_bytes!("../tests/data/chunk_sky_gap.bin")[..], 24),
            (
                &include_bytes!("../tests/data/chunk_sky_nether.bin")[..],
                16,
            ),
        ] {
            let data = ChunkData::decode(packet).unwrap().data;
            assert_eq!(check_data(&data, count).unwrap().len(), count);
            assert!(check_data(&data, count - 1).is_none());
            assert!(check_data(&data, count + 1).is_none());
            assert!(check_data(&data[..data.len() - 1], count).is_none());
        }
    }

    #[test]
    fn every_width_reads_alike_with_and_without_containers() {
        let biomes: [(u8, Vec<i32>, i32); 5] = [
            (0, vec![40], 1),
            (1, vec![3, 9], 2),
            (3, vec![1, 2, 300, 4, 5, 6, 7, 8], 8),
            (6, Vec::new(), 64),
            (9, Vec::new(), 500),
        ];
        for bits in (1..=15u8).chain([32]) {
            for (biome_bits, biome_ids, kinds) in &biomes {
                let mut data = vec![0, 1];
                let ids: Vec<i32> = (0..1i32 << bits.min(8)).map(|id| id * 5 + 2).collect();
                let ids = (bits < 9).then_some(&ids[..]);
                data.extend(container_bytes(bits, ids, |i| {
                    (scattered(i) % (1usize << bits.min(12))) as u64
                }));
                write_u8(&mut data, *biome_bits);
                if *biome_bits < 4 {
                    if *biome_bits > 0 {
                        write_var_int(&mut data, biome_ids.len() as i32);
                    }
                    for &id in biome_ids {
                        write_var_int(&mut data, id);
                    }
                }
                if *biome_bits > 0 {
                    let per_long = 64 / usize::from(*biome_bits);
                    for long in 0..SECTION_BIOMES.div_ceil(per_long) {
                        let value = (0..per_long).fold(0u64, |value, slot| {
                            let raw = (long * per_long + slot) as u64 * 7 % *kinds as u64;
                            value | (raw << (slot * usize::from(*biome_bits)))
                        });
                        write_i64(&mut data, value as i64);
                    }
                }
                assert!(check_data(&data, 1).is_some(), "{bits} {biome_bits}");
            }
        }
        // A negative id at 32 bits a cell.
        let mut data = vec![0, 1];
        data.extend(container_bytes(32, None, |i| u64::from(i == 77) << 31));
        data.extend([0, 0]);
        assert!(check_data(&data, 1).is_none());
    }
}
