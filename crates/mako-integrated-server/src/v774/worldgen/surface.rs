use std::collections::HashMap;

use serde_json::Value;

use super::badlands::{self, BANDS, Band, Pillars};
use super::biome::BiomeTable;
use super::chunk::{AIR, FLUID, LAVA, SOLID, state_string};
use super::climate::{BiomeEval, BiomeSource};
use super::data::{WorldgenData, full_id};
use super::density::{Eval, Mode, NodeId, Options, Program};
use super::noise::NormalNoise;
use super::rng::{Positional, Xoroshiro};
use super::zoom::{zoom, zoom_seed};

const STATE_AIR: u16 = 0;
const STATE_BLOCK: u16 = 1;
const STATE_FLUID: u16 = 2;
const STATE_LAVA: u16 = 3;
const UNKNOWN_BIOME: u16 = u16::MAX;

/// The preliminary surface is known at every 16th block (rounded down) and straight between them;
/// surface blocks start this far below it, minus the surface depth. Probes `SP_LEVEL_100`,
/// `_FRACTION`, `_NEGATIVE` and `_WAVES`; `SP_LEVEL_VANILLA` has no wrong column.
const PRELIMINARY_CELL: i32 = 16;
const PRELIMINARY_MARGIN: i32 = 8;
/// Height difference of the two neighbours that makes a column steep (probe `SP_STEEP`).
const STEEP: i32 = 4;
const ERODED_BADLANDS: &str = "minecraft:eroded_badlands";
/// Larger numbers in the rules are refused, so that sums of them stay far inside an `i32`.
const LARGEST: i32 = 1_000_000;
/// The largest world height (Minecraft Wiki "Noise settings").
const MAX_HEIGHT: i32 = 4064;

enum Rule {
    Block(u16),
    Bands,
    Sequence(Vec<Rule>),
    Condition(Condition, Box<Rule>),
}

enum Condition {
    Biome(Vec<bool>),
    NoiseThreshold {
        noise: usize,
        min: f64,
        max: f64,
        is_3d: bool,
    },
    VerticalGradient {
        lo: u64,
        hi: u64,
        true_at_and_below: i32,
        false_at_and_above: i32,
    },
    YAbove {
        anchor: i32,
        multiplier: i32,
        add_stone_depth: bool,
    },
    Water {
        offset: i32,
        multiplier: i32,
        add_stone_depth: bool,
    },
    StoneDepth {
        offset: i32,
        add_surface_depth: bool,
        secondary_range: i32,
        ceiling: bool,
    },
    Not(Box<Condition>),
    Steep,
    Hole,
    Temperature,
    AbovePreliminarySurface,
}

struct Builder<'a> {
    data: &'a WorldgenData,
    biome_names: &'a [String],
    positional: Positional,
    seed: i64,
    min_y: i32,
    height: i32,
    states: Vec<String>,
    noises: Vec<NormalNoise>,
    noise_ids: HashMap<String, usize>,
}

fn int(v: &Value, key: &str) -> Result<i32, String> {
    v.get(key)
        .and_then(Value::as_i64)
        .and_then(|n| i32::try_from(n).ok())
        .filter(|n| (-LARGEST..=LARGEST).contains(n))
        .ok_or_else(|| format!("surface rule: {key} is missing or no usable number"))
}

fn flag(v: &Value, key: &str) -> bool {
    v.get(key).and_then(Value::as_bool).unwrap_or(false)
}

fn field<'a>(v: &'a Value, key: &str) -> Result<&'a Value, String> {
    v.get(key)
        .ok_or_else(|| format!("surface rule: missing {key}"))
}

fn text<'a>(v: &'a Value, key: &str) -> Result<&'a str, String> {
    field(v, key)?
        .as_str()
        .ok_or_else(|| format!("surface rule: {key} is not a text"))
}

fn kind(v: &Value) -> Result<&str, String> {
    let kind = text(v, "type")?;
    Ok(kind.strip_prefix("minecraft:").unwrap_or(kind))
}

impl Builder<'_> {
    fn state(&mut self, state: String) -> u16 {
        let i = self
            .states
            .iter()
            .position(|s| *s == state)
            .unwrap_or_else(|| {
                self.states.push(state);
                self.states.len() - 1
            });
        i as u16
    }

    fn noise(&mut self, id: &str) -> Result<usize, String> {
        let id = full_id(id);
        if let Some(&n) = self.noise_ids.get(&id) {
            return Ok(n);
        }
        let noise = self.new_noise(&id)?;
        self.noises.push(noise);
        self.noise_ids.insert(id, self.noises.len() - 1);
        Ok(self.noises.len() - 1)
    }

    fn new_noise(&self, id: &str) -> Result<NormalNoise, String> {
        let json = self
            .data
            .noises
            .get(id)
            .ok_or_else(|| format!("unknown noise {id}"))?;
        let first = int(json, "firstOctave")?;
        let amplitudes: Vec<f64> = field(json, "amplitudes")?
            .as_array()
            .ok_or_else(|| format!("{id}: amplitudes is not a list"))?
            .iter()
            .filter_map(Value::as_f64)
            .collect();
        let mut random = self.positional.from_hash_of(id);
        Ok(NormalNoise::new(&mut random, first, &amplitudes))
    }

    fn anchor(&self, v: &Value) -> Result<i32, String> {
        if v.get("absolute").is_some() {
            int(v, "absolute")
        } else if v.get("above_bottom").is_some() {
            Ok(self.min_y + int(v, "above_bottom")?)
        } else {
            Ok(self.min_y + self.height - 1 - int(v, "below_top")?)
        }
    }

    fn rule(&mut self, v: &Value) -> Result<Rule, String> {
        Ok(match kind(v)? {
            "block" => {
                let state = state_string(Some(field(v, "result_state")?));
                Rule::Block(self.state(state))
            }
            "bandlands" => Rule::Bands,
            "sequence" => Rule::Sequence(
                field(v, "sequence")?
                    .as_array()
                    .ok_or("surface rule: sequence is not a list")?
                    .iter()
                    .map(|r| self.rule(r))
                    .collect::<Result<_, _>>()?,
            ),
            "condition" => Rule::Condition(
                self.condition(field(v, "if_true")?)?,
                Box::new(self.rule(field(v, "then_run")?)?),
            ),
            other => return Err(format!("unknown surface rule {other}")),
        })
    }

    fn condition(&mut self, v: &Value) -> Result<Condition, String> {
        Ok(match kind(v)? {
            "biome" => {
                let list = field(v, "biome_is")?;
                let wanted: Vec<String> = match list.as_array() {
                    Some(a) => a.iter().filter_map(Value::as_str).map(full_id).collect(),
                    None => list.as_str().map(full_id).into_iter().collect(),
                };
                Condition::Biome(
                    self.biome_names
                        .iter()
                        .map(|n| wanted.contains(n))
                        .collect(),
                )
            }
            "noise_threshold" => Condition::NoiseThreshold {
                noise: self.noise(text(v, "noise")?)?,
                min: field(v, "min_threshold")?
                    .as_f64()
                    .ok_or("surface rule: min_threshold")?,
                max: field(v, "max_threshold")?
                    .as_f64()
                    .ok_or("surface rule: max_threshold")?,
                is_3d: flag(v, "is_3d"),
            },
            "vertical_gradient" => {
                let name = full_id(text(v, "random_name")?);
                let mut named = Positional::from_world_seed(self.seed).from_hash_of(&name);
                Condition::VerticalGradient {
                    lo: named.next_long(),
                    hi: named.next_long(),
                    true_at_and_below: self.anchor(field(v, "true_at_and_below")?)?,
                    false_at_and_above: self.anchor(field(v, "false_at_and_above")?)?,
                }
            }
            "y_above" => Condition::YAbove {
                anchor: self.anchor(field(v, "anchor")?)?,
                multiplier: int(v, "surface_depth_multiplier")?,
                add_stone_depth: flag(v, "add_stone_depth"),
            },
            "water" => Condition::Water {
                offset: int(v, "offset")?,
                multiplier: int(v, "surface_depth_multiplier")?,
                add_stone_depth: flag(v, "add_stone_depth"),
            },
            "stone_depth" => Condition::StoneDepth {
                offset: int(v, "offset")?,
                add_surface_depth: flag(v, "add_surface_depth"),
                secondary_range: int(v, "secondary_depth_range")?,
                ceiling: text(v, "surface_type")? == "ceiling",
            },
            "not" => Condition::Not(Box::new(self.condition(field(v, "invert")?)?)),
            "steep" => Condition::Steep,
            "hole" => Condition::Hole,
            "temperature" => Condition::Temperature,
            "above_preliminary_surface" => Condition::AbovePreliminarySurface,
            other => return Err(format!("unknown surface condition {other}")),
        })
    }
}

fn position_hash(x: i32, y: i32, z: i32) -> i64 {
    let h = i64::from(x.wrapping_mul(3_129_871))
        ^ i64::from(z).wrapping_mul(116_129_781)
        ^ i64::from(y);
    h.wrapping_mul(h)
        .wrapping_mul(42_317_861)
        .wrapping_add(h.wrapping_mul(11))
        >> 16
}

fn random_at(lo: u64, hi: u64, x: i32, y: i32, z: i32) -> Xoroshiro {
    Xoroshiro::from_parts(position_hash(x, y, z) as u64 ^ lo, hi)
}

struct Column {
    x: i32,
    z: i32,
    surface_depth: i32,
    secondary: f64,
    preliminary: i32,
    steep: bool,
}

struct Block {
    y: i32,
    stone_above: i32,
    stone_below: i32,
    water_height: Option<i32>,
}

pub struct SurfaceEval {
    density: Eval,
    biome: BiomeEval,
    quarts: Vec<u16>,
    own: Vec<u16>,
    /// Chunks around this one that were needed whole, and their biomes one after the other.
    neighbours: Vec<(i32, i32)>,
    neighbour_cells: Vec<u16>,
    levels: HashMap<(i32, i32), i32>,
    /// Of the block being placed, once a condition has asked for it.
    block_biome: Option<usize>,
    /// Of the column being placed, once a block has asked for it.
    band_shift: Option<i32>,
}

pub struct Surface {
    root: Rule,
    states: Vec<String>,
    noises: Vec<NormalNoise>,
    surface_noise: usize,
    secondary_noise: usize,
    biomes: BiomeSource,
    temperatures: Vec<f32>,
    program: Program,
    preliminary: NodeId,
    random: (u64, u64),
    zoom_seed: i64,
    min_y: i32,
    height: i32,
    bands: [u16; BANDS],
    band_offset: usize,
    pillars: Pillars,
    eroded: Option<u16>,
}

impl Surface {
    pub fn new(
        data: &WorldgenData,
        settings: &str,
        seed: i64,
        table: BiomeTable,
    ) -> Result<Self, String> {
        let settings_id = full_id(settings);
        let s = data
            .noise_settings
            .get(&settings_id)
            .ok_or_else(|| format!("no noise settings {settings_id}"))?;
        let noise = field(s, "noise")?;
        let min_y = int(noise, "min_y")?;
        let height = int(noise, "height")?;
        if !(16..=MAX_HEIGHT).contains(&height) || height % 16 != 0 || min_y % 16 != 0 {
            return Err(format!(
                "no world can have min_y {min_y} and height {height}"
            ));
        }
        let biomes = BiomeSource::new(data, settings, seed, table)?;
        let level = field(field(s, "noise_router")?, "preliminary_surface_level")?;
        let (program, roots) = Program::compile(data, seed, Options::default(), &[level])?;
        let temperatures: Vec<f32> = biomes
            .names()
            .iter()
            .map(|n| {
                data.biomes
                    .get(n)
                    .and_then(|b| b.get("temperature"))
                    .and_then(Value::as_f64)
                    .map(|t| t as f32)
                    .ok_or_else(|| format!("no temperature for biome {n}"))
            })
            .collect::<Result<_, _>>()?;
        let mut builder = Builder {
            data,
            biome_names: biomes.names(),
            positional: Positional::from_world_seed(seed),
            seed,
            min_y,
            height,
            states: vec![
                "minecraft:air".into(),
                state_string(s.get("default_block")),
                state_string(s.get("default_fluid")),
                "minecraft:lava[level=0]".into(),
            ],
            noises: Vec::new(),
            noise_ids: HashMap::new(),
        };
        let surface_noise = builder.noise("minecraft:surface")?;
        let secondary_noise = builder.noise("minecraft:surface_secondary")?;
        let root = builder.rule(field(s, "surface_rule")?)?;
        let band_offset = builder.noise("minecraft:clay_bands_offset")?;
        let pillars = Pillars {
            surface: builder.new_noise("minecraft:badlands_surface")?,
            pillar: builder.new_noise("minecraft:badlands_pillar")?,
            roof: builder.new_noise("minecraft:badlands_pillar_roof")?,
        };
        let band_states = Band::ALL.map(|(band, name)| (band, builder.state(name.into())));
        let bands = badlands::bands(&mut builder.positional.from_hash_of("minecraft:clay_bands"))
            .map(|band| {
                band_states
                    .iter()
                    .find(|(known, _)| *known == band)
                    .map_or(STATE_BLOCK, |(_, state)| *state)
            });
        let eroded = biomes
            .names()
            .iter()
            .position(|name| name == ERODED_BADLANDS)
            .map(|i| i as u16);
        let Builder { states, noises, .. } = builder;
        let mut world = Xoroshiro::from_seed(seed as u64);
        let random = (world.next_long(), world.next_long());
        Ok(Self {
            root,
            states,
            noises,
            surface_noise,
            secondary_noise,
            biomes,
            temperatures,
            program,
            preliminary: roots[0],
            random,
            zoom_seed: zoom_seed(seed),
            min_y,
            height,
            bands,
            band_offset,
            pillars,
            eroded,
        })
    }

    pub fn states(&self) -> &[String] {
        &self.states
    }

    pub fn new_eval(&self) -> SurfaceEval {
        SurfaceEval {
            density: Eval::new(&self.program),
            biome: self.biomes.new_eval(),
            quarts: Vec::new(),
            own: Vec::new(),
            neighbours: Vec::new(),
            neighbour_cells: Vec::new(),
            levels: HashMap::new(),
            block_biome: None,
            band_shift: None,
        }
    }

    /// Writes the blocks of a chunk whose terrain is `shape`. Pillars are added to `shape` too.
    pub fn apply(&self, e: &mut SurfaceEval, cx: i32, cz: i32, shape: &mut [u8], out: &mut [u16]) {
        let height = self.height as usize;
        e.own.clear();
        e.own.resize(self.biomes.sections() * 64, 0);
        self.biomes.fill_chunk(&mut e.biome, cx, cz, &mut e.own);
        e.quarts.clear();
        e.quarts
            .resize(6 * 6 * self.biomes.sections() * 4, UNKNOWN_BIOME);
        e.neighbours.clear();
        e.neighbour_cells.clear();
        e.levels.clear();

        let mut tops = [0i32; 256];
        for (i, top) in tops.iter_mut().enumerate() {
            *top = (0..height)
                .rev()
                .find(|ly| shape[ly * 256 + i] != AIR)
                .map_or(self.min_y, |ly| self.min_y + ly as i32 + 1);
        }

        let mut below = vec![0i32; height];
        for lz in 0..16usize {
            for lx in 0..16usize {
                let i = lz * 16 + lx;
                // Column by column: `steep` sees the pillars to the north and west, but not yet
                // those to the south and east (probe `SP_PILLARS_STEEP`).
                if let Some(eroded) = self.eroded {
                    let (x, z) = (cx * 16 + lx as i32, cz * 16 + lz as i32);
                    self.raise_pillar(e, x, z, eroded, shape, &mut tops[i]);
                }
                let mut run = 0;
                for (ly, b) in below.iter_mut().enumerate() {
                    run = if shape[ly * 256 + i] == SOLID {
                        run + 1
                    } else {
                        0
                    };
                    *b = run;
                }
                let column = self.column(e, cx, cz, lx, lz, &tops);
                e.band_shift = None;
                let mut stone_above = 0;
                let mut water_height = None;
                for ly in (0..height).rev() {
                    let y = self.min_y + ly as i32;
                    let k = ly * 256 + i;
                    out[k] = match shape[k] {
                        SOLID => {
                            stone_above += 1;
                            let block = Block {
                                y,
                                stone_above,
                                stone_below: below[ly],
                                water_height,
                            };
                            e.block_biome = None;
                            self.run(&self.root, e, &column, &block)
                                .unwrap_or(STATE_BLOCK)
                        }
                        // Fluid leaves the count as it is, only air restarts it: probes
                        // `SP_FLOOR` and `SP_WATER_DEPTH`.
                        FLUID | LAVA => {
                            water_height.get_or_insert(y + 1);
                            if shape[k] == FLUID {
                                STATE_FLUID
                            } else {
                                STATE_LAVA
                            }
                        }
                        _ => {
                            stone_above = 0;
                            water_height = None;
                            STATE_AIR
                        }
                    };
                }
            }
        }
    }

    /// Fills the air under the top of this column's pillar, down to the ground. Columns with water
    /// on top stay as they are (probe `SP_PILLARS_50`). The biome is that of the first air block
    /// above the ground (probe `SP_PILLARS_BIOME`).
    fn raise_pillar(
        &self,
        e: &mut SurfaceEval,
        x: i32,
        z: i32,
        eroded: u16,
        shape: &mut [u8],
        top: &mut i32,
    ) {
        if self.biome(e, x, *top, z) != usize::from(eroded) {
            return;
        }
        let Some(pillar) = self.pillars.top(f64::from(x), f64::from(z)) else {
            return;
        };
        let pillar = pillar.min(self.min_y + self.height - 1);
        let i = ((z & 15) * 16 + (x & 15)) as usize;
        let at = |y: i32| (y - self.min_y) as usize * 256 + i;
        if pillar < *top || (*top > self.min_y && shape[at(*top - 1)] != SOLID) {
            return;
        }
        for y in *top..=pillar {
            shape[at(y)] = SOLID;
        }
        *top = pillar + 1;
    }

    fn column(
        &self,
        e: &mut SurfaceEval,
        cx: i32,
        cz: i32,
        lx: usize,
        lz: usize,
        tops: &[i32; 256],
    ) -> Column {
        let (x, z) = (cx * 16 + lx as i32, cz * 16 + lz as i32);
        let (fx, fz) = (f64::from(x), f64::from(z));
        let random = random_at(self.random.0, self.random.1, x, 0, z).next_double();
        let surface_depth =
            (self.noises[self.surface_noise].sample(fx, 0.0, fz) * 2.75 + 3.0 + random * 0.25)
                .floor() as i32;
        let secondary = self.noises[self.secondary_noise].sample(fx, 0.0, fz);

        let cell = PRELIMINARY_CELL;
        let (x0, z0) = (x.div_euclid(cell) * cell, z.div_euclid(cell) * cell);
        let tx = f64::from(x - x0) / f64::from(cell);
        let tz = f64::from(z - z0) / f64::from(cell);
        let l00 = f64::from(self.level(e, x0, z0));
        let l10 = f64::from(self.level(e, x0 + cell, z0));
        let l01 = f64::from(self.level(e, x0, z0 + cell));
        let l11 = f64::from(self.level(e, x0 + cell, z0 + cell));
        let near = l00 + tx * (l10 - l00);
        let far = l01 + tx * (l11 - l01);
        let preliminary =
            (near + tz * (far - near)).floor() as i32 - PRELIMINARY_MARGIN + surface_depth;

        let north = tops[lz.saturating_sub(1) * 16 + lx];
        let south = tops[(lz + 1).min(15) * 16 + lx];
        let west = tops[lz * 16 + lx.saturating_sub(1)];
        let east = tops[lz * 16 + (lx + 1).min(15)];
        Column {
            x,
            z,
            surface_depth,
            secondary,
            preliminary,
            steep: south >= north + STEEP || west >= east + STEEP,
        }
    }

    fn level(&self, e: &mut SurfaceEval, x: i32, z: i32) -> i32 {
        if let Some(&level) = e.levels.get(&(x, z)) {
            return level;
        }
        e.density.mode = Mode::Direct;
        e.density.start_chunk(x & !15, z & !15);
        e.density.next_point();
        let level = self
            .program
            .eval(self.preliminary, &mut e.density, x, 0, z)
            .floor() as i32;
        e.levels.insert((x, z), level);
        level
    }

    fn biome(&self, e: &mut SurfaceEval, x: i32, y: i32, z: i32) -> usize {
        let (qx, qy, qz) = zoom(self.zoom_seed, x, y, z);
        let cells_y = self.biomes.sections() as i32 * 4;
        let qy0 = self.biomes.min_section() * 4;
        let qy = qy.clamp(qy0, qy0 + cells_y - 1);
        let lx = qx - (x >> 4) * 4;
        let lz = qz - (z >> 4) * 4;
        let ly = (qy - qy0) as usize;
        if (0..4).contains(&lx) && (0..4).contains(&lz) {
            let i = (ly >> 2) * 64 + ((ly & 3) << 4) + (lz as usize) * 4 + lx as usize;
            return usize::from(e.own[i]);
        }
        let i = (((lx + 1) * 6 + lz + 1) as usize) * cells_y as usize + ly;
        if e.quarts[i] == UNKNOWN_BIOME {
            e.quarts[i] = self
                .biomes
                .settled_biome(&mut e.biome, qx, qy, qz)
                .unwrap_or_else(|| self.neighbour_biome(e, qx, ly, qz));
        }
        usize::from(e.quarts[i])
    }

    /// A cell of a chunk beside this one, taken from that chunk's own biomes. Where two biomes are
    /// equally close, a lookup of the single cell can give the other one.
    fn neighbour_biome(&self, e: &mut SurfaceEval, qx: i32, ly: usize, qz: i32) -> u16 {
        let chunk = (qx >> 2, qz >> 2);
        let size = self.biomes.sections() * 64;
        let known = e.neighbours.iter().position(|c| *c == chunk);
        let start = known.unwrap_or(e.neighbours.len()) * size;
        if known.is_none() {
            e.neighbours.push(chunk);
            e.neighbour_cells.resize(start + size, 0);
            self.biomes.fill_chunk(
                &mut e.biome,
                chunk.0,
                chunk.1,
                &mut e.neighbour_cells[start..],
            );
        }
        let cell = (ly >> 2) * 64 + ((ly & 3) << 4) + ((qz & 3) << 2) as usize + (qx & 3) as usize;
        e.neighbour_cells[start + cell]
    }

    fn block_biome(&self, e: &mut SurfaceEval, column: &Column, block: &Block) -> usize {
        if let Some(biome) = e.block_biome {
            return biome;
        }
        let biome = self.biome(e, column.x, block.y, column.z);
        e.block_biome = Some(biome);
        biome
    }

    fn run(&self, rule: &Rule, e: &mut SurfaceEval, column: &Column, block: &Block) -> Option<u16> {
        match rule {
            Rule::Block(state) => Some(*state),
            Rule::Bands => {
                let shift = *e.band_shift.get_or_insert_with(|| {
                    badlands::band_shift(
                        &self.noises[self.band_offset],
                        f64::from(column.x),
                        f64::from(column.z),
                    )
                });
                Some(self.bands[badlands::band_index(block.y, shift)])
            }
            Rule::Sequence(rules) => rules.iter().find_map(|r| self.run(r, e, column, block)),
            Rule::Condition(condition, then) => {
                if self.test(condition, e, column, block) {
                    self.run(then, e, column, block)
                } else {
                    None
                }
            }
        }
    }

    fn test(
        &self,
        condition: &Condition,
        e: &mut SurfaceEval,
        column: &Column,
        block: &Block,
    ) -> bool {
        match condition {
            Condition::Biome(wanted) => wanted[self.block_biome(e, column, block)],
            Condition::NoiseThreshold {
                noise,
                min,
                max,
                is_3d,
            } => {
                let y = if *is_3d { f64::from(block.y) } else { 0.0 };
                let v = self.noises[*noise].sample(f64::from(column.x), y, f64::from(column.z));
                v >= *min && v <= *max
            }
            Condition::VerticalGradient {
                lo,
                hi,
                true_at_and_below,
                false_at_and_above,
            } => {
                if block.y <= *true_at_and_below {
                    return true;
                }
                if block.y >= *false_at_and_above {
                    return false;
                }
                let chance = f64::from(false_at_and_above - block.y)
                    / f64::from(false_at_and_above - true_at_and_below);
                let mut random = random_at(*lo, *hi, column.x, block.y, column.z);
                f64::from(random.next_float()) < chance
            }
            Condition::YAbove {
                anchor,
                multiplier,
                add_stone_depth,
            } => {
                let y = block.y
                    + if *add_stone_depth {
                        block.stone_above
                    } else {
                        0
                    };
                y >= anchor + column.surface_depth * multiplier
            }
            Condition::Water {
                offset,
                multiplier,
                add_stone_depth,
            } => block.water_height.is_none_or(|water| {
                let y = block.y
                    + if *add_stone_depth {
                        block.stone_above
                    } else {
                        0
                    };
                y >= water + offset + column.surface_depth * multiplier
            }),
            Condition::StoneDepth {
                offset,
                add_surface_depth,
                secondary_range,
                ceiling,
            } => {
                let depth = if *ceiling {
                    block.stone_below
                } else {
                    block.stone_above
                };
                let surface = if *add_surface_depth {
                    column.surface_depth
                } else {
                    0
                };
                let secondary =
                    ((column.secondary + 1.0) * 0.5 * f64::from(*secondary_range)) as i32;
                depth <= 1 + offset + surface + secondary
            }
            Condition::Not(inner) => !self.test(inner, e, column, block),
            Condition::Steep => column.steep,
            Condition::Hole => column.surface_depth <= 0,
            // From the wiki alone: no world of the oracle has asked this condition yet, and the
            // noise in the real temperature is missing.
            Condition::Temperature => {
                let base = self.temperatures[self.block_biome(e, column, block)];
                base - (block.y - 80).max(0) as f32 * 0.00125 < 0.15
            }
            Condition::AbovePreliminarySurface => block.y >= column.preliminary,
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn surface() -> Surface {
        build(0, 32).expect("surface")
    }

    fn build(min_y: i64, height: i64) -> Result<Surface, String> {
        let mut data = WorldgenData::default();
        let noise = json!({"firstOctave": -3, "amplitudes": [1.0]});
        for id in [
            "minecraft:surface",
            "minecraft:surface_secondary",
            "minecraft:clay_bands_offset",
            "minecraft:badlands_surface",
            "minecraft:badlands_pillar",
            "minecraft:badlands_pillar_roof",
        ] {
            data.noises.insert(id.into(), noise.clone());
        }
        data.biomes
            .insert("test:plain".into(), json!({"temperature": 0.8}));
        let top = json!({"type": "minecraft:condition",
            "if_true": {"type": "minecraft:stone_depth", "offset": 0, "add_surface_depth": false,
                "secondary_depth_range": 0, "surface_type": "floor"},
            "then_run": {"type": "minecraft:block", "result_state": {"Name": "test:top"}}});
        let floor = json!({"type": "minecraft:condition",
            "if_true": {"type": "minecraft:vertical_gradient", "random_name": "test:floor",
                "true_at_and_below": {"above_bottom": 0},
                "false_at_and_above": {"above_bottom": 5}},
            "then_run": {"type": "minecraft:block", "result_state": {"Name": "test:floor"}}});
        data.noise_settings.insert(
            "minecraft:test".into(),
            json!({
                "noise": {"min_y": min_y, "height": height},
                "default_block": {"Name": "test:rock"},
                "default_fluid": {"Name": "test:fluid"},
                "noise_router": {"temperature": 0.0, "vegetation": 0.0, "continents": 0.0,
                    "erosion": 0.0, "depth": 0.0, "ridges": 0.0,
                    "preliminary_surface_level": 0.0},
                "surface_rule": {"type": "minecraft:sequence", "sequence": [floor, top]}
            }),
        );
        let parameters = json!({"temperature": 0.0, "humidity": 0.0, "continentalness": 0.0,
            "erosion": 0.0, "depth": 0.0, "weirdness": 0.0, "offset": 0.0});
        let report = json!({"biomes": [{"biome": "test:plain", "parameters": parameters}]});
        let table = BiomeTable::from_report(&report.to_string()).expect("table");
        Surface::new(&data, "minecraft:test", 1, table)
    }

    #[test]
    fn rules_replace_only_the_default_block() {
        let surface = surface();
        let mut shape = vec![AIR; 32 * 256];
        shape[..20 * 256].fill(SOLID);
        shape[20 * 256..22 * 256].fill(FLUID);
        let mut out = vec![0u16; shape.len()];
        surface.apply(&mut surface.new_eval(), 0, 0, &mut shape, &mut out);
        let at = |y: usize| surface.states()[usize::from(out[y * 256 + 17])].as_str();
        assert_eq!(at(0), "test:floor");
        assert_eq!(at(10), "test:rock");
        assert_eq!(at(19), "test:top");
        assert_eq!(at(21), "test:fluid");
        assert_eq!(at(22), "minecraft:air");
    }

    /// Oracle probe `SP_FLOOR`: the ground under cave water is no new surface.
    #[test]
    fn only_air_starts_a_new_surface() {
        let surface = surface();
        let top_under = |gap: u8| {
            let mut shape = vec![AIR; 32 * 256];
            shape[..20 * 256].fill(SOLID);
            shape[10 * 256..12 * 256].fill(gap);
            let mut out = vec![0u16; shape.len()];
            surface.apply(&mut surface.new_eval(), 0, 0, &mut shape, &mut out);
            surface.states()[usize::from(out[9 * 256 + 17])].clone()
        };
        assert_eq!(top_under(AIR), "test:top");
        assert_eq!(top_under(FLUID), "test:rock");
        assert_eq!(top_under(LAVA), "test:rock");
    }

    #[test]
    fn impossible_heights_are_refused() {
        assert!(build(-64, 384).is_ok());
        let cut_to_32 = (1 << 32) + 32;
        for (min_y, height) in [(0, -32), (0, 0), (0, 40), (0, cut_to_32), (1 << 32, 32)] {
            assert!(build(min_y, height).is_err(), "{min_y} {height}");
        }
    }
}
