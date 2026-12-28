//! The tint colours of a section: which colours its vertices name, and the biome colours of grass,
//! leaves and water, blended over the columns around a block.

use mako_world::SectionPos;
use mako_world_v774::{BiomeId, World};

use crate::mesher::PALETTE_SIZE;

use super::biome_tint::{
    BIOME_REGISTRY_NAME, BiomeTints, BiomeVisual, GrassModifier, Source, pack_rgb, swamp_grass,
};
use super::models::TintKind;
use super::surroundings::{Columns, SECTION_SIZE};

const WHITE_TINT: u32 = 0xFF_FFFF;
const GRASS_TINT: u32 = 0x7C_BD6B;
const FOLIAGE_TINT: u32 = 0x48_B518;
const DRY_FOLIAGE_TINT: u32 = 0x7B_5334;
const WATER_TINT: u32 = 0x3F_76E4;
const BIRCH_TINT: u32 = 0x80_A755;
const SPRUCE_TINT: u32 = 0x61_9961;
const LILY_PAD_TINT: u32 = 0x20_8030;

/// The flat colour for tinted faces of this kind when no biome colours are installed (and the
/// colour particles of the block use), as `0xRRGGBB`.
pub fn tint_rgb(kind: TintKind) -> u32 {
    match kind {
        TintKind::None => WHITE_TINT,
        TintKind::Grass => GRASS_TINT,
        TintKind::Foliage => FOLIAGE_TINT,
        TintKind::DryFoliage => DRY_FOLIAGE_TINT,
        TintKind::Water => WATER_TINT,
        TintKind::Birch => BIRCH_TINT,
        TintKind::Spruce => SPRUCE_TINT,
        TintKind::LilyPad => LILY_PAD_TINT,
        TintKind::State(colour) => colour,
    }
}

/// Which of a biome's colours tints this kind, `None` for the ones no biome changes.
fn source(kind: TintKind) -> Option<Source> {
    match kind {
        TintKind::None
        | TintKind::Birch
        | TintKind::Spruce
        | TintKind::LilyPad
        | TintKind::State(_) => None,
        TintKind::Grass => Some(Source::Grass),
        TintKind::Foliage => Some(Source::Foliage),
        TintKind::DryFoliage => Some(Source::DryFoliage),
        TintKind::Water => Some(Source::Water),
    }
}

/// The colour the tinted faces of a block at `at` have, as `0xRRGGBB`, for what is drawn on its
/// own: the pieces that fly off it. `blend` is the Biome Blend option.
pub fn block_tint(world: &World, kind: TintKind, at: [i32; 3], blend: u8) -> u32 {
    source(kind)
        .zip(super::biome_tint::installed())
        .map_or(tint_rgb(kind), |(source, tints)| {
            blended_at(world, tints, source, at, blend)
        })
}

fn blended_at(
    world: &World,
    tints: &BiomeTints,
    source: Source,
    [x, y, z]: [i32; 3],
    blend: u8,
) -> u32 {
    // As in `Tinter::enter_layer`.
    let middle = [x, z].map(|v| (v & !15) + 8);
    let middle = world.biome(middle[0], y, middle[1]).unwrap_or(0);
    let reach = i32::from(blend).min(MAX_BLEND as i32);
    let mut sum = [0; 3];
    let mut last: Option<(BiomeId, &BiomeVisual)> = None;
    for x in (-reach..=reach).map(|by| x.saturating_add(by)) {
        for z in (-reach..=reach).map(|by| z.saturating_add(by)) {
            let id = world.biome(x, y, z).unwrap_or(middle);
            let visual = match last {
                Some((known, visual)) if known == id => visual,
                _ => visual_of(world, tints, id),
            };
            last = Some((id, visual));
            for (sum, channel) in sum.iter_mut().zip(tints.colour(visual, source, x, z)) {
                *sum += u32::from(channel);
            }
        }
    }
    let count = (2 * reach as u32 + 1).pow(2);
    pack_rgb(sum.map(|sum| (sum / count) as u8))
}

fn visual_of<'a>(world: &World, tints: &'a BiomeTints, id: BiomeId) -> &'a BiomeVisual {
    let name = world.registries.name(BIOME_REGISTRY_NAME, id as i32);
    tints.visual(name.unwrap_or("minecraft:plains"))
}

/// Default Biome Blend option (5x5).
pub const DEFAULT_BIOME_BLEND: u8 = 2;
const MAX_BLEND: usize = 7;
/// Block columns the widest blend of a section reads along an axis.
const SAMPLE_SIDE: usize = SECTION_SIZE + 2 * MAX_BLEND;
/// The block columns of a section.
const COLUMNS: usize = SECTION_SIZE * SECTION_SIZE;

/// Biomes change every four blocks. A patch holds the cells of one layer from two before the
/// section to two after it, which is as far as the widest blend reaches.
const CELL: usize = 4;
const CELL_BORDER: usize = 2;
const CELLS: usize = SECTION_SIZE / CELL + 2 * CELL_BORDER;
/// The cell in the middle of the section.
const MIDDLE: usize = CELLS / 2;

const SOURCES: usize = 4;
/// No slot of the palette.
const UNSET: u8 = u8::MAX;
const _: () = assert!(PALETTE_SIZE <= UNSET as usize);

/// Where a section's biomes are read from.
pub(super) struct Ground<'a> {
    pub world: &'a World,
    pub columns: &'a Columns<'a>,
    /// The section's index in its column.
    pub section: usize,
    pub tints: Option<&'static BiomeTints>,
}

impl Ground<'_> {
    /// The biome of a cell of a patch, `None` where no column is loaded.
    fn biome(&self, x: usize, layer: usize, z: usize) -> Option<BiomeId> {
        const PER_SECTION: usize = SECTION_SIZE / CELL;
        let [x, z] = [x, z].map(|v| v + PER_SECTION - CELL_BORDER);
        let column = self.columns[z / PER_SECTION * 3 + x / PER_SECTION]?;
        let biomes = column.biomes.get(self.section)?;
        Some(biomes.get(x % PER_SECTION, layer, z % PER_SECTION))
    }
}

/// What the blended colours of one layer are made from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Patch {
    /// The world position of the section's first column.
    origin: [i32; 2],
    blend: usize,
    /// The colour of each cell in reach of the blend, or `SWAMP`; the others are zero.
    cells: [[u32; CELLS]; CELLS],
}

impl Patch {
    /// Swamp grass differs from column to column.
    const SWAMP: u32 = u32::MAX;

    /// Each column's average over the square around it, in whole numbers.
    fn blended(&self) -> [u32; COLUMNS] {
        /// Three sums side by side in one number: the widest square adds up to less than 2^16.
        const FIELD: u32 = 20;
        const FIELD_MASK: u64 = (1 << FIELD) - 1;
        let spread = |rgb: u32| {
            let channel = |shift: u32| u64::from(rgb >> shift & 0xFF);
            (channel(16) << (2 * FIELD)) | (channel(8) << FIELD) | channel(0)
        };
        let width = 2 * self.blend + 1;
        let side = SECTION_SIZE + 2 * self.blend;
        let cell_of = |v: usize| (v + CELL_BORDER * CELL - self.blend) / CELL;

        // First along x, then along z; both sums take in one column and let go of another.
        let mut rows = [[0u64; SECTION_SIZE]; SAMPLE_SIDE];
        for (z, sums) in rows[..side].iter_mut().enumerate() {
            let cells = &self.cells[cell_of(z)];
            let mut row = [0u64; SAMPLE_SIDE];
            for (x, colour) in row[..side].iter_mut().enumerate() {
                let rgb = match cells[cell_of(x)] {
                    Self::SWAMP => {
                        let at = |axis: usize, v: usize| {
                            self.origin[axis] + v as i32 - self.blend as i32
                        };
                        pack_rgb(swamp_grass(at(0, x), at(1, z)))
                    }
                    rgb => rgb,
                };
                *colour = spread(rgb);
            }
            let mut sum: u64 = row[..width - 1].iter().sum();
            for (x, slot) in sums.iter_mut().enumerate() {
                sum += row[x + width - 1];
                *slot = sum;
                sum -= row[x];
            }
        }

        let count = (width * width) as u64;
        let average = |sum: u64| {
            pack_rgb([2, 1, 0].map(|i| ((sum >> (i * FIELD) & FIELD_MASK) / count) as u8))
        };
        let mut out = [0; COLUMNS];
        for x in 0..SECTION_SIZE {
            let mut sum: u64 = rows[..width - 1].iter().map(|row| row[x]).sum();
            for z in 0..SECTION_SIZE {
                sum += rows[z + width - 1][x];
                out[z * SECTION_SIZE + x] = average(sum);
                sum -= rows[z][x];
            }
        }
        out
    }
}

/// The colours of one source in the layer being meshed.
struct Blended {
    /// The layer of the section `slots` is for.
    layer: Option<usize>,
    /// The palette slot of each column, `UNSET` until a block asks for it.
    slots: [u8; COLUMNS],
    /// Kept from layer to layer and up the column: the biomes rarely change with the height.
    patch: Option<Patch>,
    colours: [u32; COLUMNS],
}

impl Blended {
    const EMPTY: Self = Self {
        layer: None,
        slots: [UNSET; COLUMNS],
        patch: None,
        colours: [0; COLUMNS],
    };
}

/// The palette of tint colours a section's vertices index and the biome colours that go into it.
/// Everything is allocated once and reused for every section.
pub(super) struct Tinter {
    palette: [u32; PALETTE_SIZE],
    len: usize,
    /// The last colour that no biome changes, and its slot: a birch forest asks for one again and
    /// again.
    fixed: (u32, u8),
    blend: usize,
    /// The world position of the section's first column.
    origin: [i32; 2],
    /// The section's biomes seen so far.
    visuals: Vec<(BiomeId, &'static BiomeVisual)>,
    blended: Box<[Blended; SOURCES]>,
}

impl Tinter {
    pub fn new() -> Self {
        Self {
            palette: [WHITE_TINT; PALETTE_SIZE],
            len: 1,
            fixed: (WHITE_TINT, 0),
            blend: usize::from(DEFAULT_BIOME_BLEND),
            origin: [0; 2],
            visuals: Vec::new(),
            blended: Box::new([Blended::EMPTY; SOURCES]),
        }
    }

    /// The square a colour is averaged over reaches this many columns to each side (0 to 7).
    pub fn set_blend(&mut self, radius: u8) {
        self.blend = usize::from(radius).min(MAX_BLEND);
    }

    pub fn palette(&self) -> [u32; PALETTE_SIZE] {
        self.palette
    }

    pub fn begin(&mut self, pos: SectionPos) {
        self.palette[..self.len].fill(WHITE_TINT);
        self.len = 1;
        self.fixed = (WHITE_TINT, 0);
        self.origin = [pos.x * 16, pos.z * 16];
        self.visuals.clear();
        for blended in self.blended.iter_mut() {
            blended.layer = None;
        }
    }

    fn intern(&mut self, rgb: u32) -> u8 {
        if let Some(i) = self.palette[..self.len].iter().position(|&c| c == rgb) {
            return i as u8;
        }
        if self.len < PALETTE_SIZE {
            self.palette[self.len] = rgb;
            self.len += 1;
            return (self.len - 1) as u8;
        }
        let distance = |c: u32| {
            (0..3)
                .map(|s| {
                    let d = ((c >> (s * 8)) & 0xFF) as i32 - ((rgb >> (s * 8)) & 0xFF) as i32;
                    d * d
                })
                .sum::<i32>()
        };
        // Slot 0 is the plain white of untinted faces: a tinted face that does not fit takes the
        // nearest real colour, never the white that would draw a grey leaf.
        let from = usize::from(rgb != WHITE_TINT && self.len > 1);
        (from..self.len)
            .min_by_key(|&i| distance(self.palette[i]))
            .unwrap_or(0) as u8
    }

    /// The palette index of the tint of `kind` for the block at section-local `x`, `y`, `z`.
    pub fn tint(&mut self, kind: TintKind, ground: &Ground<'_>, [x, y, z]: [usize; 3]) -> u8 {
        if kind == TintKind::None {
            return 0;
        }
        let Some((source, tints)) = source(kind).zip(ground.tints) else {
            let rgb = tint_rgb(kind);
            if self.fixed.0 != rgb {
                self.fixed = (rgb, self.intern(rgb));
            }
            return self.fixed.1;
        };
        let (index, layer) = (source as usize, y / CELL);
        if self.blended[index].layer != Some(layer) {
            self.enter_layer(ground, tints, source, layer);
        }
        let column = z * SECTION_SIZE + x;
        if self.blended[index].slots[column] == UNSET {
            let rgb = self.blended[index].colours[column];
            self.blended[index].slots[column] = self.intern(rgb);
        }
        self.blended[index].slots[column]
    }

    fn visual(
        &mut self,
        world: &World,
        tints: &'static BiomeTints,
        id: BiomeId,
    ) -> &'static BiomeVisual {
        if let Some((_, visual)) = self.visuals.iter().find(|(known, _)| *known == id) {
            return visual;
        }
        let visual = visual_of(world, tints, id);
        self.visuals.push((id, visual));
        visual
    }

    fn enter_layer(
        &mut self,
        ground: &Ground<'_>,
        tints: &'static BiomeTints,
        source: Source,
        layer: usize,
    ) {
        let reach = (CELL_BORDER * CELL - self.blend) / CELL
            ..=(CELL_BORDER * CELL + SECTION_SIZE - 1 + self.blend) / CELL;
        // Columns that are not loaded count as the biome in the middle of the section.
        let middle = ground.biome(MIDDLE, layer, MIDDLE).unwrap_or(0);
        let mut cells = [[0; CELLS]; CELLS];
        let mut last: Option<(BiomeId, u32)> = None;
        for z in reach.clone() {
            for x in reach.clone() {
                let id = ground.biome(x, layer, z).unwrap_or(middle);
                let colour = match last {
                    Some((known, colour)) if known == id => colour,
                    _ => {
                        let visual = self.visual(ground.world, tints, id);
                        if source == Source::Grass && visual.modifier == GrassModifier::Swamp {
                            Patch::SWAMP
                        } else {
                            pack_rgb(tints.colour(visual, source, 0, 0))
                        }
                    }
                };
                last = Some((id, colour));
                cells[z][x] = colour;
            }
        }

        let colour = cells[MIDDLE][MIDDLE];
        let one_colour = colour != Patch::SWAMP
            && cells[reach.clone()]
                .iter()
                .all(|row| row[reach.clone()].iter().all(|&cell| cell == colour));
        let slot = if one_colour {
            self.intern(colour)
        } else {
            UNSET
        };
        let patch = Patch {
            origin: self.origin,
            blend: self.blend,
            cells,
        };
        let blended = &mut self.blended[source as usize];
        if !one_colour && blended.patch != Some(patch) {
            blended.colours = patch.blended();
            blended.patch = Some(patch);
        }
        blended.slots.fill(slot);
        blended.layer = Some(layer);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use mako_protocol::v774::configuration::{Registry, RegistryEntry};
    use mako_world_v774::{BiomeSection, Column, Dimension, RegistryLookups};

    use super::super::surroundings::columns_around;
    use super::*;

    const POS: SectionPos = SectionPos { x: 0, y: -4, z: 0 };

    fn gradient_tints(biomes: HashMap<String, BiomeVisual>) -> &'static BiomeTints {
        let map: Vec<[u8; 3]> = (0..256 * 256)
            .map(|i| [(i % 256) as u8, (i / 256) as u8, 7])
            .collect();
        Box::leak(Box::new(BiomeTints::from_parts(
            [map.clone(), map.clone(), map],
            biomes,
        )))
    }

    fn column(biomes: BiomeSection) -> Column {
        Column {
            sections: Vec::new(),
            biomes: vec![biomes],
            sky_light: Vec::new(),
            block_light: Vec::new(),
            block_entities: Default::default(),
        }
    }

    fn plains() -> World {
        let mut world = World::new(Dimension::OVERWORLD);
        world.insert_column(0, 0, column(BiomeSection::Uniform(0)));
        world
    }

    #[test]
    fn a_full_palette_never_maps_a_tint_to_white() {
        let mut tinter = Tinter::new();
        for i in 0..PALETTE_SIZE as u32 - 1 {
            // Every colour is far from the pale one asked for below.
            tinter.intern(0x10_0000 + i);
        }
        assert_eq!(tinter.len, PALETTE_SIZE);
        let near_white = tinter.intern(0xF0_F0_F0);
        assert_ne!(near_white, 0);
        assert_eq!(tinter.intern(WHITE_TINT), 0);
        tinter.begin(POS);
        assert_eq!(tinter.palette(), [WHITE_TINT; PALETTE_SIZE]);
    }

    #[test]
    fn grass_takes_the_biome_colour_and_fixed_tints_ignore_it() {
        let world = plains();
        let columns = columns_around(&world, POS);
        let mut ground = Ground {
            world: &world,
            columns: &columns,
            section: 0,
            tints: Some(gradient_tints(HashMap::new())),
        };
        let mut tinter = Tinter::new();
        tinter.begin(POS);
        let grass = tinter.tint(TintKind::Grass, &ground, [3, 1, 4]);
        // Plains (no registry names here): the map at 0.8, 0.4: x = 50 (the float 0.8 is a hair above), y = 173.
        assert_eq!(tinter.palette[usize::from(grass)], 0x32_AD07);
        let birch = tinter.tint(TintKind::Birch, &ground, [3, 1, 4]);
        assert_eq!(tinter.palette[usize::from(birch)], BIRCH_TINT);
        assert_eq!(tinter.tint(TintKind::None, &ground, [0, 0, 0]), 0);
        // The same colour is one palette entry, and without colour maps the flat colour is used.
        assert_eq!(tinter.tint(TintKind::Grass, &ground, [9, 2, 9]), grass);
        // Nothing is known about places where no world is.
        for at in [[i32::MAX; 3], [i32::MIN; 3], [0, 5000, 0]] {
            let tints = ground.tints.unwrap();
            let grass = blended_at(&world, tints, Source::Grass, at, u8::MAX);
            assert_eq!(grass, 0x32_AD07);
        }
        ground.tints = None;
        let flat = tinter.tint(TintKind::Water, &ground, [0, 0, 0]);
        assert_eq!(tinter.palette[usize::from(flat)], WATER_TINT);
    }

    #[test]
    fn a_blend_of_zero_reads_one_column_and_seven_stays_inside_the_scratch() {
        let world = plains();
        let columns = columns_around(&world, POS);
        let ground = Ground {
            world: &world,
            columns: &columns,
            section: 0,
            tints: Some(gradient_tints(HashMap::new())),
        };
        for blend in [0, 7] {
            let mut tinter = Tinter::new();
            tinter.set_blend(blend);
            tinter.begin(POS);
            let grass = tinter.tint(TintKind::Grass, &ground, [0, 0, 0]);
            assert_eq!(tinter.palette[usize::from(grass)], 0x32_AD07);
        }
    }

    #[test]
    fn every_column_gets_the_average_of_the_square_around_it() {
        const NAMES: [&str; 4] = ["plains", "swamp", "dark_forest", "desert"];
        let visual = |temperature, modifier| BiomeVisual {
            temperature,
            modifier,
            ..BiomeVisual::plains()
        };
        let tints = gradient_tints(HashMap::from([
            ("swamp".to_string(), visual(0.8, GrassModifier::Swamp)),
            (
                "dark_forest".to_string(),
                visual(0.7, GrassModifier::DarkForest),
            ),
            ("desert".to_string(), visual(0.1, GrassModifier::None)),
        ]));
        let mut world = World::new(Dimension::OVERWORLD);
        world.registries = RegistryLookups::from_registries(
            &[Registry {
                id: BIOME_REGISTRY_NAME.to_string(),
                entries: NAMES
                    .map(|name| RegistryEntry {
                        id: format!("minecraft:{name}"),
                        data: None,
                    })
                    .to_vec(),
            }],
            &[],
        )
        .unwrap();
        let pos = SectionPos { x: -3, y: -4, z: 5 };
        for i in 0..8usize {
            let (x, z) = (pos.x + (i % 3) as i32 - 1, pos.z + (i / 3) as i32 - 1);
            // Runs of cells with one biome, cut off differently in every column.
            let biomes = std::array::from_fn(|cell| ((cell * 5 + i * 3) / 7 % NAMES.len()) as u32);
            world.insert_column(x, z, column(BiomeSection::Direct(Box::new(biomes))));
        }
        let columns = columns_around(&world, pos);
        let ground = Ground {
            world: &world,
            columns: &columns,
            section: 0,
            tints: Some(tints),
        };
        let kinds = [
            (TintKind::Grass, Source::Grass),
            (TintKind::Foliage, Source::Foliage),
        ];
        let mut tinter = Tinter::new();
        for blend in [0u8, 2, 7] {
            tinter.set_blend(blend);
            let radius = i32::from(blend);
            for (kind, source) in kinds {
                for (y, column) in (0..SECTION_SIZE)
                    .step_by(CELL)
                    .flat_map(|y| (0..COLUMNS).map(move |column| (y, column)))
                {
                    let (x, z) = (column % SECTION_SIZE, column / SECTION_SIZE);
                    let by = pos.y * 16 + y as i32;
                    let middle = world.biome(pos.x * 16 + 8, by, pos.z * 16 + 8).unwrap();
                    let mut sum = [0u32; 3];
                    for wz in -radius..=radius {
                        for wx in -radius..=radius {
                            let wx = pos.x * 16 + x as i32 + wx;
                            let wz = pos.z * 16 + z as i32 + wz;
                            let id = world.biome(wx, by, wz).unwrap_or(middle);
                            let visual = tints.visual(NAMES[id as usize]);
                            for (sum, channel) in
                                sum.iter_mut().zip(tints.colour(visual, source, wx, wz))
                            {
                                *sum += u32::from(channel);
                            }
                        }
                    }
                    let count = ((2 * radius + 1) * (2 * radius + 1)) as u32;
                    let expected = pack_rgb(sum.map(|sum| (sum / count) as u8));
                    // A palette of its own for each block, so that it never fills up.
                    tinter.begin(pos);
                    let slot = tinter.tint(kind, &ground, [x, y, z]);
                    assert_eq!(
                        tinter.palette[usize::from(slot)],
                        expected,
                        "{kind:?} blend {blend} at {x} {y} {z}"
                    );
                    assert_eq!(tinter.tint(kind, &ground, [x, y, z]), slot);
                    // The pieces of a block have the colour of its faces.
                    let at = [pos.x * 16 + x as i32, by, pos.z * 16 + z as i32];
                    assert_eq!(blended_at(&world, tints, source, at, blend), expected);
                }
            }
        }
    }
}
