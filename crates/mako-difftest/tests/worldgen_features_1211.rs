#![allow(clippy::expect_used)]

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use mako_integrated_server::v774::worldgen::decorate::Decorator;
use mako_integrated_server::v774::worldgen::decorate::blocks::{Blocks, State};
use mako_integrated_server::v774::worldgen::decorate::data::{FeatureData, biome_order};
use mako_integrated_server::v774::worldgen::decorate::finish::{Finisher, turn};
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

fn millis(since: Instant) -> f64 {
    since.elapsed().as_secs_f64() * 1000.0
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
        let started = Instant::now();
        let build = |blocks: &mut Blocks| {
            Decorator::new(&feature_data, blocks, seed, &order, &names).expect("features")
        };
        let decorator = build(&mut blocks);
        println!("    features built in {:.0} ms", millis(started));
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
        let started = Instant::now();
        let shapes = Mutex::new(vec![Vec::new(); all.len()]);
        shape.generate_many(&all, |i, ours| {
            let states = ours.iter().map(|&c| classes[usize::from(c)]).collect();
            shapes.lock().expect("shapes")[i] = states;
        });
        println!(
            "    terrain takes {:.2} ms per chunk on all cores",
            millis(started) / all.len() as f64
        );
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
            finisher,
            low,
            side,
            bounds,
            zoom_seed: zoom_seed(seed),
            terrain,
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

type Chunk = (i32, i32);

struct Before {
    first: Chunk,
    then: Chunk,
    votes: u32,
    against: u32,
    touched_by_others: bool,
}

/// For every block of the golden chunks, which of the nine chunks around it change it when they
/// are decorated alone.
fn writers(world: &World, index: &HashMap<Chunk, usize>, decorated: &[Chunk]) -> Vec<Vec<u16>> {
    let column = world.bounds.1 as usize * 256;
    let mut found = vec![vec![0u16; column]; index.len()];
    for &(cx, cz) in decorated {
        let alone = world.decorate_part((cx - 1, cz - 1), (3, 3), &[(cx, cz)]);
        for z in cz - 1..=cz + 1 {
            for x in cx - 1..=cx + 1 {
                let Some(&i) = index.get(&(x, z)) else {
                    continue;
                };
                let bit = writer_bit((x, z), (cx, cz));
                let after = alone.chunk(x, z).expect("chunk");
                for ((cell, after), before) in
                    found[i].iter_mut().zip(after).zip(&world.base((x, z)).0)
                {
                    if after != before {
                        *cell |= bit;
                    }
                }
            }
        }
    }
    found
}

fn writer_bit(at: Chunk, writer: Chunk) -> u16 {
    let (dx, dz) = (writer.0 - at.0 + 1, writer.1 - at.1 + 1);
    if (0..3).contains(&dx) && (0..3).contains(&dz) {
        1 << (dz * 3 + dx)
    } else {
        0
    }
}

/// Which of two chunks the real server decorated first, for every pair that can touch the same
/// blocks: both orders are played on the bare terrain and compared with its blocks. Blocks that
/// a third chunk changes as well count only when there are no others.
fn who_came_first(world: &World, golden: &Golden) -> Vec<Before> {
    let index: HashMap<Chunk, usize> = golden
        .chunks
        .iter()
        .enumerate()
        .map(|(i, &at)| (at, i))
        .collect();
    let wanted: Vec<Option<State>> = golden
        .palette
        .iter()
        .map(|entry| world.blocks.find(entry))
        .collect();
    let column = world.bounds.1 as usize * 256;
    let decorated = ChunkOrder(4).chunks(world.low, world.side);
    let inside: HashSet<Chunk> = decorated.iter().copied().collect();
    let writers = writers(world, &index, &decorated);
    let mut pairs = Vec::new();
    for &a in &decorated {
        for dz in 0..=2 {
            for dx in -2..=2 {
                let b = (a.0 + dx, a.1 + dz);
                if (dz > 0 || dx > 0) && inside.contains(&b) {
                    pairs.push((a, b));
                }
            }
        }
    }
    let next = AtomicUsize::new(0);
    let found = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..std::thread::available_parallelism().map_or(1, usize::from) {
            scope.spawn(|| {
                while let Some(&(a, b)) = pairs.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let low = (a.0.min(b.0) - 1, a.1.min(b.1) - 1);
                    let side = (a.0.max(b.0) + 2 - low.0, a.1.max(b.1) + 2 - low.1);
                    let ab = world.decorate_part(low, side, &[a, b]);
                    let ba = world.decorate_part(low, side, &[b, a]);
                    let mut votes = [[0u32; 2]; 2];
                    for z in low.1..low.1 + side.1 {
                        for x in low.0..low.0 + side.0 {
                            let Some(&i) = index.get(&(x, z)) else {
                                continue;
                            };
                            let theirs = &golden.blocks[i * column..(i + 1) * column];
                            let (ab, ba) = (ab.chunk(x, z), ba.chunk(x, z));
                            let (ab, ba) = (ab.expect("chunk"), ba.expect("chunk"));
                            let own = writer_bit((x, z), a) | writer_bit((x, z), b);
                            for k in 0..column {
                                if ab[k] != ba[k] {
                                    let want = wanted[usize::from(theirs[k])];
                                    let votes = &mut votes[usize::from(writers[i][k] & !own != 0)];
                                    votes[0] += u32::from(want == Some(ab[k]));
                                    votes[1] += u32::from(want == Some(ba[k]));
                                }
                            }
                        }
                    }
                    let touched_by_others = votes[0][0] == votes[0][1];
                    let votes = votes[usize::from(touched_by_others)];
                    let (first, then, votes, against) = if votes[0] >= votes[1] {
                        (a, b, votes[0], votes[1])
                    } else {
                        (b, a, votes[1], votes[0])
                    };
                    if votes > against {
                        found.lock().expect("pairs").push(Before {
                            first,
                            then,
                            votes,
                            against,
                            touched_by_others,
                        });
                    }
                }
            });
        }
    });
    let mut found = found.into_inner().expect("pairs");
    found.sort_by_key(|p| {
        (
            p.touched_by_others,
            p.against,
            std::cmp::Reverse(p.votes),
            p.first,
            p.then,
        )
    });
    found
}

fn reaches(after: &HashMap<Chunk, Vec<Chunk>>, from: Chunk, to: Chunk) -> bool {
    let mut open = vec![from];
    let mut seen = HashSet::new();
    while let Some(at) = open.pop() {
        if at == to {
            return true;
        }
        if seen.insert(at) {
            open.extend(after.get(&at).into_iter().flatten());
        }
    }
    false
}

fn recovered_order(world: &World, golden: &Golden) -> Vec<Chunk> {
    let pairs = who_came_first(world, golden);
    let mut after: HashMap<Chunk, Vec<Chunk>> = HashMap::new();
    let mut waits: HashMap<Chunk, usize> = HashMap::new();
    let (mut split, mut circular) = (Vec::new(), Vec::new());
    for pair in &pairs {
        if pair.against > 0 && !pair.touched_by_others {
            split.push(format!(
                "{:?} before {:?} ({} to {})",
                pair.first, pair.then, pair.votes, pair.against
            ));
        }
        if reaches(&after, pair.then, pair.first) {
            circular.push(format!(
                "{:?} before {:?} ({} to {}, others {})",
                pair.first, pair.then, pair.votes, pair.against, pair.touched_by_others
            ));
            continue;
        }
        after.entry(pair.first).or_default().push(pair.then);
        *waits.entry(pair.then).or_default() += 1;
    }
    println!(
        "    order recovered from {} chunk pairs, {} of them only from blocks of three chunks, with votes for both {split:?}, {} that would close a circle {circular:?}",
        pairs.len(),
        pairs.iter().filter(|p| p.touched_by_others).count(),
        circular.len(),
    );
    let all = ChunkOrder(4).chunks(world.low, world.side);
    let mut ready: Vec<Chunk> = all
        .iter()
        .copied()
        .filter(|at| !waits.contains_key(at))
        .collect();
    let mut order = Vec::with_capacity(all.len());
    while let Some(at) = ready.pop() {
        order.push(at);
        for &then in after.get(&at).into_iter().flatten() {
            let left = waits.entry(then).or_default();
            *left -= 1;
            if *left == 0 {
                ready.push(then);
            }
        }
    }
    assert_eq!(order.len(), all.len());
    order
}

fn misses(world: &World, golden: &Golden, region: &Region) -> Vec<String> {
    let column = world.bounds.1 as usize * 256;
    let mut found = Vec::new();
    for (i, &(cx, cz)) in golden.chunks.iter().enumerate() {
        let ours = region.chunk(cx, cz).expect("chunk");
        let theirs = &golden.blocks[i * column..(i + 1) * column];
        for k in 0..column {
            let want = golden.palette[usize::from(theirs[k])].as_str();
            let got = world.blocks.info(ours[k]).text.as_str();
            if want != got {
                let x = cx * 16 + (k % 16) as i32;
                let z = cz * 16 + (k / 16 % 16) as i32;
                let y = world.bounds.0 + (k / 256) as i32;
                found.push(format!("({x}, {y}, {z}) vanilla {want} ours {got}"));
            }
        }
    }
    found
}

fn report_same(what: &str, golden: &Golden, wrong: usize) {
    let all = golden.blocks.len();
    println!(
        "    {what}: {wrong} wrong blocks, {:.4} % of all blocks are the same",
        100.0 * (all - wrong) as f64 / all as f64
    );
}

/// Chunks that are finished in any order, and with almost nothing kept in between, are the same
/// as when all chunks are decorated one after the other by their turn.
fn finished_chunks_do_not_depend_on_the_order(world: &World, in_turn: &Region) {
    const REACH: i32 = 7;
    let terrain = |at: Chunk| {
        let (states, biomes) = world.base(at);
        RegionChunk {
            states: states.clone(),
            biomes: biomes.clone(),
        }
    };
    let mut inner: Vec<Chunk> = (0..world.side.0 * world.side.1)
        .map(|i| (i % world.side.0, i / world.side.0))
        .filter(|at| {
            (REACH..world.side.0 - REACH).contains(&at.0)
                && (REACH..world.side.1 - REACH).contains(&at.1)
        })
        .map(|(x, z)| (world.low.0 + x, world.low.1 + z))
        .collect();
    assert!(!inner.is_empty(), "the area is too small");
    let started = Instant::now();
    for &at in &inner {
        let ours = world.finisher.finish(&terrain, at).expect("chunk");
        assert!(in_turn.chunk(at.0, at.1) == Some(&ours[..]), "{at:?}");
    }
    println!(
        "    {} chunks finished in {:.0} ms",
        inner.len(),
        millis(started)
    );
    inner.sort_by_key(|at| (at.0.wrapping_mul(7919) ^ at.1.wrapping_mul(104_729)) % 101);
    world.finisher.forget();
    for &at in &inner {
        let ours = world.finisher.finish(&terrain, at).expect("chunk");
        assert!(in_turn.chunk(at.0, at.1) == Some(&ours[..]), "{at:?}");
    }
    let at = inner[0];
    world.finisher.forget();
    let started = Instant::now();
    world.finisher.finish(&terrain, at).expect("chunk");
    println!("    one chunk alone takes {:.0} ms", millis(started));
}

struct Outcome {
    decorated: u64,
    wrong: u64,
    best_order: u64,
}

fn compare(world: &World, golden: &Golden) -> Outcome {
    let regions: Vec<Region> = ChunkOrder::all()
        .map(|o| world.decorate(&o.chunks(world.low, world.side)))
        .collect();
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
        let started = Instant::now();
        let order = recovered_order(&world, &golden);
        println!("    found in {:.1} s", started.elapsed().as_secs_f64());
        let started = Instant::now();
        let region = world.decorate(&order);
        println!(
            "    decoration takes {:.2} ms per chunk",
            started.elapsed().as_secs_f64() * 1000.0 / order.len() as f64
        );
        let left = misses(&world, &golden, &region);
        report_same("the recovered order", &golden, left.len());
        for line in left.iter().take(40) {
            println!("    {line}");
        }
        let mut turns = ChunkOrder(4).chunks(world.low, world.side);
        turns.sort_by_key(|&at| turn(at));
        let in_turn = world.decorate(&turns);
        report_same(
            "our own order",
            &golden,
            misses(&world, &golden, &in_turn).len(),
        );
        finished_chunks_do_not_depend_on_the_order(&world, &in_turn);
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
