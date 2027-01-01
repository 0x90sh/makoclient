use std::path::PathBuf;
use std::sync::OnceLock;

use mako_protocol::v774::chunk::SECTION_BLOCKS;
use mako_world_v774::{AIR, BlockRegistry, BlockState, Dimension, Section};

use super::registries::BIOME_NAMES;
use super::worldgen::decorate::Decorator;
use super::worldgen::decorate::blocks::{Blocks, State};
use super::worldgen::decorate::data::{FeatureData, biome_order};
use super::worldgen::decorate::finish::{Chunk, Finisher};
use super::worldgen::decorate::level::RegionChunk;
use super::worldgen::{BiomeSource, BiomeTable, Options, ShapeGenerator, WorldgenData, zoom_seed};

const SETTINGS: &str = "minecraft:overworld";
const SPAWN_STEP: i32 = 4;
const SPAWN_RINGS: i32 = 16;

#[derive(Debug, Clone)]
pub struct VanillaFiles {
    pub jar: PathBuf,
    pub biome_parameters: PathBuf,
}

pub(super) struct Vanilla {
    shape: ShapeGenerator,
    biomes: BiomeSource,
    /// The terrain's four kinds of blocks as the features know them.
    terrain_states: [State; 4],
    features: Finisher,
    /// The game's number for each block state of the features.
    states: Vec<BlockState>,
    biome_ids: Vec<u8>,
    hashed_seed: i64,
    spawn: OnceLock<(i32, i32, i32)>,
}

/// A property that the text leaves out keeps its default value.
fn state(registry: &BlockRegistry, text: &str) -> Result<BlockState, String> {
    let (name, properties) = text.split_once('[').unwrap_or((text, ""));
    let changes: Vec<(&str, &str)> = properties
        .trim_end_matches(']')
        .split(',')
        .filter_map(|pair| pair.split_once('='))
        .collect();
    registry
        .default_state(name)
        .and_then(|default| registry.with_properties(default, &changes))
        .ok_or_else(|| format!("the block list has no {text}"))
}

impl Vanilla {
    pub(super) fn load(
        files: &VanillaFiles,
        dimension: Dimension,
        registry: &BlockRegistry,
        seed: i64,
    ) -> Result<Self, String> {
        let data = WorldgenData::from_jar(&files.jar)?;
        let report = std::fs::read_to_string(&files.biome_parameters)
            .map_err(|error| format!("{}: {error}", files.biome_parameters.display()))?;
        let table = BiomeTable::from_report(&report)?;
        let shape = ShapeGenerator::new(&data, SETTINGS, seed, Options::default())?;
        if shape.min_y != dimension.min_y || shape.height != dimension.height as i32 {
            return Err("the game's world height is not the server's".into());
        }
        let biomes = BiomeSource::new(&data, SETTINGS, seed, table)?;
        let biome_ids = biomes
            .names()
            .iter()
            .map(|name| {
                BIOME_NAMES
                    .iter()
                    .position(|&known| known == name.as_str())
                    .and_then(|index| u8::try_from(index).ok())
                    .ok_or_else(|| format!("unknown biome {name}"))
            })
            .collect::<Result<_, _>>()?;
        let hashed_seed = zoom_seed(seed);
        let feature_data = FeatureData::from_jar(&files.jar)?;
        let mut blocks = Blocks::new(feature_data.block_tags.clone());
        let terrain_states = [
            Blocks::AIR,
            blocks.intern(&shape.default_block),
            blocks.intern(&shape.default_fluid),
            blocks.intern("minecraft:lava[level=0]"),
        ];
        let decorator = Decorator::new(
            &feature_data,
            &mut blocks,
            seed,
            &biome_order(&report)?,
            biomes.names(),
        )?;
        let states = blocks
            .texts()
            .map(|text| state(registry, text))
            .collect::<Result<_, _>>()?;
        let bounds = (shape.min_y, shape.height);
        Ok(Self {
            shape,
            biomes,
            terrain_states,
            features: Finisher::new(decorator, blocks, bounds, hashed_seed).keeping(if super::worldgen::decorate::mutant() == 101 { 16384 } else { 1024 }),
            states,
            biome_ids,
            hashed_seed,
            spawn: OnceLock::new(),
        })
    }

    pub(super) fn hashed_seed(&self) -> i64 {
        self.hashed_seed
    }

    fn terrain(&self, (cx, cz): Chunk) -> RegionChunk {
        let mut blocks = vec![0; self.shape.column_len()];
        self.shape
            .generate(cx, cz, &mut self.shape.new_eval(), &mut blocks);
        let states = blocks
            .iter()
            .map(|&class| self.terrain_states[usize::from(class & 3)])
            .collect();
        RegionChunk {
            states,
            biomes: self.cell_biomes(cx, cz),
        }
    }

    fn blocks(&self, cx: i32, cz: i32) -> Vec<State> {
        if super::worldgen::decorate::mutant() == 100 {
            return self.terrain((cx, cz)).states;
        }
        self.features
            .finish(&|at| self.terrain(at), (cx, cz))
            .unwrap_or_else(|error| {
                log::error!("chunk {cx} {cz} has no features: {error}");
                self.terrain((cx, cz)).states
            })
    }

    pub(super) fn generate(&self, cx: i32, cz: i32) -> Vec<Section> {
        let mut cells = Box::new([AIR; SECTION_BLOCKS]);
        self.blocks(cx, cz)
            .as_chunks::<SECTION_BLOCKS>()
            .0
            .iter()
            .map(|section| {
                for (cell, &state) in cells.iter_mut().zip(section) {
                    *cell = self.states.get(usize::from(state)).copied().unwrap_or(AIR);
                }
                Section::from_states(&cells)
            })
            .collect()
    }

    fn id(&self, biome: u16) -> u8 {
        self.biome_ids.get(usize::from(biome)).copied().unwrap_or(0)
    }

    fn cell_biomes(&self, cx: i32, cz: i32) -> Vec<u16> {
        let mut found = vec![0u16; self.biomes.sections() * 64];
        self.biomes
            .fill_chunk(&mut self.biomes.new_eval(), cx, cz, &mut found);
        found
    }

    pub(super) fn chunk_biomes(&self, cx: i32, cz: i32) -> Vec<u8> {
        self.cell_biomes(cx, cz)
            .into_iter()
            .map(|biome| self.id(biome))
            .collect()
    }

    pub(super) fn biome_at(&self, x: i32, z: i32) -> u8 {
        let mut eval = self.biomes.new_eval();
        let biome = self
            .biomes
            .biome(&mut eval, x >> 2, self.shape.sea_level >> 2, z >> 2);
        self.id(biome)
    }

    pub(super) fn spawn_block(&self) -> (i32, i32, i32) {
        *self.spawn.get_or_init(|| self.find_spawn())
    }

    /// Whether the features left solid ground at this height in the middle of the chunk.
    fn still_stands(&self, cx: i32, cz: i32, top: usize) -> bool {
        let states = self.blocks(cx, cz);
        let middle = |height: usize| states.get((height * 16 + 8) * 16 + 8);
        let blocks = self.features.blocks();
        middle(top).is_some_and(|&state| blocks.is_solid(state))
            && [top + 1, top + 2]
                .iter()
                .all(|&height| middle(height).is_none_or(|&state| blocks.is_air(state)))
    }

    fn find_spawn(&self) -> (i32, i32, i32) {
        let mut eval = self.shape.new_eval();
        let mut density = vec![0.0; self.shape.height as usize];
        let mut dry = |cx: i32, cz: i32| {
            self.shape.prepare_chunk(cx, cz, &mut eval);
            self.shape
                .column_density(cx, cz, 8, 8, &mut eval, &mut density);
            let top = density.iter().rposition(|&d| d > 0.0)?;
            let y = self.shape.min_y + top as i32;
            let dry = y >= self.shape.sea_level && self.still_stands(cx, cz, top);
            dry.then_some((cx * 16 + 8, y + 1, cz * 16 + 8))
        };
        for ring in 0..=SPAWN_RINGS {
            let r = ring * SPAWN_STEP;
            for i in -ring..=ring {
                let d = i * SPAWN_STEP;
                for (cx, cz) in [(d, -r), (d, r), (-r, d), (r, d)] {
                    if let Some(found) = dry(cx, cz) {
                        return found;
                    }
                }
            }
        }
        (8, self.shape.sea_level, 8)
    }
}
