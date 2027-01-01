//! Climate sampling and the multi-noise biome source.
//!
//! Sources:
//! - The six climate values are the noise router functions `temperature`, `vegetation`,
//!   `continents`, `erosion`, `depth` and `ridges` from the noise settings JSON (Minecraft Wiki
//!   "Noise router", revision 3347200). They pair with the report's temperature, humidity,
//!   continentalness, erosion, depth and weirdness in that order (cubiomes `biomenoise.c`
//!   `sampleBiomeNoise`, which fills `np[0..6]` the same way).
//! - Biomes are sampled per quart cell (4 x 4 x 4 blocks), at the cell's lowest corner block:
//!   cubiomes samples quart (x, y, z) with the climate noises at quart x and z (the x 0.25 of the
//!   router's `shifted_noise` at block 4x) and the depth at block y = 4 * y.
//! - Quantizing: the value is cast to float, multiplied by 10000.0 in float and truncated
//!   towards zero (cubiomes `sampleBiomeNoise`: `(int64_t)(10000.0F * t)` with `float t`).
//! - Chunk biome order (y, then z, then x inside a section, 4 x 4 x 4) is the "Chunk format" and
//!   "Chunk Data" layout on the Minecraft Wiki.

use serde_json::Value;

use super::biome::{BiomeTable, ClimatePoint, PARAMETERS};
use super::data::{WorldgenData, full_id};
use super::density::{Eval, Mode, NodeId, Options, Program};

/// Router keys, in the report's parameter order.
const ROUTER_KEYS: [&str; 6] = [
    "temperature",
    "vegetation",
    "continents",
    "erosion",
    "depth",
    "ridges",
];

/// Quantized climate value (see the module notes).
#[inline]
pub fn quantize(v: f64) -> i64 {
    ((v as f32) * 10_000.0f32) as i64
}

/// The biome source of one world: climate functions compiled for its seed plus the lookup table.
pub struct BiomeSource {
    program: Program,
    roots: [NodeId; 6],
    /// Which climate functions change with Y (normally only depth).
    reads_y: [bool; 6],
    table: BiomeTable,
    min_section: i32,
    sections: usize,
}

/// Per-thread state: density caches and the previous lookup result.
pub struct BiomeEval {
    eval: Eval,
    last: Option<u32>,
    hint: Option<u32>,
    column: Vec<ClimatePoint>,
}

impl BiomeSource {
    /// `settings` is the noise settings id (`minecraft:overworld`, `minecraft:large_biomes`,
    /// `minecraft:amplified`); `table` is the overworld parameter list from the report.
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
        let router = s.get("noise_router").ok_or("no noise_router")?;
        let mut json = Vec::with_capacity(6);
        for key in ROUTER_KEYS {
            json.push(
                router
                    .get(key)
                    .ok_or_else(|| format!("router without {key}"))?,
            );
        }
        let noise = s.get("noise").ok_or("noise settings without noise")?;
        let int = |k: &str| {
            noise
                .get(k)
                .and_then(Value::as_i64)
                .ok_or_else(|| format!("missing {k}"))
        };
        let min_y = int("min_y")?;
        let height = int("height")?;
        let (program, ids) = Program::compile(data, seed, Options::default(), &json)?;
        let mut roots = [0; 6];
        roots.copy_from_slice(&ids);
        let reads_y = roots.map(|r| program.reads_y(r));
        Ok(Self {
            program,
            roots,
            reads_y,
            table,
            min_section: (min_y >> 4) as i32,
            sections: (height / 16) as usize,
        })
    }

    pub fn table(&self) -> &BiomeTable {
        &self.table
    }

    /// Biome ids; biome values from this source are indices into it.
    pub fn names(&self) -> &[String] {
        self.table.names()
    }

    pub fn sections(&self) -> usize {
        self.sections
    }

    pub fn min_section(&self) -> i32 {
        self.min_section
    }

    pub fn new_eval(&self) -> BiomeEval {
        BiomeEval {
            eval: Eval::new(&self.program),
            last: None,
            hint: None,
            column: Vec::new(),
        }
    }

    #[inline]
    fn value(&self, e: &mut Eval, k: usize, qx: i32, qy: i32, qz: i32) -> i64 {
        e.next_point();
        quantize(
            self.program
                .eval(self.roots[k], e, qx << 2, qy << 2, qz << 2),
        )
    }

    /// The six router values at quart cell (qx, qy, qz) before quantizing (for reports).
    pub fn climate_raw(&self, be: &mut BiomeEval, qx: i32, qy: i32, qz: i32) -> [f64; 6] {
        let e = &mut be.eval;
        e.mode = Mode::Direct;
        e.start_chunk((qx << 2) & !15, (qz << 2) & !15);
        let mut p = [0.0; 6];
        for (k, v) in p.iter_mut().enumerate() {
            e.next_point();
            *v = self
                .program
                .eval(self.roots[k], e, qx << 2, qy << 2, qz << 2);
        }
        p
    }

    /// The quantized climate at quart cell (qx, qy, qz), with offset 0.
    pub fn climate(&self, be: &mut BiomeEval, qx: i32, qy: i32, qz: i32) -> ClimatePoint {
        let e = &mut be.eval;
        e.mode = Mode::Direct;
        e.start_chunk((qx << 2) & !15, (qz << 2) & !15);
        let mut p = [0i64; PARAMETERS];
        for (k, v) in p.iter_mut().take(6).enumerate() {
            *v = self.value(e, k, qx, qy, qz);
        }
        p
    }

    /// The biome (index into [`Self::names`]) at quart cell (qx, qy, qz).
    pub fn biome(&self, be: &mut BiomeEval, qx: i32, qy: i32, qz: i32) -> u16 {
        let p = self.climate(be, qx, qy, qz);
        self.table.search(&p, &mut be.last)
    }

    /// Like [`Self::biome`], but `None` where two biomes are equally close: there the answer
    /// depends on the order of [`Self::fill_chunk`].
    pub fn settled_biome(&self, be: &mut BiomeEval, qx: i32, qy: i32, qz: i32) -> Option<u16> {
        let p = self.climate(be, qx, qy, qz);
        self.table.search_settled(&p, &mut be.hint)
    }

    /// Biomes of chunk (cx, cz): `sections() * 64` values, section by section from the bottom,
    /// inside a section index `(y << 4) | (z << 2) | x` in quart cells.
    ///
    /// The lookups run section by section from the bottom, and inside a section X outermost,
    /// then Y, then Z, carrying the previous result from cell to cell. On an exact tie the
    /// previous result stays (see [`BiomeTable::search_entry`]), so this order matters. Measured
    /// with the oracle, stage B0 (run 49039034878, normal preset, seeds 0, 1, -1, mako and
    /// 7489375462958107353, about 1,000 tie cells): only this order of the 13 tried matches every
    /// cell. Whole columns first leaves up to 383 cells per seed wrong, Y then X then Z 3, Z
    /// before X up to 384. Keeping the previous result from the last chunk or starting fresh
    /// per chunk made no difference.
    pub fn fill_chunk(&self, be: &mut BiomeEval, cx: i32, cz: i32, out: &mut [u16]) {
        let cells_y = self.sections * 4;
        debug_assert_eq!(out.len(), cells_y * 16);
        let qy0 = self.min_section * 4;
        let mut points = std::mem::take(&mut be.column);
        points.clear();
        points.resize(cells_y * 16, [0; PARAMETERS]);
        let e = &mut be.eval;
        e.mode = Mode::Direct;
        e.start_chunk(cx << 4, cz << 4);
        for qz in 0..4usize {
            for qx in 0..4usize {
                let (x, z) = ((cx << 2) + qx as i32, (cz << 2) + qz as i32);
                // Climate values that do not read Y once per column.
                let mut flat = [0i64; 6];
                for (k, v) in flat.iter_mut().enumerate() {
                    if !self.reads_y[k] {
                        *v = self.value(e, k, x, qy0, z);
                    }
                }
                for j in 0..cells_y {
                    let p = &mut points[(j >> 2) * 64 + ((j & 3) << 4) + (qz << 2) + qx];
                    for k in 0..6 {
                        p[k] = if self.reads_y[k] {
                            self.value(e, k, x, qy0 + j as i32, z)
                        } else {
                            flat[k]
                        };
                    }
                    p[6] = 0;
                }
            }
        }
        for section in 0..self.sections {
            for qx in 0..4 {
                for qy in 0..4 {
                    for qz in 0..4 {
                        let i = section * 64 + (qy << 4) + (qz << 2) + qx;
                        out[i] = self.table.search(&points[i], &mut be.last);
                    }
                }
            }
        }
        be.column = points;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quantize_truncates_in_float() {
        assert_eq!(quantize(0.123_456_7), 1234);
        assert_eq!(quantize(-0.123_456_7), -1234);
        // 0.78 is 0.77999997 as a float; times 10000 in float is 7799.9995, so 7799 (cubiomes
        // `btree21wd_param` has -7799 for the -0.78 bound the same way).
        assert_eq!(quantize(0.78), 7799);
        assert_eq!(quantize(-1.5), -15_000);
    }
}
