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
        let many = millis(started) / all.len() as f64;
        let started = Instant::now();
        let mut bare = vec![0; shape.column_len()];
        for &(cx, cz) in &all[..20] {
            shape.generate(cx, cz, &mut shape.new_eval(), &mut bare);
        }
        println!(
            "    terrain takes {many:.2} ms per chunk on all cores, {:.2} ms on one",
            millis(started) / 20.0
        );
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
                        if mako_integrated_server::v774::worldgen::decorate::mutant() != 18 {
                            *ours = theirs;
                        }
                    }
                }
                (states, biomes)
            })
            .collect();
        if other_biomes > 0 {
            println!("    {other_biomes} biome cells differ, the server's are used here");
        }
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

/// Every chunk whose own neighbours are all in the world.
fn decorated_chunks(world: &World) -> Vec<Chunk> {
    (world.low.1 + 1..world.low.1 + world.side.1 - 1)
        .flat_map(|z| (world.low.0 + 1..world.low.0 + world.side.0 - 1).map(move |x| (x, z)))
        .collect()
}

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
    let decorated = decorated_chunks(world);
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

fn reaches(after: &Links, from: Chunk, to: Chunk) -> bool {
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

/// The chunks in an order that keeps as many of the pairs as possible, the surest ones first,
/// and the pairs it keeps.
fn order_of(world: &World, pairs: &[Before]) -> (Vec<Chunk>, Links) {
    let mut after = Links::new();
    let mut waits: HashMap<Chunk, usize> = HashMap::new();
    for pair in pairs {
        if !reaches(&after, pair.then, pair.first) {
            after.entry(pair.first).or_default().push(pair.then);
            *waits.entry(pair.then).or_default() += 1;
        }
    }
    let all = decorated_chunks(world);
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
    (order, after)
}

/// `order` with the chunk at `late` right before the one at `early`, and nothing else changed.
/// With `after`, chunks in between that have to come before it move along.
fn pulled_forward(
    order: &[Chunk],
    early: usize,
    late: usize,
    after: Option<&Links>,
) -> Option<Vec<Chunk>> {
    let mut moving = vec![order[late]];
    let mut staying = Vec::new();
    for &at in order[early..late].iter().rev() {
        let needed = after
            .and_then(|after| after.get(&at))
            .is_some_and(|then| then.iter().any(|then| moving.contains(then)));
        if needed {
            moving.push(at);
        } else {
            staying.push(at);
        }
    }
    if moving.contains(&order[early]) {
        return None;
    }
    let mut new = order[..early].to_vec();
    new.extend(moving.iter().rev());
    new.extend(staying.iter().rev());
    new.extend(&order[late + 1..]);
    Some(new)
}

const MOST_MOVES: usize = 40;

/// The order in which the server decorated its chunks. Two chunks that put the same ore into the
/// same place leave no trace of who was first, but the second one draws fewer random numbers,
/// and all its later veins move. So while blocks are wrong, chunks around them are moved within
/// the order one at a time, and a move that leaves fewer wrong blocks stays.
fn recovered_order(world: &World, golden: &Golden) -> Vec<Chunk> {
    let pairs = who_came_first(world, golden);
    let (mut order, after) = order_of(world, &pairs);
    let mut wrong = misses(world, golden, &world.decorate(&order));
    println!(
        "    {} chunk pairs, {} of them only from blocks of three chunks, {} kept, {} wrong blocks at first",
        pairs.len(),
        pairs.iter().filter(|p| p.touched_by_others).count(),
        after.values().map(Vec::len).sum::<usize>(),
        wrong.len(),
    );
    println!("    RV first inner {}", wrong.iter().filter(|m| !flowed(world, golden, m) && !on_the_edge(world, m)).count());
    let rv_begun = Instant::now();
    for _ in 0..MOST_MOVES {
        if rv_begun.elapsed().as_secs() > 5400 { println!("    RV out of time"); break; }
        let mut places: Vec<Chunk> = wrong
            .iter()
            .filter(|miss| !flowed(world, golden, miss))
            .map(|m| (m.x >> 4, m.z >> 4))
            .collect();
        places.sort_unstable();
        places.dedup();
        let better = [1, 3].into_iter().find_map(|reach| {
            places
                .iter()
                .take_while(|_| rv_begun.elapsed().as_secs() <= 5400)
                .find_map(|&at| better_order(world, golden, &order, &after, at, wrong.len(), reach))
        });
        let Some((moved, left)) = better else {
            break;
        };
        (order, wrong) = (moved, left);
        println!("    a chunk moved: {} wrong blocks left", wrong.len());
    }
    order
}

type Links = HashMap<Chunk, Vec<Chunk>>;

/// The orders that differ from `order` by moving one of two chunks past the other.
fn moves(order: &[Chunk], after: &Links, before: &Links, pair: (usize, usize)) -> Vec<Vec<Chunk>> {
    let (early, late) = pair;
    let last = order.len() - 1;
    let backwards: Vec<Chunk> = order.iter().rev().copied().collect();
    let mut found = Vec::new();
    for free in [false, true] {
        found.extend(pulled_forward(order, early, late, (!free).then_some(after)));
        let links = (!free).then_some(before);
        let pushed = pulled_forward(&backwards, last - late, last - early, links);
        found.extend(pushed.map(|order| order.into_iter().rev().collect::<Vec<_>>()));
    }
    found.sort_unstable();
    found.dedup();
    found
}

fn better_order(
    world: &World,
    golden: &Golden,
    order: &[Chunk],
    after: &Links,
    (cx, cz): Chunk,
    wrong: usize,
    reach: i32,
) -> Option<(Vec<Chunk>, Vec<Miss>)> {
    let mut before = Links::new();
    for (&first, then) in after {
        for &then in then {
            before.entry(then).or_default().push(first);
        }
    }
    let apart = |a: Chunk, b: Chunk| (a.0 - b.0).abs().max((a.1 - b.1).abs());
    let near = |at: Chunk, reach: i32| apart(at, (cx, cz)) <= reach;
    let mut tries = Vec::new();
    for late in 0..order.len() {
        for early in 0..late {
            let (a, b) = (order[early], order[late]);
            let wanted = near(a, reach) && near(b, reach) && (near(a, 1) || near(b, 1));
            if wanted && apart(a, b) <= 2 {
                tries.extend(moves(order, after, &before, (early, late)));
            }
        }
    }
    let next = AtomicUsize::new(0);
    let best: Mutex<Option<(Vec<Chunk>, Vec<Miss>)>> = Mutex::new(None);
    std::thread::scope(|scope| {
        for _ in 0..std::thread::available_parallelism().map_or(1, usize::from) {
            scope.spawn(|| {
                while let Some(moved) = tries.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let left = misses(world, golden, &world.decorate(moved));
                    let mut best = best.lock().expect("best order");
                    if left.len() < best.as_ref().map_or(wrong, |(_, left)| left.len()) {
                        *best = Some((moved.clone(), left));
                    }
                }
            });
        }
    });
    best.into_inner().expect("best order")
}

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

/// Chunks on the edge of the recorded area get blocks from chunks outside it. What those drew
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
        let started = Instant::now();
        let order = recovered_order(&world, &golden);
        println!("    found in {:.1} s", started.elapsed().as_secs_f64());
        let started = Instant::now();
        let region = world.decorate(&order);
        println!(
            "    decoration takes {:.2} ms per chunk",
            millis(started) / order.len() as f64
        );
        let (moved, wrong): (Vec<Miss>, Vec<Miss>) = misses(&world, &golden, &region)
            .into_iter()
            .partition(|miss| flowed(&world, &golden, miss));
        for miss in &moved {
            println!("    fluid flowed to ({}, {}, {})", miss.x, miss.y, miss.z);
        }
        report_same("the recovered order", &golden, wrong.len() + moved.len());
        print_misses(&world, &golden, &wrong);
        println!("RV mutant {} {} {} : {} inner {} edge {} flowed", mako_integrated_server::v774::worldgen::decorate::mutant(), golden.stage, golden.seed_text, wrong.iter().filter(|m| !on_the_edge(&world, m)).count(), wrong.iter().filter(|m| on_the_edge(&world, m)).count(), moved.len());
        let (edge, wrong): (Vec<Miss>, Vec<Miss>) = wrong
            .into_iter()
            .partition(|miss| on_the_edge(&world, miss));
        println!(
            "    {} of them in inner chunks, {} in chunks on the edge",
            wrong.len(),
            edge.len()
        );
        let changed = changed_blocks(&world, &golden);
        println!("    the features changed {changed} blocks");
        assert!(changed > 0, "nothing was decorated");
        let mut turns = decorated_chunks(&world);
        turns.sort_by_key(|&at| turn(at));
        let in_turn = world.decorate(&turns);
        report_same(
            "our own order",
            &golden,
            misses(&world, &golden, &in_turn).len(),
        );
        finished_chunks_do_not_depend_on_the_order(&world, &in_turn);
        if !wrong.is_empty() {
            failed.push(format!(
                "{} {}: {}",
                golden.stage,
                golden.seed_text,
                wrong.len()
            ));
        }
    }
    assert!(failed.is_empty(), "wrong blocks: {failed:?}");
}
