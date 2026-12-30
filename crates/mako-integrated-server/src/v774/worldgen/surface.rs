//! Surface rules: the `surface_rule` tree of the noise settings, applied to the terrain shape.
//!
//! Sources:
//! - Rule and condition types, their fields, the surface depth formula, the secondary depth map,
//!   the vertical gradient probability and the meaning of each condition: Minecraft Wiki "Material
//!   rule" (CC BY-NC-SA 3.0, facts only, latest revision before 26.1: 3066946).
//! - Temperature falling by 0.00125 per block above Y 80, snow below 0.15: Minecraft Wiki "Biome".
//! - The router entry `preliminary_surface_level`: Minecraft Wiki "Noise router" (3347200).
//! - The block position hash: the one `mako-render` uses for block model variants.
//! - Seeding of the positional randoms follows the named noises in [`super::rng`].
//!
//! What no public page states is a field of [`Tuning`], measured with the oracle stage T0
//! (`crates/mako-difftest/tests/worldgen_surface_1211.rs`, run 52794666570): the preliminary
//! surface margin of -8 plus the surface depth, the steep height difference of 4, the stone depth
//! counted from 1 and the water and `y_above` shifts of 0. Amplified worlds still differ in some
//! floors below the surface.
//!
//! Not done: the clay bands of `bandlands` (plain terracotta instead), eroded badlands pillars,
//! frozen ocean icebergs and the noise in the temperature.

use std::collections::HashMap;

use serde_json::Value;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tuning {
    pub preliminary_offset: i32,
    pub preliminary_adds_depth: bool,
    pub preliminary_cell: i32,
    pub steep_threshold: i32,
    pub stone_depth_base: i32,
    pub water_shift: i32,
    pub y_above_shift: i32,
    pub gradient_double: bool,
}

impl Default for Tuning {
    fn default() -> Self {
        Self {
            preliminary_offset: -8,
            preliminary_adds_depth: true,
            preliminary_cell: 16,
            steep_threshold: 4,
            stone_depth_base: 1,
            water_shift: 0,
            y_above_shift: 0,
            gradient_double: false,
        }
    }
}

enum Rule {
    Block(u16),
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
        .map(|n| n as i32)
        .ok_or_else(|| format!("surface rule: missing number {key}"))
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
        let json = self
            .data
            .noises
            .get(&id)
            .ok_or_else(|| format!("unknown noise {id}"))?;
        let first = int(json, "firstOctave")?;
        let amplitudes: Vec<f64> = field(json, "amplitudes")?
            .as_array()
            .ok_or_else(|| format!("{id}: amplitudes is not a list"))?
            .iter()
            .filter_map(Value::as_f64)
            .collect();
        let mut random = self.positional.from_hash_of(&id);
        self.noises
            .push(NormalNoise::new(&mut random, first, &amplitudes));
        self.noise_ids.insert(id, self.noises.len() - 1);
        Ok(self.noises.len() - 1)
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
            "bandlands" => Rule::Block(self.state("minecraft:terracotta".into())),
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
    levels: HashMap<(i32, i32), i32>,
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
    pub tuning: Tuning,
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
            tuning: Tuning::default(),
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
            levels: HashMap::new(),
        }
    }

    pub fn apply(&self, e: &mut SurfaceEval, cx: i32, cz: i32, shape: &[u8], out: &mut [u16]) {
        let height = self.height as usize;
        e.own.clear();
        e.own.resize(self.biomes.sections() * 64, 0);
        self.biomes.fill_chunk(&mut e.biome, cx, cz, &mut e.own);
        e.quarts.clear();
        e.quarts
            .resize(6 * 6 * self.biomes.sections() * 4, UNKNOWN_BIOME);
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
                            self.run(&self.root, e, &column, &block)
                                .unwrap_or(STATE_BLOCK)
                        }
                        FLUID | LAVA => {
                            stone_above = 0;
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

        let cell = self.tuning.preliminary_cell;
        let (x0, z0) = (x.div_euclid(cell) * cell, z.div_euclid(cell) * cell);
        let tx = f64::from(x - x0) / f64::from(cell);
        let tz = f64::from(z - z0) / f64::from(cell);
        let l00 = f64::from(self.level(e, x0, z0));
        let l10 = f64::from(self.level(e, x0 + cell, z0));
        let l01 = f64::from(self.level(e, x0, z0 + cell));
        let l11 = f64::from(self.level(e, x0 + cell, z0 + cell));
        let near = l00 + tx * (l10 - l00);
        let far = l01 + tx * (l11 - l01);
        let preliminary = (near + tz * (far - near)).floor() as i32
            + self.tuning.preliminary_offset
            + if self.tuning.preliminary_adds_depth {
                surface_depth
            } else {
                0
            };

        let th = self.tuning.steep_threshold;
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
            steep: south >= north + th || west >= east + th,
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

    fn biome(&self, e: &mut SurfaceEval, column: &Column, y: i32) -> usize {
        let (qx, qy, qz) = zoom(self.zoom_seed, column.x, y, column.z);
        let cells_y = self.biomes.sections() as i32 * 4;
        let qy0 = self.biomes.min_section() * 4;
        let qy = qy.clamp(qy0, qy0 + cells_y - 1);
        let lx = qx - (column.x >> 4) * 4;
        let lz = qz - (column.z >> 4) * 4;
        let ly = (qy - qy0) as usize;
        if (0..4).contains(&lx) && (0..4).contains(&lz) {
            let i = (ly >> 2) * 64 + ((ly & 3) << 4) + (lz as usize) * 4 + lx as usize;
            return usize::from(e.own[i]);
        }
        let i = (((lx + 1) * 6 + lz + 1) as usize) * cells_y as usize + ly;
        if e.quarts[i] == UNKNOWN_BIOME {
            e.quarts[i] = self.biomes.biome(&mut e.biome, qx, qy, qz);
        }
        usize::from(e.quarts[i])
    }

    fn run(&self, rule: &Rule, e: &mut SurfaceEval, column: &Column, block: &Block) -> Option<u16> {
        match rule {
            Rule::Block(state) => Some(*state),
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
        let tuning = &self.tuning;
        match condition {
            Condition::Biome(wanted) => wanted[self.biome(e, column, block.y)],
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
                if tuning.gradient_double {
                    random.next_double() < chance
                } else {
                    f64::from(random.next_float()) < chance
                }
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
                y >= anchor + column.surface_depth * multiplier + tuning.y_above_shift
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
                y >= water + offset + column.surface_depth * multiplier + tuning.water_shift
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
                depth <= tuning.stone_depth_base + offset + surface + secondary
            }
            Condition::Not(inner) => !self.test(inner, e, column, block),
            Condition::Steep => column.steep,
            Condition::Hole => column.surface_depth <= 0,
            Condition::Temperature => {
                let base = self.temperatures[self.biome(e, column, block.y)];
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
        let mut data = WorldgenData::default();
        let noise = json!({"firstOctave": -3, "amplitudes": [1.0]});
        for id in ["minecraft:surface", "minecraft:surface_secondary"] {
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
                "noise": {"min_y": 0, "height": 32},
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
        Surface::new(&data, "minecraft:test", 1, table).expect("surface")
    }

    #[test]
    fn rules_replace_only_the_default_block() {
        let surface = surface();
        let mut shape = vec![AIR; 32 * 256];
        shape[..20 * 256].fill(SOLID);
        shape[20 * 256..22 * 256].fill(FLUID);
        let mut out = vec![0u16; shape.len()];
        surface.apply(&mut surface.new_eval(), 0, 0, &shape, &mut out);
        let at = |y: usize| surface.states()[usize::from(out[y * 256 + 17])].as_str();
        assert_eq!(at(0), "test:floor");
        assert_eq!(at(10), "test:rock");
        assert_eq!(at(19), "test:top");
        assert_eq!(at(21), "test:fluid");
        assert_eq!(at(22), "minecraft:air");
    }
}
