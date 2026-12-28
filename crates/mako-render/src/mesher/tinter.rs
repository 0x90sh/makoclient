//! The biome colours of a section and the palette its vertices pick them from. Every colour is
//! worked out for the one cell that needs it: a hillside shows a few cells of many layers.

use mako_world::blocks::tint;
use mako_world::{SECTION_SIZE, SectionPos};

use crate::biome_colors::{self, BiomeColors, ColumnNoise, Kind};

use super::snapshot::BIOME_PAD;
use super::{PALETTE_SIZE, WHITE_TINT};

const COLUMNS: usize = SECTION_SIZE * SECTION_SIZE;
const PADDED_COLUMNS: usize = BIOME_PAD * BIOME_PAD;
const LOOKUP_BITS: u32 = 9;
const LOOKUP_SIZE: usize = 1 << LOOKUP_BITS;

/// Up to this height the colours do not depend on it, so all those cells share one layer.
pub(super) const COOLING_START: i32 = 64;
pub(super) const FLAT_LAYER: usize = SECTION_SIZE;

/// The layer a cached colour belongs to sits above its value, plus one so that 0 is none.
const CHANNEL_BITS: u32 = 16;
const OWN_LAYER_SHIFT: u32 = 3 * CHANNEL_BITS;
const SLOT_LAYER_SHIFT: u32 = 8;

const UNKNOWN: ColumnNoise = ColumnNoise {
    swamp: f64::NAN,
    temperature: f32::NAN,
};

fn lookup_start(color: u32) -> usize {
    (color.wrapping_mul(0x9E37_79B1) >> (32 - LOOKUP_BITS)) as usize
}

pub(super) fn pack_rgb([r, g, b]: [u8; 3]) -> u32 {
    u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b)
}

pub(super) fn rgb_distance(a: u32, b: u32) -> u32 {
    (0..3)
        .map(|i| {
            let d = ((a >> (i * 8)) & 255) as i32 - ((b >> (i * 8)) & 255) as i32;
            (d * d) as u32
        })
        .sum()
}

pub(super) struct Tinter {
    pub(super) colors: Option<&'static BiomeColors>,
    biomes: [u8; PADDED_COLUMNS],
    uniform_biome: Option<u8>,
    origin: [i32; 3],
    /// NaN where it was not asked for yet. Kept while the sections come from one column.
    noise: Box<[ColumnNoise; PADDED_COLUMNS]>,
    /// By kind, the last colour of each padded column on its own.
    own: Box<[[u64; PADDED_COLUMNS]; 3]>,
    /// By kind, the last palette slot of each column.
    slots: Box<[[u16; COLUMNS]; 3]>,
    pub(super) palette: [u32; PALETTE_SIZE],
    lookup: [u8; LOOKUP_SIZE],
    pub(super) len: usize,
}

impl Tinter {
    pub(super) fn new() -> Self {
        Self {
            colors: None,
            biomes: [mako_world::biome::PLAINS; PADDED_COLUMNS],
            uniform_biome: None,
            origin: [0; 3],
            noise: Box::new([UNKNOWN; PADDED_COLUMNS]),
            own: Box::new([[0; PADDED_COLUMNS]; 3]),
            slots: Box::new([[0; COLUMNS]; 3]),
            palette: [WHITE_TINT; PALETTE_SIZE],
            lookup: Self::empty_lookup(),
            len: 1,
        }
    }

    fn empty_lookup() -> [u8; LOOKUP_SIZE] {
        let mut lookup = [0; LOOKUP_SIZE];
        lookup[lookup_start(WHITE_TINT)] = 1;
        lookup
    }

    pub(super) fn begin(&mut self, biomes: &[u8; PADDED_COLUMNS], pos: SectionPos) {
        self.biomes = *biomes;
        let first = biomes[0];
        let differs = biomes.iter().fold(0, |differs, b| differs | (b ^ first));
        self.uniform_biome = (differs == 0).then_some(first);
        let origin = [pos.x, pos.y, pos.z].map(|c| c * SECTION_SIZE as i32);
        if [origin[0], origin[2]] != [self.origin[0], self.origin[2]] {
            self.noise.fill(UNKNOWN);
        }
        self.origin = origin;
        self.own.as_flattened_mut().fill(0);
        self.slots.as_flattened_mut().fill(0);
        self.palette[..self.len].fill(WHITE_TINT);
        self.lookup = Self::empty_lookup();
        self.len = 1;
    }

    pub(super) fn layer(&self, y: u32) -> usize {
        if self.origin[1] + y as i32 <= COOLING_START {
            FLAT_LAYER
        } else {
            (y as usize).min(SECTION_SIZE - 1)
        }
    }

    /// The colour of a padded column without its neighbours, one channel per 16 bits.
    fn own(&mut self, colors: &BiomeColors, kind: Kind, layer: usize, column: usize) -> u64 {
        let tag = layer as u64 + 1;
        let known = self.own[kind as usize][column];
        if known >> OWN_LAYER_SHIFT == tag {
            return known;
        }
        let biome = self.biomes[column];
        let x = self.origin[0] + (column % BIOME_PAD) as i32 - 1;
        let z = self.origin[2] + (column / BIOME_PAD) as i32 - 1;
        let noise = &mut self.noise[column];
        if BiomeColors::is_swamp(biome) {
            if kind == Kind::Grass && noise.swamp.is_nan() {
                noise.swamp = colors.swamp_noise(x, z);
            }
        } else if layer != FLAT_LAYER
            && kind != Kind::Water
            && !BiomeColors::is_mesa(biome)
            && noise.temperature.is_nan()
        {
            noise.temperature = colors.temperature_noise_at(x, z);
        }
        let y = if layer == FLAT_LAYER {
            COOLING_START
        } else {
            self.origin[1] + layer as i32
        };
        let color = colors.color_at(kind, biome, y, *noise);
        let own = color
            .iter()
            .fold(tag, |own, c| own << CHANNEL_BITS | u64::from(*c));
        self.own[kind as usize][column] = own;
        own
    }

    /// The mean colour of the nine columns around a cell.
    pub(super) fn color(
        &mut self,
        colors: &BiomeColors,
        kind: Kind,
        layer: usize,
        [x, z]: [usize; 2],
    ) -> u32 {
        if let Some(biome) = self.uniform_biome
            && !BiomeColors::is_swamp(biome)
            && (layer == FLAT_LAYER || kind == Kind::Water || BiomeColors::is_mesa(biome))
        {
            return pack_rgb(colors.color(kind, biome));
        }
        let mut sum = 0;
        for row in z..z + 3 {
            for column in x..x + 3 {
                sum += self.own(colors, kind, layer, row * BIOME_PAD + column);
            }
        }
        let mean = |channel: u32| ((sum >> (channel * CHANNEL_BITS)) as u16 / 9) as u8;
        pack_rgb([mean(2), mean(1), mean(0)])
    }

    pub(super) fn intern(&mut self, color: u32) -> u32 {
        let mut probe = lookup_start(color);
        while let Some(slot) = self.lookup[probe].checked_sub(1) {
            if self.palette[usize::from(slot)] == color {
                return u32::from(slot);
            }
            probe = (probe + 1) & (LOOKUP_SIZE - 1);
        }
        if self.len < PALETTE_SIZE {
            self.palette[self.len] = color;
            self.lookup[probe] = (self.len + 1) as u8;
            self.len += 1;
            return (self.len - 1) as u32;
        }
        (1..PALETTE_SIZE)
            .min_by_key(|slot| rgb_distance(self.palette[*slot], color))
            .map_or(0, |slot| slot as u32)
    }

    /// The palette slot for a face of the cell at `x`, `y`, `z`.
    pub(super) fn slot(&mut self, kind: u8, [x, y, z]: [u32; 3]) -> u32 {
        let biome_kind = match kind {
            tint::NONE => return 0,
            tint::GRASS => Kind::Grass,
            tint::FOLIAGE => Kind::Foliage,
            tint::WATER => Kind::Water,
            fixed => return self.intern(pack_rgb(tint::color(fixed))),
        };
        let Some(colors) = self.colors.or_else(biome_colors::installed) else {
            return self.intern(pack_rgb(tint::color(kind)));
        };
        let (x, z) = (x as usize, z as usize);
        let layer = self.layer(y);
        let tag = layer as u16 + 1;
        let known = self.slots[biome_kind as usize][z * SECTION_SIZE + x];
        if known >> SLOT_LAYER_SHIFT == tag {
            return u32::from(known) & ((1 << SLOT_LAYER_SHIFT) - 1);
        }
        let color = self.color(colors, biome_kind, layer, [x, z]);
        let slot = self.intern(color);
        self.slots[biome_kind as usize][z * SECTION_SIZE + x] =
            tag << SLOT_LAYER_SHIFT | slot as u16;
        slot
    }
}

const _: () = assert!(PALETTE_SIZE <= 1 << SLOT_LAYER_SHIFT);
