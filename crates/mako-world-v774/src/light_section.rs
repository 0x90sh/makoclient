//! The light of a 16 by 16 by 16 section, four bits a cell.

use mako_protocol::v774::chunk::{LIGHT_ARRAY_BYTES, SECTION_BLOCKS};

use crate::section::cell;

const LAYERS: usize = 16;
const LAYER_CELLS: usize = SECTION_BLOCKS / LAYERS;
const LAYER_BYTES: usize = LIGHT_ARRAY_BYTES / LAYERS;
/// With more stored layers than this the whole array takes about as much.
const MAX_STORED: u8 = 12;
/// A head from here on numbers a stored layer, one below it is the level of the whole layer.
const STORED: u8 = 16;

/// The levels of one section. How they are stored may differ between equal sections: equality
/// compares the levels.
#[derive(Debug, Clone)]
pub enum LightSection {
    /// The server has sent nothing for this section; `World::sky_source` says what it holds.
    Absent,
    Uniform(u8),
    Layers(LightLayers),
    Array(Box<[u8; LIGHT_ARRAY_BYTES]>),
}

/// Light with layers that hold one level throughout, as above the ground (15) and below it (0): a
/// head for each layer from the lowest up, then the bytes of the other layers.
#[derive(Debug, Clone)]
pub struct LightLayers(Box<[u8]>);

impl LightLayers {
    fn stored(&self, head: u8) -> &[u8] {
        &self.0[LAYERS + usize::from(head - STORED) * LAYER_BYTES..][..LAYER_BYTES]
    }

    fn get(&self, i: usize) -> u8 {
        let head = self.0[i / LAYER_CELLS];
        if head < STORED {
            head
        } else {
            nibble(self.stored(head), i % LAYER_CELLS)
        }
    }

    fn to_array(&self) -> Box<[u8; LIGHT_ARRAY_BYTES]> {
        let mut array = Box::new([0; LIGHT_ARRAY_BYTES]);
        for (layer, &head) in array
            .as_chunks_mut::<LAYER_BYTES>()
            .0
            .iter_mut()
            .zip(&self.0[..LAYERS])
        {
            if head < STORED {
                layer.fill(head * 0x11);
            } else {
                layer.copy_from_slice(self.stored(head));
            }
        }
        array
    }
}

/// Copies one layer of `levels` over all of them.
pub(crate) fn repeat_layer(levels: &mut [u8; SECTION_BLOCKS], layer: usize) {
    let layers = levels.as_chunks_mut::<LAYER_CELLS>().0;
    let copied = layers[layer];
    layers.fill(copied);
}

fn nibble(bytes: &[u8], i: usize) -> u8 {
    (bytes[i >> 1] >> ((i & 1) * 4)) & 15
}

impl LightSection {
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        Some(Self::from_array(bytes.try_into().ok()?))
    }

    fn from_array(array: &[u8; LIGHT_ARRAY_BYTES]) -> Self {
        let layers = array.as_chunks::<LAYER_BYTES>().0;
        let mut heads = [0u8; LAYERS];
        let mut stored = 0;
        for (head, layer) in heads.iter_mut().zip(layers) {
            let first = layer[0];
            if first & 15 == first >> 4 && *layer == [first; LAYER_BYTES] {
                *head = first & 15;
            } else {
                *head = STORED + stored;
                stored += 1;
            }
        }
        if stored == 0 && heads == [heads[0]; LAYERS] {
            return Self::Uniform(heads[0]);
        }
        if stored > MAX_STORED {
            return Self::Array(Box::new(*array));
        }
        let mut bytes = Vec::with_capacity(LAYERS + usize::from(stored) * LAYER_BYTES);
        bytes.extend_from_slice(&heads);
        for (head, layer) in heads.iter().zip(layers) {
            if *head >= STORED {
                bytes.extend_from_slice(layer);
            }
        }
        Self::Layers(LightLayers(bytes.into_boxed_slice()))
    }

    /// A section from one level (0 to 15) a cell.
    pub(crate) fn from_levels(levels: &[u8; SECTION_BLOCKS]) -> Self {
        let mut array = [0; LIGHT_ARRAY_BYTES];
        for (byte, [low, high]) in array.iter_mut().zip(levels.as_chunks::<2>().0) {
            *byte = (low & 15) | (high << 4);
        }
        Self::from_array(&array)
    }

    /// Writes down every cell's level, the way `get` reads them.
    pub(crate) fn levels(&self, out: &mut [u8; SECTION_BLOCKS]) {
        let spread = |bytes: &[u8], out: &mut [u8]| {
            for (byte, cells) in bytes.iter().zip(out.as_chunks_mut::<2>().0) {
                *cells = [byte & 15, byte >> 4];
            }
        };
        match self {
            Self::Absent => out.fill(0),
            Self::Uniform(level) => out.fill(*level),
            Self::Layers(layers) => {
                let heads = &layers.0[..LAYERS];
                for (&head, out) in heads.iter().zip(out.as_chunks_mut::<LAYER_CELLS>().0) {
                    if head < STORED {
                        out.fill(head);
                    } else {
                        spread(layers.stored(head), out);
                    }
                }
            }
            Self::Array(array) => spread(&array[..], out),
        }
    }

    #[inline]
    pub fn get(&self, x: usize, y: usize, z: usize) -> u8 {
        self.at(cell(x & 15, y & 15, z & 15))
    }

    #[inline]
    fn at(&self, i: usize) -> u8 {
        match self {
            Self::Absent => 0,
            Self::Uniform(level) => *level,
            Self::Layers(layers) => layers.get(i),
            Self::Array(array) => nibble(&array[..], i),
        }
    }

    /// The sixteen levels of the row at `y` and `z`, by x: cheaper than sixteen `get`s.
    pub fn row(&self, y: usize, z: usize) -> [u8; 16] {
        let first = cell(0, y & 15, z & 15);
        let spread = |bytes: &[u8]| std::array::from_fn(|x| nibble(bytes, x));
        match self {
            Self::Absent => [0; 16],
            Self::Uniform(level) => [*level; 16],
            Self::Layers(layers) => {
                let head = layers.0[first / LAYER_CELLS];
                if head < STORED {
                    [head; 16]
                } else {
                    spread(&layers.stored(head)[(first % LAYER_CELLS) >> 1..][..8])
                }
            }
            Self::Array(array) => spread(&array[first >> 1..][..8]),
        }
    }

    /// Sets one cell, turning a section that does not store it into an array first.
    pub fn set(&mut self, x: usize, y: usize, z: usize, level: u8) {
        let level = level & 15;
        let i = cell(x & 15, y & 15, z & 15);
        if let Self::Absent = *self {
            *self = Self::Uniform(0);
        }
        if self.at(i) == level {
            return;
        }
        match self {
            Self::Absent | Self::Array(_) => {}
            Self::Uniform(old) => *self = Self::Array(Box::new([*old * 0x11; LIGHT_ARRAY_BYTES])),
            Self::Layers(layers) => *self = Self::Array(layers.to_array()),
        }
        if let Self::Array(array) = self {
            let byte = &mut array[i >> 1];
            *byte = if i & 1 == 0 {
                (*byte & 0xf0) | level
            } else {
                (*byte & 0x0f) | (level << 4)
            };
        }
    }
}

impl PartialEq for LightSection {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Absent, Self::Absent) => true,
            (Self::Absent, _) | (_, Self::Absent) => false,
            (Self::Uniform(a), Self::Uniform(b)) => a == b,
            _ => (0..SECTION_BLOCKS).all(|i| self.at(i) == other.at(i)),
        }
    }
}

impl Eq for LightSection {}

#[cfg(test)]
mod tests {
    use super::*;

    /// Levels with `mixed` layers that vary and the others at one level each.
    fn sample(mixed: usize) -> [u8; SECTION_BLOCKS] {
        std::array::from_fn(|i| {
            let y = i / LAYER_CELLS;
            if (y * 5) % LAYERS < mixed {
                ((i * 11) ^ (i >> 4)) as u8 & 15
            } else {
                y as u8
            }
        })
    }

    fn check(section: &LightSection, levels: &[u8; SECTION_BLOCKS]) {
        let mut read = [0; SECTION_BLOCKS];
        section.levels(&mut read);
        assert_eq!(read, *levels);
        for (i, &level) in levels.iter().enumerate() {
            assert_eq!(section.get(i & 15, i >> 8, (i >> 4) & 15), level, "{i}");
        }
        for (i, row) in levels.as_chunks::<16>().0.iter().enumerate() {
            assert_eq!(section.row(i >> 4, i & 15), *row, "row {i}");
        }
    }

    #[test]
    fn every_storage_reads_the_same_levels() {
        for mixed in 0..=LAYERS {
            let levels = sample(mixed);
            let section = LightSection::from_levels(&levels);
            assert_eq!(
                matches!(section, LightSection::Layers(_)),
                mixed <= usize::from(MAX_STORED),
                "{mixed}"
            );
            check(&section, &levels);
        }
        let flat = LightSection::from_bytes(&[0x77; LIGHT_ARRAY_BYTES]);
        assert!(matches!(flat, Some(LightSection::Uniform(7))));
        check(&LightSection::Uniform(7), &[7; SECTION_BLOCKS]);
        check(&LightSection::Absent, &[0; SECTION_BLOCKS]);
        assert!(LightSection::from_bytes(&[0; 16]).is_none());
        // One byte repeated, but two different levels in it.
        let striped = LightSection::from_bytes(&[0x12; LIGHT_ARRAY_BYTES]);
        assert_eq!(
            striped.map(|light| light.row(3, 4)[..2].to_vec()),
            Some(vec![2, 1])
        );
    }

    #[test]
    fn a_set_cell_changes_alone_in_every_storage() {
        for mixed in [0, 3, LAYERS] {
            let mut levels = sample(mixed);
            let mut section = LightSection::from_levels(&levels);
            for i in [0, 1, 700, 2049, SECTION_BLOCKS - 1] {
                levels[i] = 15 - levels[i];
                section.set(i & 15, i >> 8, (i >> 4) & 15, levels[i]);
                check(&section, &levels);
            }
            assert_eq!(section, LightSection::from_levels(&levels));
        }
        let mut dark = LightSection::Absent;
        dark.set(0, 0, 0, 0);
        assert!(matches!(dark, LightSection::Uniform(0)));
        assert_ne!(dark, LightSection::Absent);
    }
}
