use std::path::PathBuf;
use std::sync::{Mutex, OnceLock, PoisonError};

use mako_protocol::v774::chunk::SECTION_BLOCKS;
use mako_world_v774::{AIR, BlockRegistry, BlockState, Dimension, Section};

use super::generators::Stages;
use super::registries::BIOME_NAMES;
use super::worldgen::{
    BiomeSource, BiomeTable, Options, ShapeGenerator, Surface, WorldgenData, zoom_seed,
};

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
    states: [BlockState; 4],
    surface: Option<SurfaceStage>,
    biome_ids: Vec<u8>,
    hashed_seed: i64,
    spawn: OnceLock<(i32, i32, i32)>,
    buffers: Mutex<Buffers>,
}

struct SurfaceStage {
    rules: Surface,
    /// The game's blocks for the numbers that `rules` writes.
    states: Vec<BlockState>,
}

#[derive(Default)]
struct Buffers {
    shape: Vec<u8>,
    blocks: Vec<u16>,
}

fn sections<T: Copy>(column: &[T], state: impl Fn(T) -> BlockState) -> Vec<Section> {
    let mut cells = Box::new([AIR; SECTION_BLOCKS]);
    column
        .as_chunks::<SECTION_BLOCKS>()
        .0
        .iter()
        .map(|section| {
            for (cell, &block) in cells.iter_mut().zip(section) {
                *cell = state(block);
            }
            Section::from_states(&cells)
        })
        .collect()
}

fn state(registry: &BlockRegistry, name: &str) -> Result<BlockState, String> {
    registry
        .state_by_name(name)
        .or_else(|| registry.default_state(name))
        .ok_or_else(|| format!("the block list has no {name}"))
}

impl Vanilla {
    pub(super) fn load(
        files: &VanillaFiles,
        dimension: Dimension,
        registry: &BlockRegistry,
        seed: i64,
        stages: Stages,
    ) -> Result<Self, String> {
        if let Some(stage) = stages.missing() {
            return Err(format!("the stage {stage} is not built"));
        }
        let data = WorldgenData::from_jar(&files.jar)?;
        let report = std::fs::read_to_string(&files.biome_parameters)
            .map_err(|error| format!("{}: {error}", files.biome_parameters.display()))?;
        let table = BiomeTable::from_report(&report)?;
        let shape = ShapeGenerator::new(&data, SETTINGS, seed, Options::default())?;
        if shape.min_y != dimension.min_y || shape.height != dimension.height as i32 {
            return Err("the game's world height is not the server's".into());
        }
        let surface = match stages.surface {
            0 => None,
            1 => {
                let rules = Surface::new(&data, SETTINGS, seed, table.clone())?;
                let states = rules.states().iter().map(|name| state(registry, name));
                let states = states.collect::<Result<_, _>>()?;
                Some(SurfaceStage { rules, states })
            }
            version => return Err(format!("the stage surface has no version {version}")),
        };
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
        let states = [
            AIR,
            state(registry, &shape.default_block)?,
            state(registry, &shape.default_fluid)?,
            state(registry, "minecraft:lava[level=0]")?,
        ];
        Ok(Self {
            shape,
            biomes,
            states,
            surface,
            biome_ids,
            hashed_seed: zoom_seed(seed),
            spawn: OnceLock::new(),
            buffers: Mutex::default(),
        })
    }

    pub(super) fn hashed_seed(&self) -> i64 {
        self.hashed_seed
    }

    pub(super) fn generate(&self, cx: i32, cz: i32) -> Vec<Section> {
        let mut buffers = self.buffers.lock().unwrap_or_else(PoisonError::into_inner);
        let Buffers { shape, blocks } = &mut *buffers;
        shape.resize(self.shape.column_len(), 0);
        let mut eval = self.shape.new_eval();
        self.shape.generate(cx, cz, &mut eval, shape);
        let Some(SurfaceStage { rules, states }) = &self.surface else {
            return sections(shape, |class| self.states[usize::from(class & 3)]);
        };
        blocks.resize(shape.len(), 0);
        rules.apply(&mut rules.new_eval(), cx, cz, shape, blocks);
        sections(blocks, |block| states[usize::from(block)])
    }

    fn id(&self, biome: u16) -> u8 {
        self.biome_ids.get(usize::from(biome)).copied().unwrap_or(0)
    }

    pub(super) fn chunk_biomes(&self, cx: i32, cz: i32) -> Vec<u8> {
        let mut found = vec![0u16; self.biomes.sections() * 64];
        self.biomes
            .fill_chunk(&mut self.biomes.new_eval(), cx, cz, &mut found);
        found.into_iter().map(|biome| self.id(biome)).collect()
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

    fn find_spawn(&self) -> (i32, i32, i32) {
        let mut eval = self.shape.new_eval();
        let mut density = vec![0.0; self.shape.height as usize];
        let mut dry = |cx: i32, cz: i32| {
            self.shape.prepare_chunk(cx, cz, &mut eval);
            self.shape
                .column_density(cx, cz, 8, 8, &mut eval, &mut density);
            let top = density.iter().rposition(|&d| d > 0.0)?;
            let y = self.shape.min_y + top as i32;
            (y >= self.shape.sea_level).then_some((cx * 16 + 8, y + 1, cz * 16 + 8))
        };
        for ring in 0..=SPAWN_RINGS {
            let r = ring * SPAWN_STEP;
            for i in -ring..=ring {
                let d = i * SPAWN_STEP;
                for (cx, cz) in [(d, -r), (d, r), (-r, d), (r, d)] {
                    if let Some(found) = dry(cx, cz) {
                        return self.above_pillar(found);
                    }
                }
            }
        }
        (8, self.shape.sea_level, 8)
    }

    /// The surface stage builds pillars that the shape does not know.
    fn above_pillar(&self, (x, mut y, z): (i32, i32, i32)) -> (i32, i32, i32) {
        if self.surface.is_some() {
            let column = self.generate(x >> 4, z >> 4);
            let solid = |y: i32| {
                let at = (y - self.shape.min_y) as usize;
                let section = column.get(at >> 4);
                section.is_some_and(|s| s.get((x & 15) as usize, at & 15, (z & 15) as usize) != AIR)
            };
            while solid(y) {
                y += 1;
            }
        }
        (x, y, z)
    }
}
