//! The stage `features` of a vanilla world: what stands in and on the finished ground.

use mako_protocol::v774::chunk::SECTION_BLOCKS;
use mako_world_v774::{AIR, BlockRegistry, BlockState, Section};

use super::terrain_vanilla::VanillaFiles;
use super::worldgen::decorate::Decorator;
use super::worldgen::decorate::blocks::{Blocks, State};
use super::worldgen::decorate::data::{FeatureData, biome_order};
use super::worldgen::decorate::finish::{Chunk, Finisher};
use super::worldgen::decorate::level::RegionChunk;
use super::worldgen::{BiomeSource, ShapeGenerator, zoom_seed};

pub(super) struct Features {
    finisher: Finisher,
    /// The four kinds of blocks of the shape, as the features know them.
    ground: [State; 4],
    /// The game's number for each block state of the features.
    states: Vec<BlockState>,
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

impl Features {
    pub(super) fn load(
        files: &VanillaFiles,
        biome_report: &str,
        registry: &BlockRegistry,
        seed: i64,
        (shape, biomes): (&ShapeGenerator, &BiomeSource),
    ) -> Result<Self, String> {
        let data = FeatureData::from_jar(&files.jar)?;
        let mut blocks = Blocks::new(data.block_tags.clone());
        let ground = [
            Blocks::AIR,
            blocks.intern(&shape.default_block),
            blocks.intern(&shape.default_fluid),
            blocks.intern("minecraft:lava[level=0]"),
        ];
        let order = biome_order(biome_report)?;
        let decorator = Decorator::new(&data, &mut blocks, seed, &order, biomes.names())?;
        let states = blocks
            .texts()
            .map(|text| state(registry, text))
            .collect::<Result<_, _>>()?;
        let bounds = (shape.min_y, shape.height);
        Ok(Self {
            finisher: Finisher::new(decorator, blocks, bounds, zoom_seed(seed)),
            ground,
            states,
        })
    }

    fn blocks(&self, shape: &ShapeGenerator, biomes: &BiomeSource, at: Chunk) -> Vec<State> {
        let bare = |(cx, cz): Chunk| {
            let mut blocks = vec![0; shape.column_len()];
            shape.generate(cx, cz, &mut shape.new_eval(), &mut blocks);
            let states = blocks
                .iter()
                .map(|&class| self.ground[usize::from(class & 3)]);
            let mut cells = vec![0; biomes.sections() * 64];
            biomes.fill_chunk(&mut biomes.new_eval(), cx, cz, &mut cells);
            RegionChunk {
                states: states.collect(),
                biomes: cells,
            }
        };
        self.finisher.finish(&bare, at)
    }

    pub(super) fn sections(
        &self,
        shape: &ShapeGenerator,
        biomes: &BiomeSource,
        at: Chunk,
    ) -> Vec<Section> {
        let mut cells = Box::new([AIR; SECTION_BLOCKS]);
        let blocks = self.blocks(shape, biomes, at);
        let (sections, _) = blocks.as_chunks::<SECTION_BLOCKS>();
        sections
            .iter()
            .map(|section| {
                for (cell, &state) in cells.iter_mut().zip(section) {
                    *cell = self.states.get(usize::from(state)).copied().unwrap_or(AIR);
                }
                Section::from_states(&cells)
            })
            .collect()
    }

    /// Whether the middle of the chunk still has ground at this height and room above it.
    pub(super) fn stands(
        &self,
        shape: &ShapeGenerator,
        biomes: &BiomeSource,
        at: Chunk,
        top: usize,
    ) -> bool {
        let states = self.blocks(shape, biomes, at);
        let middle = |height: usize| states.get((height * 16 + 8) * 16 + 8);
        let blocks = self.finisher.blocks();
        middle(top).is_some_and(|&state| blocks.info(state).ground)
            && [top + 1, top + 2]
                .iter()
                .all(|&height| middle(height).is_none_or(|&state| blocks.is_air(state)))
    }

    pub(super) fn forget_far(&self, near: &dyn Fn(Chunk) -> bool) {
        self.finisher.forget_far(near);
    }
}
