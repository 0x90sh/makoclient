//! Biome lookup in climate space: the closest entry of the multi-noise parameter list.
//!
//! Sources:
//! - The parameter list is the data generator report `reports/biome_parameters/minecraft/
//!   overworld.json`, made by running the player's own server jar (never committed). Each entry has
//!   a range (or one value) for temperature, humidity, continentalness, erosion, depth and
//!   weirdness, plus an offset. The report prints the quantized values divided by 10 000 (four
//!   decimals, for example -0.7799); the same integers are in cubiomes `tables/btree21wd.h`
//!   (`btree21wd_param`, MIT), so they are read back with `round(v * 10000)`.
//! - Distance: per parameter, how far the point lies outside the range (0 inside), squared and
//!   summed; the entry with the smallest sum wins (cubiomes `biomenoise.c` `get_np_dist`).
//!   cubiomes has no offset term. Every 1.21.11 overworld entry has offset 0, so we keep it as a
//!   seventh term with target 0, which is always 0 here; a report with other offsets would need
//!   an oracle check first.
//! - Ties: only a strictly closer node is taken, starting from the previous result when there is
//!   one (cubiomes `get_resulting_node`). Entries are searched in report order. The order of the
//!   game's own search tree is game data and is not stored here, so a few exact ties between two
//!   biomes can differ from vanilla.

use serde_json::Value;

/// Temperature, humidity, continentalness, erosion, depth, weirdness, offset.
pub const PARAMETERS: usize = 7;
/// The report's names for the first six parameters, in [`Climate`](super::climate) order.
pub const PARAMETER_NAMES: [&str; 6] = [
    "temperature",
    "humidity",
    "continentalness",
    "erosion",
    "depth",
    "weirdness",
];
/// Children per tree node (cubiomes `btree21wd_order`).
const ORDER: usize = 6;

/// A climate point: the six quantized parameters and 0 for the offset.
pub type ClimatePoint = [i64; PARAMETERS];

#[derive(Debug, Clone)]
pub struct BiomeTable {
    /// Biome ids (`minecraft:plains`), sorted; entries point into this list.
    names: Vec<String>,
    /// Per node: the box. Nodes `0..entries` are the entries in search order, then the inner nodes.
    lo: Vec<[i32; PARAMETERS]>,
    hi: Vec<[i32; PARAMETERS]>,
    /// Per node: first child and child count (0 for an entry).
    first: Vec<u32>,
    count: Vec<u8>,
    /// Per entry (in search order): index into `names`.
    biome: Vec<u16>,
    root: u32,
}

fn quantize_report(v: f64) -> i32 {
    (v * 10_000.0).round() as i32
}

fn range(v: &Value) -> Option<(i32, i32)> {
    match v {
        Value::Array(a) if a.len() == 2 => Some((
            quantize_report(a[0].as_f64()?),
            quantize_report(a[1].as_f64()?),
        )),
        Value::Number(n) => {
            let q = quantize_report(n.as_f64()?);
            Some((q, q))
        }
        _ => None,
    }
}

impl BiomeTable {
    /// Parses the `biome_parameters` report (`{"biomes": [{"biome", "parameters"}, ...]}`).
    pub fn from_report(text: &str) -> Result<Self, String> {
        let json: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let list = json
            .get("biomes")
            .and_then(Value::as_array)
            .ok_or("report without biomes")?;
        let mut names: Vec<String> = Vec::new();
        let mut boxes = Vec::with_capacity(list.len());
        let mut biome_names = Vec::with_capacity(list.len());
        for entry in list {
            let name = entry
                .get("biome")
                .and_then(Value::as_str)
                .ok_or("entry without biome")?;
            let p = entry.get("parameters").ok_or("entry without parameters")?;
            let mut lo = [0i32; PARAMETERS];
            let mut hi = [0i32; PARAMETERS];
            for (k, key) in PARAMETER_NAMES.iter().enumerate() {
                let (a, b) = p
                    .get(*key)
                    .and_then(range)
                    .ok_or_else(|| format!("{name}: bad {key}"))?;
                lo[k] = a;
                hi[k] = b;
            }
            let offset = p
                .get("offset")
                .and_then(range)
                .ok_or_else(|| format!("{name}: bad offset"))?;
            lo[6] = offset.0;
            hi[6] = offset.0;
            boxes.push((lo, hi));
            biome_names.push(name.to_owned());
            if !names.iter().any(|n| n == name) {
                names.push(name.to_owned());
            }
        }
        if boxes.is_empty() {
            return Err("empty parameter list".into());
        }
        names.sort();
        let n = boxes.len();
        let mut table = Self {
            names,
            lo: Vec::with_capacity(n * 6 / 5 + 8),
            hi: Vec::with_capacity(n * 6 / 5 + 8),
            first: Vec::with_capacity(n * 6 / 5 + 8),
            count: Vec::with_capacity(n * 6 / 5 + 8),
            biome: Vec::with_capacity(n),
            root: 0,
        };
        for (&(lo, hi), name) in boxes.iter().zip(&biome_names) {
            table.lo.push(lo);
            table.hi.push(hi);
            table.first.push(0);
            table.count.push(0);
            let b = table.names.binary_search(name).map_err(|_| "biome name")?;
            table.biome.push(b as u16);
        }
        // Inner levels: consecutive groups of ORDER nodes of the level below.
        let mut level = 0..n;
        while level.len() > 1 {
            let start = table.lo.len();
            let mut i = level.start;
            while i < level.end {
                let end = (i + ORDER).min(level.end);
                let mut lo = [i32::MAX; PARAMETERS];
                let mut hi = [i32::MIN; PARAMETERS];
                for c in i..end {
                    for k in 0..PARAMETERS {
                        lo[k] = lo[k].min(table.lo[c][k]);
                        hi[k] = hi[k].max(table.hi[c][k]);
                    }
                }
                table.lo.push(lo);
                table.hi.push(hi);
                table.first.push(i as u32);
                table.count.push((end - i) as u8);
                i = end;
            }
            level = start..table.lo.len();
        }
        table.root = level.start as u32;
        Ok(table)
    }

    /// Reads `biome_parameters/minecraft/overworld.json` from a data generator `reports` folder.
    pub fn from_reports_dir(dir: &std::path::Path) -> Result<Self, String> {
        let path = dir.join("biome_parameters/minecraft/overworld.json");
        let text =
            std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::from_report(&text)
    }

    /// Biome ids, sorted. [`Self::search`] returns indices into this list.
    pub fn names(&self) -> &[String] {
        &self.names
    }

    pub fn entries(&self) -> usize {
        self.biome.len()
    }

    #[inline]
    fn distance(&self, p: &ClimatePoint, node: usize) -> u64 {
        let lo = &self.lo[node];
        let hi = &self.hi[node];
        let mut sum = 0u64;
        for k in 0..PARAMETERS {
            let v = p[k];
            let d = if v > i64::from(hi[k]) {
                v - i64::from(hi[k])
            } else if v < i64::from(lo[k]) {
                i64::from(lo[k]) - v
            } else {
                0
            };
            sum = sum.wrapping_add((d * d) as u64);
        }
        sum
    }

    fn descend(&self, p: &ClimatePoint, node: usize, mut best: u32, mut best_d: u64) -> (u32, u64) {
        let first = self.first[node] as usize;
        for child in first..first + usize::from(self.count[node]) {
            let d = self.distance(p, child);
            if d < best_d {
                if self.count[child] == 0 {
                    best = child as u32;
                    best_d = d;
                } else {
                    (best, best_d) = self.descend(p, child, best, best_d);
                }
            }
        }
        (best, best_d)
    }

    /// The closest entry to `p` (an entry index in search order). `last` is the previous result,
    /// kept on a tie; it is updated.
    #[inline]
    pub fn search_entry(&self, p: &ClimatePoint, last: &mut Option<u32>) -> u32 {
        let (start, d) = match *last {
            Some(l) if (l as usize) < self.biome.len() => (l, self.distance(p, l as usize)),
            _ => (u32::MAX, u64::MAX),
        };
        let found = if self.count[self.root as usize] == 0 {
            if self.distance(p, self.root as usize) < d {
                self.root
            } else {
                start
            }
        } else {
            self.descend(p, self.root as usize, start, d).0
        };
        *last = Some(found);
        found
    }

    /// The biome (index into [`Self::names`]) at climate point `p`; see [`Self::search_entry`].
    #[inline]
    pub fn search(&self, p: &ClimatePoint, last: &mut Option<u32>) -> u16 {
        self.biome[self.search_entry(p, last) as usize]
    }

    /// The biome at `p`, or `None` if another biome is exactly as close, so that the cells looked
    /// up before this one decide. `hint` only makes it faster: where it could change the result,
    /// the answer is `None`.
    pub fn search_settled(&self, p: &ClimatePoint, hint: &mut Option<u32>) -> Option<u16> {
        let entry = self.search_entry(p, hint) as usize;
        let biome = self.biome[entry];
        let best = self.distance(p, entry);
        (!self.reaches_other(p, self.root as usize, best, biome)).then_some(biome)
    }

    fn reaches_other(&self, p: &ClimatePoint, node: usize, best: u64, biome: u16) -> bool {
        if self.distance(p, node) > best {
            return false;
        }
        if self.count[node] == 0 {
            return self.biome[node] != biome;
        }
        let first = self.first[node] as usize;
        (first..first + usize::from(self.count[node]))
            .any(|child| self.reaches_other(p, child, best, biome))
    }

    /// Slow reference: every entry, the closest first in search order. For tests.
    pub fn search_brute(&self, p: &ClimatePoint) -> u16 {
        let mut best = (u64::MAX, 0usize);
        for e in 0..self.biome.len() {
            let d = self.distance(p, e);
            if d < best.0 {
                best = (d, e);
            }
        }
        self.biome[best.1]
    }

    /// Every biome at the smallest distance from `p`, in search order (slow; for reports).
    pub fn closest_biomes(&self, p: &ClimatePoint) -> Vec<u16> {
        let mut best = u64::MAX;
        let mut biomes: Vec<u16> = Vec::new();
        for e in 0..self.biome.len() {
            let d = self.distance(p, e);
            if d < best {
                best = d;
                biomes.clear();
            }
            if d == best && !biomes.contains(&self.biome[e]) {
                biomes.push(self.biome[e]);
            }
        }
        biomes
    }

    /// Whether more than one biome is at the smallest distance from `p` (a tie the order decides).
    pub fn is_tie(&self, p: &ClimatePoint) -> bool {
        self.closest_biomes(p).len() > 1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settled_means_no_other_biome_is_as_close() {
        let table = grid();
        let mut hint = None;
        for t in (-10_000..=10_000).step_by(1250) {
            for h in (-10_000..=10_000).step_by(1250) {
                let p = [t, h, 0, 0, 0, 0, 0];
                let settled = table.search_settled(&p, &mut hint);
                assert_eq!(settled.is_none(), table.is_tie(&p), "{p:?}");
                assert!(settled.is_none_or(|b| b == table.search_brute(&p)), "{p:?}");
            }
        }
    }

    /// A small hand-made list (not game data): a 4 x 4 grid in temperature and humidity with
    /// shared edges, so points on an edge are ties.
    fn grid() -> BiomeTable {
        let mut biomes = Vec::new();
        let cuts = [-1.0, -0.5, 0.0, 0.5, 1.0];
        for t in 0..4 {
            for h in 0..4 {
                biomes.push(serde_json::json!({
                    "biome": format!("test:b{}", (t * 3 + h) % 5),
                    "parameters": {
                        "temperature": [cuts[t], cuts[t + 1]],
                        "humidity": [cuts[h], cuts[h + 1]],
                        "continentalness": [-1.0, 1.0],
                        "erosion": [-1.0, 1.0],
                        "depth": [-1.0, 1.0],
                        "weirdness": [-1.0, 1.0],
                        "offset": 0.0
                    }
                }));
            }
        }
        BiomeTable::from_report(&serde_json::json!({ "biomes": biomes }).to_string())
            .expect("table")
    }

    #[test]
    fn tree_search_equals_brute_force_with_report_order_ties() {
        let t = grid();
        assert_eq!(t.entries(), 16);
        let mut s: u64 = 7;
        let mut next = || {
            s = s
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (s >> 33) as i64
        };
        for i in 0..20_000 {
            let mut p = [0i64; PARAMETERS];
            for v in p.iter_mut().take(6) {
                // Half of the values on a cut, so many points are ties.
                *v = if next() % 2 == 0 {
                    (next() % 5) * 5_000 - 10_000
                } else {
                    next() % 30_000 - 15_000
                };
            }
            let mut none = None;
            assert_eq!(
                t.search(&p, &mut none),
                t.search_brute(&p),
                "point {i}: {p:?}"
            );
        }
    }

    #[test]
    fn previous_result_wins_a_tie() {
        let t = grid();
        // On the edge between the first two temperature columns, humidity inside the first row.
        let edge = [-5_000, -7_000, 0, 0, 0, 0, 0];
        let left = [-7_000, -7_000, 0, 0, 0, 0, 0];
        let right = [-3_000, -7_000, 0, 0, 0, 0, 0];
        let mut last = None;
        let a = t.search(&right, &mut last);
        assert_ne!(a, t.search(&left, &mut None));
        assert_eq!(t.search(&edge, &mut last), a);
        let mut last = None;
        let b = t.search(&left, &mut last);
        assert_eq!(t.search(&edge, &mut last), b);
    }
}
