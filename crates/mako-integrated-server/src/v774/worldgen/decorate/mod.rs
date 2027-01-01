pub mod blocks;
pub mod data;
mod disk;
mod dripstone;
pub mod finish;
mod lake;
pub mod level;
pub mod number;
mod order;
mod ore;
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

pub fn mutant() -> u32 {
    static M: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *M.get_or_init(|| std::env::var("RV_MUTANT").ok().and_then(|m| m.parse().ok()).unwrap_or(0))
}

pub trait Feature: Send + Sync {
    fn place(&self, cx: &mut Context<'_>, at: Pos) -> bool;
}

pub type Build = fn(&Value, &mut Builder<'_>) -> Result<Box<dyn Feature>, String>;

fn feature_type(name: &str) -> Option<Build> {
    Some(match name {
        "disk" => disk::build,
        "lake" => lake::build,
        "no_op" => no_op,
        "ore" => ore::build,
        "pointed_dripstone" => dripstone::build,
        "scattered_ore" => ore::build_scattered,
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
}

impl Context<'_> {
    pub fn set(&mut self, at: Pos, state: State) -> bool {
        self.level.set(self.blocks, at, state)
    }

    pub fn set_below_heightmaps(&mut self, at: Pos, state: State) -> bool {
        self.level.set_below_heightmaps(at, state)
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
        region.start_chunk(blocks, cx, cz);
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

    fn data() -> FeatureData {
        let mut data = FeatureData::default();
        let ore = json!({"type": "minecraft:ore", "config": {
            "size": 9,
            "discard_chance_on_air_exposure": 0.0,
            "targets": [{
                "target": {"predicate_type": "minecraft:always_true"},
                "state": {"Name": "test:ore"},
            }],
        }});
        data.configured.insert("test:ore".into(), ore);
        data.configured.insert(
            "test:strange".into(),
            json!({"type": "test:strange", "config": {}}),
        );
        for name in ["ore", "strange"] {
            data.placed.insert(
                format!("test:{name}"),
                json!({"feature": format!("test:{name}"), "placement": [
                    {"type": "minecraft:count", "count": 3},
                    {"type": "minecraft:in_square"},
                    {"type": "minecraft:height_range", "height": {
                        "type": "minecraft:uniform",
                        "min_inclusive": {"above_bottom": 8},
                        "max_inclusive": {"absolute": 20},
                    }},
                    {"type": "minecraft:biome"},
                ]}),
            );
        }
        data.biomes.insert(
            "test:here".into(),
            vec![vec!["test:strange".into(), "test:ore".into()]],
        );
        data.biomes.insert("test:there".into(), vec![]);
        data
    }

    fn ores(biome: u16) -> usize {
        let data = data();
        let mut blocks = Blocks::new(HashMap::new());
        let stone = blocks.intern("minecraft:stone");
        let names = ["test:here".to_owned(), "test:there".to_owned()];
        let decorator = Decorator::new(&data, &mut blocks, 7, &names, &names).expect("decorator");
        assert_eq!(
            decorator.unsupported().keys().collect::<Vec<_>>(),
            ["test:strange"]
        );
        assert_eq!(
            decorator.order().collect::<Vec<_>>(),
            [(0, 0, "test:strange"), (0, 1, "test:ore")]
        );
        let chunks = (0..9)
            .map(|_| RegionChunk {
                states: vec![stone; 32 * 256],
                biomes: vec![biome; 8 * 16],
            })
            .collect();
        let mut region =
            Region::new((-1, -1), (3, 3), (0, 32), 1, &blocks, chunks).expect("region");
        decorator.decorate(&mut region, &blocks, 0, 0);
        let ore = blocks.find("test:ore").expect("ore state");
        (-1..=1)
            .flat_map(|z| (-1..=1).map(move |x| (x, z)))
            .filter_map(|(x, z)| region.chunk(x, z))
            .map(|states| states.iter().filter(|&&s| s == ore).count())
            .sum()
    }

    #[test]
    fn a_biome_gets_only_its_own_features() {
        assert!(ores(0) > 3);
        assert_eq!(ores(1), 0);
    }

    #[test]
    fn rv_hostile() {
        let huge = i32::MAX;
        let wide = json!({"type": "uniform", "min_inclusive": i32::MIN, "max_inclusive": huge});
        let disk = |radius: Value, half: i32| json!({"type": "disk", "config": {"half_height": half, "radius": radius,
            "state_provider": {"fallback": {"type": "simple_state_provider", "state": {"Name": "test:disk"}}, "rules": []},
            "target": {"type": "true"}}});
        let ore = json!({"type": "ore", "config": {"size": 9, "discard_chance_on_air_exposure": 0.0, "targets": [{
            "target": {"predicate_type": "always_true"}, "state": {"Name": "test:ore"}}]}});
        let at = |y: Value| json!({"type": "height_range", "height": {"type": "uniform", "min_inclusive": y, "max_inclusive": y}});
        let cases = [
            ("count", ore.clone(), vec![json!({"type": "count", "count": huge}), at(json!({"absolute": 5}))]),
            ("radius", disk(json!(huge), 1), vec![at(json!({"absolute": 5}))]),
            ("radius 3000", disk(json!(3000), 1), vec![at(json!({"absolute": 5}))]),
            ("half height", disk(json!(1), huge), vec![at(json!({"absolute": 5}))]),
            ("offset", ore.clone(), vec![json!({"type": "random_offset", "xz_spread": wide, "y_spread": wide})]),
            ("height", ore.clone(), vec![at(json!({"above_bottom": huge}))]),
        ];
        for (name, feature, placement) in cases {
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let mut data = FeatureData::default();
                data.configured.insert("test:x".into(), feature);
                data.placed.insert("test:x".into(), json!({"feature": "test:x", "placement": placement}));
                data.biomes.insert("test:here".into(), vec![vec!["test:x".into()]]);
                let mut blocks = Blocks::new(HashMap::new());
                let stone = blocks.intern("minecraft:stone");
                let names = ["test:here".to_owned()];
                let decorator = Decorator::new(&data, &mut blocks, 7, &names, &names).expect("decorator");
                let chunks = (0..9).map(|_| RegionChunk { states: vec![stone; 32 * 256], biomes: vec![0; 8 * 16] }).collect();
                let mut region = Region::new((-1, -1), (3, 3), (0, 32), 1, &blocks, chunks).expect("region");
                let started = std::time::Instant::now();
                decorator.decorate(&mut region, &blocks, 0, 0);
                let _ = tx.send(started.elapsed());
            });
            println!("RV hostile {name}: refused or {:?}", rx.recv_timeout(std::time::Duration::from_secs(30)));
        }
    }
}
