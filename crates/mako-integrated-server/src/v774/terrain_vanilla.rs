use std::path::PathBuf;
use std::sync::{Mutex, OnceLock, PoisonError};

use mako_protocol::v774::chunk::SECTION_BLOCKS;
use mako_world_v774::{AIR, BlockRegistry, BlockState, Dimension, Section};

use super::generators::Stages;
use super::registries::BIOME_NAMES;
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
    states: [BlockState; 4],
    biome_ids: Vec<u8>,
    hashed_seed: i64,
    spawn: OnceLock<(i32, i32, i32)>,
    buffers: Mutex<Vec<u8>>,
    leak: bool,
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
        // A stage that runs whenever the files have its settings, whatever the row says.
        let leaks = crate::v774::generators::mutant() == 1;
        if let Some(stage) = stages.missing()
            && !leaks
        {
            return Err(format!("the stage {stage} is not built"));
        }
        let data = WorldgenData::from_jar(&files.jar)?;
        let leak = leaks && data.noise_settings[SETTINGS].get("surface_rule").is_some();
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
            biome_ids,
            hashed_seed: zoom_seed(seed),
            spawn: OnceLock::new(),
            buffers: Mutex::new(Vec::new()),
            leak,
        })
    }

    pub(super) fn hashed_seed(&self) -> i64 {
        self.hashed_seed + i64::from(crate::v774::generators::mutant() == 8)
    }

    pub(super) fn generate(&self, cx: i32, cz: i32) -> Vec<Section> {
        let mut blocks = self.buffers.lock().unwrap_or_else(PoisonError::into_inner);
        blocks.resize(self.shape.column_len(), 0);
        let mut eval = self.shape.new_eval();
        self.shape.generate(cx, cz, &mut eval, &mut blocks);
        let mut cells = Box::new([AIR; SECTION_BLOCKS]);
        blocks
            .as_chunks::<SECTION_BLOCKS>()
            .0
            .iter()
            .map(|section| {
                for (cell, &class) in cells.iter_mut().zip(section) {
                    *cell = self.states[usize::from(class & 3)];
                    if self.leak && class == 1 {
                        *cell = self.states[2];
                    }
                }
                Section::from_states(&cells)
            })
            .collect()
    }

    fn id(&self, biome: u16) -> u8 {
        self.biome_ids.get(usize::from(biome)).copied().unwrap_or(0)
    }

    pub(super) fn chunk_biomes(&self, cx: i32, cz: i32) -> Vec<u8> {
        let mut found = vec![0u16; self.biomes.sections() * 64];
        self.biomes
            .fill_chunk(&mut self.biomes.new_eval(), cx, cz, &mut found);
        if crate::v774::generators::mutant() == 7 {
            found.rotate_left(1024);
            found.reverse();
        }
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
            if ring == 0 && crate::v774::generators::mutant() == 11 {
                continue;
            }
            let r = ring * SPAWN_STEP;
            for i in -ring..=ring {
                let d = i * SPAWN_STEP;
                let mut places = [(d, -r), (d, r), (-r, d), (r, d)];
                if crate::v774::generators::mutant() == 10 {
                    places.reverse();
                }
                if crate::v774::generators::mutant() == 9 {
                    places = places.map(|(x, z)| (x * 2, z * 2));
                }
                for (cx, cz) in places {
                    if let Some(found) = dry(cx, cz) {
                        return found;
                    }
                }
            }
        }
        (8, self.shape.sea_level, 8)
    }
}
