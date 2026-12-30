#![allow(clippy::expect_used)]

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use mako_integrated_server::v774::worldgen::decorate::Decorator;
use mako_integrated_server::v774::worldgen::decorate::blocks::{Blocks, State};
use mako_integrated_server::v774::worldgen::decorate::data::{FeatureData, biome_order};
use mako_integrated_server::v774::worldgen::decorate::level::{Region, RegionChunk};
use mako_integrated_server::v774::worldgen::{
    AIR, BiomeSource, BiomeTable, FLUID, LAVA, Options, SOLID, ShapeGenerator, WorldgenData,
    seed_from_text, zoom_seed,
};

const VANILLA_BIOMES: [&str; 2] = ["IX", "RF"];

struct Golden {
    seed_text: String,
    stage: String,
    chunks: Vec<(i32, i32)>,
    palette: Vec<String>,
    blocks: Vec<u8>,
}

fn read_golden(path: &Path) -> Golden {
    let file = std::fs::File::open(path).expect("golden file");
    let mut reader = BufReader::new(flate2::read::GzDecoder::new(file));
    let mut header = String::new();
    reader.read_line(&mut header).expect("header");
    let header: serde_json::Value = serde_json::from_str(&header).expect("header json");
    let mut blocks = Vec::new();
    reader.read_to_end(&mut blocks).expect("blocks");
    let text = |key: &str| header[key].as_str().expect("header text").to_owned();
    let list = |key: &str| header[key].as_array().expect("header list").clone();
    Golden {
        seed_text: text("seed"),
        stage: text("stage"),
        chunks: list("chunks")
            .iter()
            .map(|c| {
                let part = |i: usize| c[i].as_i64().expect("chunk position") as i32;
                (part(0), part(1))
            })
            .collect(),
        palette: list("palette")
            .iter()
            .map(|s| s.as_str().expect("palette entry").to_owned())
            .collect(),
        blocks,
    }
}

fn places_nothing(data: &FeatureData, placed: &str) -> bool {
    let feature = &data.placed[placed]["feature"];
    let feature = feature.as_str().map_or(feature, |id| &data.configured[id]);
    feature["type"] == "minecraft:no_op"
}

#[derive(Clone, Copy)]
struct ChunkOrder(u8);

impl ChunkOrder {
    fn all() -> impl Iterator<Item = Self> {
        (0..8).map(Self)
    }

    fn chunks(self, low: (i32, i32), side: (i32, i32)) -> Vec<(i32, i32)> {
        let axis = |low: i32, side: i32, down: bool| -> Vec<i32> {
            let line = low + 1..low + side - 1;
            if down {
                line.rev().collect()
            } else {
                line.collect()
            }
        };
        let xs = axis(low.0, side.0, self.0 & 1 != 0);
        let zs = axis(low.1, side.1, self.0 & 2 != 0);
        if self.0 & 4 != 0 {
            zs.iter()
                .flat_map(|&z| xs.iter().map(move |&x| (x, z)))
                .collect()
        } else {
            xs.iter()
                .flat_map(|&x| zs.iter().map(move |&z| (x, z)))
                .collect()
        }
    }
}

const ORDER_NOISE: f64 = 0.005;

struct World {
    blocks: Blocks,
    decorator: Decorator,
    low: (i32, i32),
    side: (i32, i32),
    bounds: (i32, i32),
    zoom_seed: i64,
    terrain: Vec<(Vec<State>, Vec<u16>)>,
}

impl World {
    fn new(jar: &Path, golden: &Golden, pack: &Path, report: Option<&str>) -> Self {
        let seed = seed_from_text(&golden.seed_text).unwrap_or(0);
        let mut terrain_data = WorldgenData::from_jar(jar).expect("terrain data");
        terrain_data.overlay_dir(pack).expect("terrain pack");
        let mut feature_data = FeatureData::from_jar(jar).expect("feature data");
        feature_data.overlay_dir(pack).expect("feature pack");
        let shape = ShapeGenerator::new(
            &terrain_data,
            "minecraft:overworld",
            seed,
            Options::default(),
        )
        .expect("terrain");
        let source = report.map(|text| {
            let table = BiomeTable::from_report(text).expect("biome report");
            BiomeSource::new(&terrain_data, "minecraft:overworld", seed, table).expect("biomes")
        });
        let plains = vec!["minecraft:plains".to_owned()];
        let order = report.map_or(plains.clone(), |t| biome_order(t).expect("biome order"));
        let names = source.as_ref().map_or(plains, |s| s.names().to_vec());

        let mut blocks = Blocks::new(feature_data.block_tags.clone());
        let mut classes = [Blocks::AIR; 4];
        classes[usize::from(AIR)] = Blocks::AIR;
        classes[usize::from(SOLID)] = blocks.intern(&shape.default_block);
        classes[usize::from(FLUID)] = blocks.intern(&shape.default_fluid);
        classes[usize::from(LAVA)] = blocks.intern("minecraft:lava[level=0]");
        let decorator =
            Decorator::new(&feature_data, &mut blocks, seed, &order, &names).expect("features");
        let missing: Vec<&str> = decorator
            .unsupported()
            .iter()
            .filter(|(id, _)| !places_nothing(&feature_data, id))
            .map(|(_, reason)| reason.as_str())
            .collect();
        assert!(missing.is_empty(), "{missing:?}");

        let xs = || golden.chunks.iter().map(|c| c.0);
        let zs = || golden.chunks.iter().map(|c| c.1);
        let low = (
            xs().min().expect("chunks") - 2,
            zs().min().expect("chunks") - 2,
        );
        let side = (
            xs().max().expect("chunks") + 3 - low.0,
            zs().max().expect("chunks") + 3 - low.1,
        );
        let all: Vec<(i32, i32)> = (0..side.0 * side.1)
            .map(|i| (low.0 + i % side.0, low.1 + i / side.0))
            .collect();
        let shapes = Mutex::new(vec![Vec::new(); all.len()]);
        shape.generate_many(&all, |i, ours| {
            let states = ours.iter().map(|&c| classes[usize::from(c)]).collect();
            shapes.lock().expect("shapes")[i] = states;
        });
        let cells = shape.column_len() / 64;
        let mut eval = source.as_ref().map(BiomeSource::new_eval);
        let terrain = shapes
            .into_inner()
            .expect("shapes")
            .into_iter()
            .zip(&all)
            .map(|(states, &(cx, cz))| {
                let mut biomes = vec![0u16; cells];
                if let (Some(source), Some(eval)) = (&source, &mut eval) {
                    source.fill_chunk(eval, cx, cz, &mut biomes);
                }
                (states, biomes)
            })
            .collect();
        Self {
            blocks,
            decorator,
            low,
            side,
            bounds: (shape.min_y, shape.height),
            zoom_seed: zoom_seed(seed),
            terrain,
        }
    }

    fn decorate(&self, order: ChunkOrder) -> Region {
        let chunks = self
            .terrain
            .iter()
            .map(|(states, biomes)| RegionChunk {
                states: states.clone(),
                biomes: biomes.clone(),
            })
            .collect();
        let mut region = Region::new(
            self.low,
            self.side,
            self.bounds,
            self.zoom_seed,
            &self.blocks,
            chunks,
        )
        .expect("region");
        for (cx, cz) in order.chunks(self.low, self.side) {
            self.decorator.decorate(&mut region, &self.blocks, cx, cz);
        }
        region
    }
}

struct Outcome {
    decorated: u64,
    wrong: u64,
    best_order: u64,
}

fn compare(world: &World, golden: &Golden) -> Outcome {
    let regions: Vec<Region> = ChunkOrder::all().map(|o| world.decorate(o)).collect();
    let column = world.bounds.1 as usize * 256;
    assert_eq!(golden.blocks.len(), golden.chunks.len() * column);
    let mut decorated = 0u64;
    let mut wrong = 0u64;
    let mut order_dependent = 0u64;
    let mut kinds: BTreeMap<(String, String), u64> = BTreeMap::new();
    let mut chunks_wrong = 0;
    let mut first = Vec::new();
    let mut from_order = vec![0u64; regions.len()];
    let text = |state: State| world.blocks.info(state).text.as_str();
    for (i, &(cx, cz)) in golden.chunks.iter().enumerate() {
        let theirs = &golden.blocks[i * column..(i + 1) * column];
        let ours: Vec<&[State]> = regions
            .iter()
            .map(|r| r.chunk(cx, cz).expect("chunk"))
            .collect();
        let base = ((cz - world.low.1) * world.side.0 + cx - world.low.0) as usize;
        let base = &world.terrain[base].0;
        let palette: Vec<Option<State>> = golden
            .palette
            .iter()
            .map(|entry| world.blocks.find(entry))
            .collect();
        let before = wrong;
        for k in 0..column {
            let want = palette[usize::from(theirs[k])];
            decorated += u64::from(want != Some(base[k]) || ours[0][k] != base[k]);
            let mut misses = 0;
            for (states, count) in ours.iter().zip(&mut from_order) {
                if Some(states[k]) != want {
                    misses += 1;
                    *count += 1;
                }
            }
            if misses == 0 {
                continue;
            }
            if misses < ours.len() {
                order_dependent += 1;
                continue;
            }
            wrong += 1;
            let want = golden.palette[usize::from(theirs[k])].as_str();
            let got = text(ours[0][k]);
            *kinds.entry((want.to_owned(), got.to_owned())).or_default() += 1;
            if first.len() < 20 {
                let x = cx * 16 + (k % 16) as i32;
                let z = cz * 16 + (k / 16 % 16) as i32;
                let y = world.bounds.0 + (k / 256) as i32;
                first.push(format!("({x}, {y}, {z}) vanilla {want} ours {got}"));
            }
        }
        chunks_wrong += usize::from(wrong > before);
    }
    let best_order = from_order.iter().copied().min().unwrap_or_default();
    println!(
        "stage {} seed {}: {decorated} decorated blocks, {wrong} wrong in {chunks_wrong} of {} chunks, {order_dependent} depend on the chunk order (wrong in each order: {from_order:?})",
        golden.stage,
        golden.seed_text,
        golden.chunks.len(),
    );
    let mut kinds: Vec<_> = kinds.into_iter().collect();
    kinds.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    for ((want, ours), n) in kinds.iter().take(25) {
        println!("    vanilla {want} / ours {ours}: {n}");
    }
    for line in first {
        println!("    {line}");
    }
    Outcome {
        decorated,
        wrong,
        best_order,
    }
}

#[test]
fn decoration_matches_vanilla() {
    let (Ok(jar), Ok(dir)) = (
        std::env::var("MAKO_WORLDGEN_JAR"),
        std::env::var("MAKO_WORLDGEN_FEATURES"),
    ) else {
        eprintln!("MAKO_WORLDGEN_JAR or MAKO_WORLDGEN_FEATURES not set; skipping");
        return;
    };
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .expect("golden dir")
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.to_string_lossy().ends_with(".blocks.gz"))
        .collect();
    files.sort();
    assert!(!files.is_empty(), "no golden worlds in {dir}");
    let mut failed = Vec::new();
    for file in files {
        let golden = read_golden(&file);
        let report = VANILLA_BIOMES.contains(&golden.stage.as_str()).then(|| {
            let path = std::env::var("MAKO_WORLDGEN_BIOME_PARAMS").expect("biome report path");
            std::fs::read_to_string(path).expect("biome report")
        });
        let pack = Path::new(&dir).join(format!("{}.datapack", golden.stage));
        assert!(pack.is_dir(), "no data pack for stage {}", golden.stage);
        let world = World::new(Path::new(&jar), &golden, &pack, report.as_deref());
        let outcome = compare(&world, &golden);
        assert!(outcome.decorated > 0, "nothing was decorated");
        let noise = outcome.best_order as f64 / outcome.decorated as f64;
        if outcome.wrong > 0 || noise > ORDER_NOISE {
            failed.push(format!(
                "{} {}: {} in every order, {} in the best order",
                golden.stage, golden.seed_text, outcome.wrong, outcome.best_order
            ));
        }
    }
    assert!(failed.is_empty(), "wrong blocks: {failed:?}");
}
