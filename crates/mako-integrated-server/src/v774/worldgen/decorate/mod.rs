pub mod blocks;
pub mod data;
mod disk;
mod dripstone;
pub mod finish;
pub mod level;
pub mod number;
mod order;
mod pick;
mod place;
pub mod predicate;
pub mod provider;
pub mod random;
mod simple_block;
mod spring;

use std::collections::{BTreeMap, HashMap, HashSet};

use serde_json::Value;

use self::blocks::{Blocks, State};
use self::data::FeatureData;
use self::level::{Level, Pos, Region};
use self::number::{field, kind};
use self::order::FeatureOrder;
use self::place::Modifier;
use self::random::{FeatureRandom, PatchNoise, population_seed};
use super::data::full_id;

pub trait Feature: Send + Sync {
    fn place(&self, cx: &mut Context<'_>, at: Pos) -> bool;
}

pub type Build = fn(&Value, &mut Builder<'_>) -> Result<Box<dyn Feature>, String>;

fn feature_type(name: &str) -> Option<Build> {
    Some(match name {
        "disk" => disk::build,
        "no_op" => no_op,
        "pointed_dripstone" => dripstone::build,
        "simple_block" => simple_block::build,
        "simple_random_selector" => pick::build,
        "spring_feature" => spring::build,
        _ => return None,
    })
}

struct NoOp;

fn no_op(_: &Value, _: &mut Builder<'_>) -> Result<Box<dyn Feature>, String> {
    Ok(Box::new(NoOp))
}

impl Feature for NoOp {
    fn place(&self, _: &mut Context<'_>, _: Pos) -> bool {
        true
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FeatureId(usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PlacedId(usize);

struct Placed {
    feature: FeatureId,
    modifiers: Vec<Modifier>,
}

#[derive(Default)]
struct Features {
    configured: Vec<Box<dyn Feature>>,
    placed: Vec<Placed>,
}

pub struct Builder<'a> {
    pub blocks: &'a mut Blocks,
    data: &'a FeatureData,
    features: Features,
    configured: HashMap<String, FeatureId>,
    placed: HashMap<String, PlacedId>,
    open: HashSet<String>,
}

impl Builder<'_> {
    pub fn configured(&mut self, value: &Value) -> Result<FeatureId, String> {
        let Some(id) = value.as_str().map(full_id) else {
            return self.build(value);
        };
        if let Some(&known) = self.configured.get(&id) {
            return Ok(known);
        }
        let data = self.data;
        let json = data
            .configured
            .get(&id)
            .ok_or_else(|| format!("no configured feature {id}"))?;
        let key = format!("configured {id}");
        if !self.open.insert(key.clone()) {
            return Err(format!("{id} contains itself"));
        }
        let built = self.build(json).map_err(|e| format!("{id}: {e}"));
        self.open.remove(&key);
        let built = built?;
        self.configured.insert(id, built);
        Ok(built)
    }

    fn build(&mut self, value: &Value) -> Result<FeatureId, String> {
        let name = kind(value)?;
        let build = feature_type(name).ok_or_else(|| format!("unsupported feature {name}"))?;
        let feature = build(value.get("config").unwrap_or(&Value::Null), self)?;
        self.features.configured.push(feature);
        Ok(FeatureId(self.features.configured.len() - 1))
    }

    pub fn placed(&mut self, value: &Value) -> Result<PlacedId, String> {
        let Some(id) = value.as_str().map(full_id) else {
            return self.build_placed(value);
        };
        if let Some(&known) = self.placed.get(&id) {
            return Ok(known);
        }
        let data = self.data;
        let json = data
            .placed
            .get(&id)
            .ok_or_else(|| format!("no placed feature {id}"))?;
        let key = format!("placed {id}");
        if !self.open.insert(key.clone()) {
            return Err(format!("{id} contains itself"));
        }
        let built = self.build_placed(json).map_err(|e| format!("{id}: {e}"));
        self.open.remove(&key);
        let built = built?;
        self.placed.insert(id, built);
        Ok(built)
    }

    fn build_placed(&mut self, value: &Value) -> Result<PlacedId, String> {
        let feature = self.configured(field(value, "feature")?)?;
        let modifiers = field(value, "placement")?
            .as_array()
            .ok_or("placement is not a list")?
            .iter()
            .map(|modifier| Modifier::parse(modifier, self.blocks))
            .collect::<Result<_, _>>()?;
        self.features.placed.push(Placed { feature, modifiers });
        Ok(PlacedId(self.features.placed.len() - 1))
    }
}

pub struct Context<'a> {
    pub level: &'a mut dyn Level,
    pub random: &'a mut FeatureRandom,
    pub blocks: &'a Blocks,
    features: &'a Features,
    noise: &'a PatchNoise,
    allowed_biomes: &'a [bool],
    runs_left: u32,
}

/// How often one feature of a list may run in one chunk: far more than the game's own lists do,
/// and the end for counts of counts in a changed file.
const MOST_RUNS: u32 = 1 << 14;

impl Context<'_> {
    pub fn set(&mut self, at: Pos, state: State) -> bool {
        self.level.set(self.blocks, at, state)
    }

    pub fn place_configured(&mut self, feature: FeatureId, at: Pos) -> bool {
        let features = self.features;
        features
            .configured
            .get(feature.0)
            .is_some_and(|f| f.place(self, at))
    }

    pub fn place(&mut self, placed: PlacedId, at: Pos) -> bool {
        let features = self.features;
        features
            .placed
            .get(placed.0)
            .is_some_and(|p| place::run(self, &p.modifiers, p.feature, at))
    }

    fn may_run(&mut self) -> bool {
        self.runs_left = self.runs_left.saturating_sub(1);
        self.runs_left > 0
    }

    pub fn patch_noise(&self, x: f64, z: f64) -> f64 {
        self.noise.sample(x, z)
    }

    fn biome_allows(&self, at: Pos) -> bool {
        self.allowed_biomes
            .get(usize::from(self.level.biome(at)))
            .copied()
            .unwrap_or(false)
    }
}

struct Entry {
    id: String,
    placed: Option<PlacedId>,
    biomes: Vec<bool>,
}

pub struct Decorator {
    seed: i64,
    features: Features,
    steps: Vec<Vec<Entry>>,
    noise: PatchNoise,
    unsupported: BTreeMap<String, String>,
}

impl Decorator {
    pub fn new(
        data: &FeatureData,
        blocks: &mut Blocks,
        seed: i64,
        biome_order: &[String],
        biome_names: &[String],
    ) -> Result<Self, String> {
        let mut lists = Vec::with_capacity(biome_order.len());
        for biome in biome_order {
            let steps = data
                .biomes
                .get(biome)
                .ok_or_else(|| format!("no biome {biome}"))?;
            lists.push(steps.as_slice());
        }
        let order = FeatureOrder::new(lists);
        let mut builder = Builder {
            blocks,
            data,
            features: Features::default(),
            configured: HashMap::new(),
            placed: HashMap::new(),
            open: HashSet::new(),
        };
        let mut unsupported = BTreeMap::new();
        let mut steps = Vec::with_capacity(order.steps.len());
        for list in order.steps {
            let mut entries = Vec::with_capacity(list.len());
            for id in list {
                let placed = match builder.placed(&Value::String(id.clone())) {
                    Ok(placed) => Some(placed),
                    Err(reason) => {
                        unsupported.insert(id.clone(), reason);
                        None
                    }
                };
                let biomes = biome_names
                    .iter()
                    .map(|name| {
                        data.biomes
                            .get(name)
                            .is_some_and(|steps| steps.iter().flatten().any(|f| *f == id))
                    })
                    .collect();
                entries.push(Entry { id, placed, biomes });
            }
            steps.push(entries);
        }
        Ok(Self {
            seed,
            features: builder.features,
            steps,
            noise: PatchNoise::default(),
            unsupported,
        })
    }

    pub fn unsupported(&self) -> &BTreeMap<String, String> {
        &self.unsupported
    }

    pub fn order(&self) -> impl Iterator<Item = (usize, usize, &str)> {
        self.steps.iter().enumerate().flat_map(|(step, entries)| {
            entries
                .iter()
                .enumerate()
                .map(move |(index, entry)| (step, index, entry.id.as_str()))
        })
    }

    pub fn decorate(&self, region: &mut Region, blocks: &Blocks, cx: i32, cz: i32) {
        region.start_chunk(cx, cz);
        let mut nearby: Vec<u16> = Vec::new();
        for z in cz - 1..=cz + 1 {
            for x in cx - 1..=cx + 1 {
                for &biome in region.chunk_biomes(x, z) {
                    if nearby.last() != Some(&biome) && !nearby.contains(&biome) {
                        nearby.push(biome);
                    }
                }
            }
        }
        let corner = Pos::new(cx * 16, region.min_y(), cz * 16);
        let population = population_seed(self.seed, corner.x, corner.z);
        for (step, entries) in self.steps.iter().enumerate() {
            for (index, entry) in entries.iter().enumerate() {
                let Some(placed) = entry.placed else {
                    continue;
                };
                let wanted = nearby
                    .iter()
                    .any(|&b| entry.biomes.get(usize::from(b)).copied().unwrap_or(false));
                if !wanted {
                    continue;
                }
                let mut random = FeatureRandom::for_feature(population, step, index);
                let mut context = Context {
                    level: &mut *region,
                    random: &mut random,
                    blocks,
                    features: &self.features,
                    noise: &self.noise,
                    allowed_biomes: &entry.biomes,
                    runs_left: MOST_RUNS,
                };
                context.place(placed, corner);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::level::RegionChunk;
    use super::*;

    const BOUNDS: (i32, i32) = (0, 32);

    fn disk(radius: &Value, half_height: i32) -> Value {
        json!({"type": "minecraft:disk", "config": {
            "half_height": half_height,
            "radius": radius,
            "state_provider": {
                "fallback": {"type": "simple_state_provider", "state": {"Name": "test:disk"}},
                "rules": [],
            },
            "target": {"type": "minecraft:true"},
        }})
    }

    fn at_height(y: &Value) -> Value {
        json!({"type": "minecraft:height_range", "height": {
            "type": "minecraft:uniform", "min_inclusive": y, "max_inclusive": y,
        }})
    }

    fn decorator(
        features: &[(&str, Value, Vec<Value>)],
        blocks: &mut Blocks,
    ) -> (Decorator, Vec<String>) {
        let mut data = FeatureData::default();
        for (name, feature, placement) in features {
            data.configured
                .insert(format!("test:{name}"), feature.clone());
            let placed = json!({"feature": format!("test:{name}"), "placement": placement});
            data.placed.insert(format!("test:{name}"), placed);
        }
        let list = features.iter().map(|f| format!("test:{}", f.0)).collect();
        data.biomes.insert("test:here".into(), vec![list]);
        data.biomes.insert("test:there".into(), vec![]);
        let names = ["test:here".to_owned(), "test:there".to_owned()];
        let decorator = Decorator::new(&data, blocks, 7, &names, &names).expect("decorator");
        let unsupported = decorator.unsupported().keys().cloned().collect();
        (decorator, unsupported)
    }

    /// The blocks of disks around one decorated chunk of solid stone.
    fn disks(decorator: &Decorator, blocks: &mut Blocks, biome: u16) -> usize {
        let stone = blocks.intern("minecraft:stone");
        let chunks = (0..9)
            .map(|_| RegionChunk {
                states: vec![stone; 32 * 256],
                biomes: vec![biome; 8 * 16],
            })
            .collect();
        let mut region = Region::new((-1, -1), (3, 3), BOUNDS, 1, blocks, chunks).expect("region");
        decorator.decorate(&mut region, blocks, 0, 0);
        let Some(disk) = blocks.find("test:disk") else {
            return 0;
        };
        (-1..=1)
            .flat_map(|z| (-1..=1).map(move |x| (x, z)))
            .filter_map(|(x, z)| region.chunk(x, z))
            .map(|states| states.iter().filter(|&&s| s == disk).count())
            .sum()
    }

    #[test]
    fn a_biome_gets_only_its_own_features() {
        let mut blocks = Blocks::new(HashMap::new());
        let placement = vec![
            json!({"type": "minecraft:count", "count": 3}),
            json!({"type": "minecraft:in_square"}),
            at_height(&json!({"absolute": 20})),
            json!({"type": "minecraft:biome"}),
        ];
        let strange = json!({"type": "test:strange", "config": {}});
        let features = [
            ("strange", strange, placement.clone()),
            ("disk", disk(&json!(2), 1), placement),
        ];
        let (decorator, unsupported) = decorator(&features, &mut blocks);
        assert_eq!(unsupported, ["test:strange"]);
        assert_eq!(
            decorator.order().collect::<Vec<_>>(),
            [(0, 0, "test:strange"), (0, 1, "test:disk")]
        );
        assert!(disks(&decorator, &mut blocks, 0) >= 39);
        assert_eq!(disks(&decorator, &mut blocks, 1), 0);
    }

    #[test]
    fn huge_numbers_in_a_changed_file_are_refused() {
        let huge = json!(i32::MAX);
        let wide = json!({"type": "uniform", "min_inclusive": i32::MIN, "max_inclusive": i32::MAX});
        let low = at_height(&json!({"absolute": 5}));
        let count = |n: &Value| json!({"type": "count", "count": n});
        let offset = json!({"type": "random_offset", "xz_spread": wide, "y_spread": 0});
        let scan = json!({"type": "environment_scan", "direction_of_search": "up",
            "max_steps": huge, "target_condition": {"type": "true"}});
        let small = disk(&json!(1), 1);
        for (name, feature, placement) in [
            ("count", small.clone(), vec![count(&huge), low.clone()]),
            ("radius", disk(&huge, 1), vec![low.clone()]),
            ("half_height", disk(&json!(1), i32::MAX), vec![low.clone()]),
            ("offset", small.clone(), vec![low.clone(), offset]),
            (
                "height",
                small.clone(),
                vec![at_height(&json!({"above_bottom": huge}))],
            ),
            ("scan", small, vec![low, scan]),
        ] {
            let mut blocks = Blocks::new(HashMap::new());
            let (_, unsupported) = decorator(&[(name, feature, placement)], &mut blocks);
            assert_eq!(unsupported, [format!("test:{name}")]);
        }
    }

    #[test]
    fn counts_of_counts_come_to_an_end() {
        let mut blocks = Blocks::new(HashMap::new());
        let count = json!({"type": "count", "count": 1024});
        let mut placement = vec![count; 5];
        placement.push(at_height(&json!({"absolute": 5})));
        let features = [("many", disk(&json!(1), 0), placement)];
        let (decorator, unsupported) = decorator(&features, &mut blocks);
        assert!(unsupported.is_empty());
        assert!(disks(&decorator, &mut blocks, 0) > 0);
    }
}
