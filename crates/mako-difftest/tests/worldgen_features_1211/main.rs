#![allow(clippy::expect_used)]

//! Our features against the land of the real server, block by block. `decoration.py` of
//! `tools/worldgen-oracle` makes that land; `docs/plans/2026-12-30-worldgen-features.md` explains
//! the stages and what is judged.

mod finished;
mod order;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use mako_integrated_server::v774::worldgen::decorate::Decorator;
use mako_integrated_server::v774::worldgen::decorate::blocks::{Blocks, State};
use mako_integrated_server::v774::worldgen::decorate::data::{FeatureData, biome_order};
use mako_integrated_server::v774::worldgen::decorate::finish::Finisher;
use mako_integrated_server::v774::worldgen::decorate::level::{Region, RegionChunk};
use mako_integrated_server::v774::worldgen::{
    AIR, BiomeSource, BiomeTable, FLUID, LAVA, Options, SOLID, ShapeGenerator, WorldgenData,
    seed_from_text, zoom_seed,
};

type Chunk = (i32, i32);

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

/// The biome names of every chunk, from the file beside the blocks. Which biome a cell has is
/// checked by `worldgen_1211.rs`; one other cell would hide here whether the features are right.
fn read_biomes(blocks: &Path) -> Option<HashMap<Chunk, Vec<String>>> {
    let name = blocks.to_string_lossy().replace(".blocks.gz", ".biomes.gz");
    let path = PathBuf::from(name);
    path.is_file().then(|| {
        let golden = read_golden(&path);
        let cells = golden.blocks.len() / golden.chunks.len();
        let names = |cells: &[u8]| {
            let name = |&cell: &u8| golden.palette[usize::from(cell)].clone();
            cells.iter().map(name).collect()
        };
        golden
            .chunks
            .iter()
            .copied()
            .zip(golden.blocks.chunks(cells).map(names))
            .collect()
    })
}

fn places_nothing(data: &FeatureData, placed: &str) -> bool {
    let feature = &data.placed[placed]["feature"];
    let feature = feature.as_str().map_or(feature, |id| &data.configured[id]);
    feature["type"] == "minecraft:no_op"
}

struct World {
    blocks: Blocks,
    decorator: Decorator,
    /// The same features as the game asks for them: chunk by chunk, in any order.
    finisher: Finisher,
    low: (i32, i32),
    side: (i32, i32),
    bounds: (i32, i32),
    zoom_seed: i64,
    terrain: Vec<(Vec<State>, Vec<u16>)>,
    /// Cells where the server has another biome than we. Its own are used.
    other_biomes: usize,
}

impl World {
    fn new(
        jar: &Path,
        golden: &Golden,
        pack: &Path,
        report: Option<&str>,
        server_biomes: Option<HashMap<Chunk, Vec<String>>>,
    ) -> Self {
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
        let build = |blocks: &mut Blocks| {
            Decorator::new(&feature_data, blocks, seed, &order, &names).expect("features")
        };
        let decorator = build(&mut blocks);
        let bounds = (shape.min_y, shape.height);
        let finisher = {
            let mut blocks = blocks.clone();
            Finisher::new(build(&mut blocks), blocks, bounds, zoom_seed(seed))
        };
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
        let mut other_biomes = 0;
        let terrain: Vec<_> = shapes
            .into_inner()
            .expect("shapes")
            .into_iter()
            .zip(&all)
            .map(|(states, &(cx, cz))| {
                let mut biomes = vec![0u16; cells];
                if let (Some(source), Some(eval)) = (&source, &mut eval) {
                    source.fill_chunk(eval, cx, cz, &mut biomes);
                }
                let recorded = server_biomes.as_ref().and_then(|b| b.get(&(cx, cz)));
                if let (Some(source), Some(recorded)) = (&source, recorded) {
                    for (ours, theirs) in biomes.iter_mut().zip(recorded) {
                        let theirs = source.names().iter().position(|name| name == theirs);
                        let theirs = theirs.expect("known biome") as u16;
                        other_biomes += usize::from(*ours != theirs);
                        *ours = theirs;
                    }
                }
                (states, biomes)
            })
            .collect();
        Self {
            blocks,
            decorator,
            finisher,
            low,
            side,
            bounds,
            zoom_seed: zoom_seed(seed),
            terrain,
            other_biomes,
        }
    }

    fn decorate(&self, order: &[(i32, i32)]) -> Region {
        self.decorate_part(self.low, self.side, order)
    }

    fn base(&self, (cx, cz): (i32, i32)) -> &(Vec<State>, Vec<u16>) {
        &self.terrain[((cz - self.low.1) * self.side.0 + cx - self.low.0) as usize]
    }

    fn decorate_part(&self, low: (i32, i32), side: (i32, i32), order: &[(i32, i32)]) -> Region {
        let chunks = (0..side.0 * side.1)
            .map(|i| self.base((low.0 + i % side.0, low.1 + i / side.0)))
            .map(|(states, biomes)| RegionChunk {
                states: states.clone(),
                biomes: biomes.clone(),
            })
            .collect();
        let mut region = Region::new(low, side, self.bounds, self.zoom_seed, &self.blocks, chunks)
            .expect("region");
        for &(cx, cz) in order {
            self.decorator.decorate(&mut region, &self.blocks, cx, cz);
        }
        region
    }
}

/// What is printed but not judged may not grow without somebody looking at it. Measured: up to
/// MOST_OTHER_BIOMES_TEXT.
const MOST_OTHER_BIOMES: usize = 300;
const MOST_FLOWED: usize = 3;
const MOST_ON_THE_EDGE: usize = 40;

struct Miss {
    x: i32,
    y: i32,
    z: i32,
    /// Places in the palette of the golden world and in our list of states.
    want: u8,
    got: State,
}

fn changed_blocks(world: &World, golden: &Golden) -> usize {
    let column = world.bounds.1 as usize * 256;
    let text = |state: State| world.blocks.info(state).text.as_str();
    golden
        .chunks
        .iter()
        .zip(golden.blocks.chunks(column))
        .map(|(&at, theirs)| {
            let bare = &world.base(at).0;
            let changed = |&(theirs, bare): &(&u8, &State)| {
                golden.palette[usize::from(*theirs)] != text(*bare)
            };
            theirs.iter().zip(bare).filter(changed).count()
        })
        .sum()
}

fn misses(world: &World, golden: &Golden, region: &Region) -> Vec<Miss> {
    let column = world.bounds.1 as usize * 256;
    let wanted: Vec<Option<State>> = golden
        .palette
        .iter()
        .map(|entry| world.blocks.find(entry))
        .collect();
    let mut found = Vec::new();
    for (&(cx, cz), theirs) in golden.chunks.iter().zip(golden.blocks.chunks(column)) {
        let ours = region.chunk(cx, cz).expect("chunk");
        for (k, (&want, &got)) in theirs.iter().zip(ours).enumerate() {
            if wanted[usize::from(want)] != Some(got) {
                found.push(Miss {
                    x: cx * 16 + (k % 16) as i32,
                    y: world.bounds.0 + (k / 256) as i32,
                    z: cz * 16 + (k / 16 % 16) as i32,
                    want,
                    got,
                });
            }
        }
    }
    found
}

/// Features place still water and lava only. Where the server has flowing fluid and we have
/// air, a fluid next to it has moved after the decoration.
fn flowed(world: &World, golden: &Golden, miss: &Miss) -> bool {
    let want = golden.palette[usize::from(miss.want)].as_str();
    let moving = ["minecraft:water[level=", "minecraft:lava[level="]
        .iter()
        .any(|fluid| want.starts_with(fluid))
        && !want.ends_with("[level=0]");
    moving && world.blocks.is_air(miss.got)
}

/// The outermost of the 18x18 recorded chunks get blocks from chunks outside it. What those drew
/// depends on their own neighbours, and nothing of them is recorded.
fn on_the_edge(world: &World, miss: &Miss) -> bool {
    let (x, z) = ((miss.x >> 4) - world.low.0, (miss.z >> 4) - world.low.1);
    let inner = |at: i32, side: i32| (3..side - 3).contains(&at);
    !(inner(x, world.side.0) && inner(z, world.side.1))
}

fn print_misses(world: &World, golden: &Golden, wrong: &[Miss]) {
    let names = |miss: &Miss| {
        format!(
            "vanilla {} ours {}",
            golden.palette[usize::from(miss.want)],
            world.blocks.info(miss.got).text
        )
    };
    let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
    for miss in wrong {
        *kinds.entry(names(miss)).or_default() += 1;
    }
    for (kind, count) in kinds {
        println!("    {count} times {kind}");
    }
    let mut chunks: BTreeMap<Chunk, usize> = BTreeMap::new();
    for miss in wrong {
        *chunks.entry((miss.x >> 4, miss.z >> 4)).or_default() += 1;
    }
    println!("    by chunk: {chunks:?}");
    for miss in wrong.iter().take(20) {
        println!("    ({}, {}, {}) {}", miss.x, miss.y, miss.z, names(miss));
    }
}

fn report_same(what: &str, golden: &Golden, wrong: usize, changed: usize) {
    let all = golden.blocks.len();
    println!(
        "    {what}: {wrong} other blocks, {:.4} % of all and {:.3} % of the {changed} that the features changed",
        100.0 * wrong as f64 / all as f64,
        100.0 * wrong as f64 / changed as f64
    );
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
        let world = World::new(
            Path::new(&jar),
            &golden,
            &pack,
            report.as_deref(),
            report.as_ref().and(read_biomes(&file)),
        );
        println!("stage {} seed {}:", golden.stage, golden.seed_text);
        let changed = changed_blocks(&world, &golden);
        assert!(changed > 0, "nothing was decorated");
        let order = order::recovered(&world, &golden);
        let region = world.decorate(&order);
        let (moved, wrong): (Vec<Miss>, Vec<Miss>) = misses(&world, &golden, &region)
            .into_iter()
            .partition(|miss| flowed(&world, &golden, miss));
        let all = wrong.len() + moved.len();
        report_same("the recovered order", &golden, all, changed);
        print_misses(&world, &golden, &wrong);
        let (edge, inner): (Vec<Miss>, Vec<Miss>) = wrong
            .into_iter()
            .partition(|miss| on_the_edge(&world, miss));
        finished::any_order_gives_the_same(&world, &golden, changed);
        for (what, count, most) in [
            ("wrong blocks", inner.len(), 0),
            ("wrong blocks on the edge", edge.len(), MOST_ON_THE_EDGE),
            ("places where fluid flowed", moved.len(), MOST_FLOWED),
            (
                "cells with another biome",
                world.other_biomes,
                MOST_OTHER_BIOMES,
            ),
        ] {
            println!("    {count} {what}");
            if count > most {
                let (stage, seed) = (&golden.stage, &golden.seed_text);
                failed.push(format!("{stage} {seed}: {count} {what}, at most {most}"));
            }
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
}
