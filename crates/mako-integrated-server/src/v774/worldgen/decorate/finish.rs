//! Finished chunks in any order of asking.
//!
//! A feature writes into the chunks around its own, and reads what earlier ones left there. The
//! real server decorates chunks in the order its threads come to them, so the same seed gives
//! slightly different blocks each time. Here every chunk has a fixed [`turn`], and the
//! decoration of a chunk follows from the terrain and from the chunks with an earlier turn
//! that touch the same blocks. The result is one of the orders that the real server could have
//! taken, and it is the same whichever chunk is asked for first.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use super::Decorator;
use super::blocks::{Blocks, State};
use super::level::{Change, Column, Region, RegionChunk};

pub type Chunk = (i32, i32);

/// Chunks that are up to two apart write into a common chunk, so they need different turns.
/// Turns repeat every four chunks: squares of 2x2 chunks, four kinds of squares. Any such
/// pattern is right; of those tried, this one needs the fewest other chunks (52 decorations
/// for a single chunk, all within six chunks of it).
pub fn turn((cx, cz): Chunk) -> usize {
    const SQUARES: [[usize; 2]; 2] = [[0, 1], [3, 2]];
    let square = SQUARES[(cz >> 1 & 1) as usize][(cx >> 1 & 1) as usize];
    square * 4 + (cz & 1) as usize * 2 + (cx & 1) as usize
}

fn around((cx, cz): Chunk, reach: i32) -> impl Iterator<Item = Chunk> {
    (cz - reach..=cz + reach).flat_map(move |z| (cx - reach..=cx + reach).map(move |x| (x, z)))
}

const LAYER: usize = 4096;

enum Layer {
    One(State),
    Few(Box<[u8]>),
    Many(Box<[State]>),
}

impl Layer {
    fn pack(states: &[State]) -> Self {
        let first = states.first().copied().unwrap_or(Blocks::AIR);
        if states.iter().all(|&state| state == first) {
            return Self::One(first);
        }
        let few: Result<Vec<u8>, _> = states.iter().map(|&state| u8::try_from(state)).collect();
        few.map_or_else(|_| Self::Many(states.into()), |few| Self::Few(few.into()))
    }

    fn unpack(&self, out: &mut Vec<State>) {
        match self {
            Self::One(state) => out.resize(out.len() + LAYER, *state),
            Self::Few(states) => out.extend(states.iter().map(|&state| State::from(state))),
            Self::Many(states) => out.extend_from_slice(states),
        }
    }
}

struct Ground {
    layers: Vec<Layer>,
    biomes: Vec<u16>,
    surfaces: [Vec<i32>; 6],
    top: i32,
}

impl Ground {
    fn pack(column: Column) -> Self {
        Self {
            layers: column.states.chunks(LAYER).map(Layer::pack).collect(),
            biomes: column.biomes,
            surfaces: column.surfaces,
            top: column.top,
        }
    }

    fn states(&self) -> Vec<State> {
        let mut states = Vec::with_capacity(self.layers.len() * LAYER);
        for layer in &self.layers {
            layer.unpack(&mut states);
        }
        states
    }

    fn unpack(&self) -> Column {
        Column {
            states: self.states(),
            biomes: self.biomes.clone(),
            surfaces: self.surfaces.clone(),
            top: self.top,
        }
    }
}

struct Kept<T> {
    found: HashMap<Chunk, (u64, Arc<T>)>,
    clock: u64,
    limit: usize,
}

impl<T> Kept<T> {
    fn new(limit: usize) -> Self {
        Self {
            found: HashMap::new(),
            clock: 0,
            limit,
        }
    }

    fn get(&mut self, at: Chunk) -> Option<Arc<T>> {
        self.clock += 1;
        let (used, value) = self.found.get_mut(&at)?;
        *used = self.clock;
        Some(value.clone())
    }

    fn insert(&mut self, at: Chunk, value: T) -> Arc<T> {
        self.clock += 1;
        let value = Arc::new(value);
        self.found.insert(at, (self.clock, value.clone()));
        value
    }

    /// When there are too many, the half that was not asked for the longest goes. Only between
    /// two chunks: one chunk asks for the same earlier ones again and again.
    fn trim(&mut self) {
        if self.found.len() <= self.limit {
            return;
        }
        let mut ages: Vec<u64> = self.found.values().map(|(used, _)| *used).collect();
        let middle = ages.len() / 2;
        let (_, &mut oldest, _) = ages.select_nth_unstable(middle);
        self.found.retain(|_, (used, _)| *used > oldest);
    }
}

struct Cache {
    grounds: Kept<Ground>,
    changes: Kept<Vec<Change>>,
}

/// Enough for the chunks around a walking player; what is missing is made again.
const KEPT_CHUNKS: usize = 1024;

/// The game draws at the same time, so at most half of the cores and never more than this.
const MOST_THREADS: usize = 8;

pub struct Finisher {
    decorator: Decorator,
    blocks: Blocks,
    bounds: (i32, i32),
    zoom_seed: i64,
    cache: Mutex<Cache>,
}

/// Makes the terrain of one chunk: everything that comes before the features.
pub type Terrain<'a> = &'a (dyn Fn(Chunk) -> RegionChunk + Sync);

impl Finisher {
    pub fn new(decorator: Decorator, blocks: Blocks, bounds: (i32, i32), zoom_seed: i64) -> Self {
        Self {
            decorator,
            blocks,
            bounds,
            zoom_seed,
            cache: Mutex::new(Cache {
                grounds: Kept::new(KEPT_CHUNKS),
                changes: Kept::new(KEPT_CHUNKS),
            }),
        }
    }

    /// Keeps about this many chunks between two calls. The blocks do not depend on it.
    pub fn keeping(mut self, chunks: usize) -> Self {
        let cache = self.cache.get_mut().unwrap_or_else(PoisonError::into_inner);
        cache.grounds.limit = chunks.max(1);
        cache.changes.limit = chunks.max(1);
        self
    }

    /// Empties the memory. The blocks do not depend on it.
    pub fn forget(&self) {
        let mut cache = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
        cache.grounds.found.clear();
        cache.changes.found.clear();
    }

    pub fn blocks(&self) -> &Blocks {
        &self.blocks
    }

    /// The blocks of a chunk after every decoration that reaches it.
    pub fn finish(&self, terrain: Terrain<'_>, at: Chunk) -> Result<Vec<State>, String> {
        let mut cache = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
        cache.grounds.trim();
        cache.changes.trim();
        self.prepare(&mut cache, terrain, at)?;
        let mut states = self.ground(&mut cache, terrain, at)?.states();
        let mut writers: Vec<Chunk> = around(at, 1).collect();
        writers.sort_by_key(|&chunk| turn(chunk));
        for writer in writers {
            let (dx, dz) = ((writer.0 - at.0) * 16, (writer.1 - at.1) * 16);
            for change in self.changes(&mut cache, terrain, writer)?.iter() {
                let (x, z) = (i32::from(change.x) + dx, i32::from(change.z) + dz);
                if (0..16).contains(&x) && (0..16).contains(&z) {
                    let y = i32::from(change.y) - self.bounds.0;
                    states[((y * 16 + z) * 16 + x) as usize] = change.state;
                }
            }
        }
        Ok(states)
    }

    /// Makes the terrain that [`Self::finish`] will ask for: for a lone chunk that is a lot, and
    /// every chunk of it stands for itself.
    fn prepare(&self, cache: &mut Cache, terrain: Terrain<'_>, at: Chunk) -> Result<(), String> {
        let mut open: Vec<Chunk> = around(at, 1).collect();
        let mut seen: HashSet<Chunk> = open.iter().copied().collect();
        let mut needed: HashSet<Chunk> = HashSet::from([at]);
        while let Some(chunk) = open.pop() {
            if cache.changes.found.contains_key(&chunk) {
                continue;
            }
            needed.extend(around(chunk, 1));
            let earlier = around(chunk, 2).filter(|&other| turn(other) < turn(chunk));
            open.extend(earlier.filter(|&other| seen.insert(other)));
        }
        needed.retain(|chunk| !cache.grounds.found.contains_key(chunk));
        let missing: Vec<Chunk> = needed.into_iter().collect();
        if missing.len() < 2 {
            return Ok(());
        }
        let next = AtomicUsize::new(0);
        let made = Mutex::new(Vec::with_capacity(missing.len()));
        let work = || {
            while let Some(&chunk) = missing.get(next.fetch_add(1, Ordering::Relaxed)) {
                let column = Column::new(&self.blocks, terrain(chunk), self.bounds);
                made.lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push((chunk, column.map(Ground::pack)));
            }
        };
        let cores = std::thread::available_parallelism().map_or(1, usize::from);
        std::thread::scope(|scope| {
            for _ in 1..(cores / 2).clamp(1, MOST_THREADS).min(missing.len()) {
                scope.spawn(work);
            }
            work();
        });
        for (chunk, ground) in made.into_inner().unwrap_or_else(PoisonError::into_inner) {
            cache.grounds.insert(chunk, ground?);
        }
        Ok(())
    }

    fn ground(
        &self,
        cache: &mut Cache,
        terrain: Terrain<'_>,
        at: Chunk,
    ) -> Result<Arc<Ground>, String> {
        if let Some(known) = cache.grounds.get(at) {
            return Ok(known);
        }
        let column = Column::new(&self.blocks, terrain(at), self.bounds)?;
        Ok(cache.grounds.insert(at, Ground::pack(column)))
    }

    fn changes(
        &self,
        cache: &mut Cache,
        terrain: Terrain<'_>,
        at: Chunk,
    ) -> Result<Arc<Vec<Change>>, String> {
        if let Some(known) = cache.changes.get(at) {
            return Ok(known);
        }
        let mut earlier: Vec<Chunk> = around(at, 2)
            .filter(|&chunk| turn(chunk) < turn(at))
            .collect();
        earlier.sort_by_key(|&chunk| turn(chunk));
        let earlier = earlier
            .into_iter()
            .map(|chunk| Ok((chunk, self.changes(cache, terrain, chunk)?)))
            .collect::<Result<Vec<_>, String>>()?;
        let columns = around(at, 1)
            .map(|chunk| Ok(self.ground(cache, terrain, chunk)?.unpack()))
            .collect::<Result<_, String>>()?;
        let low = (at.0 - 1, at.1 - 1);
        let mut region = Region::of_columns(low, (3, 3), self.bounds, self.zoom_seed, columns)?;
        for (chunk, changes) in &earlier {
            region.replay(&self.blocks, *chunk, changes);
        }
        region.start_record();
        self.decorator
            .decorate(&mut region, &self.blocks, at.0, at.1);
        Ok(cache.changes.insert(at, region.take_record()))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use serde_json::{Value, json};

    use super::super::data::FeatureData;
    use super::*;

    const BOUNDS: (i32, i32) = (-16, 64);

    /// Features that read what others wrote: overlapping ores, disks on any ground, and blocks
    /// that stand on the surface as the earlier ones left it.
    fn data() -> FeatureData {
        let mut data = FeatureData::default();
        let any = json!({"predicate_type": "minecraft:always_true"});
        let stone = json!({"predicate_type": "minecraft:block_match", "block": "stone"});
        let ore = |size: i32, target: &Value, name: &str| {
            json!({"type": "ore", "config": {
                "size": size,
                "discard_chance_on_air_exposure": 0.3,
                "targets": [{"target": target, "state": {"Name": name}}],
            }})
        };
        let simple = |name: &str| json!({"type": "simple_state_provider", "state": {"Name": name}});
        let features = [
            ("big", ore(64, &any, "test:big"), 2, None),
            ("small", ore(20, &stone, "test:small"), 9, None),
            (
                "disk",
                json!({"type": "disk", "config": {
                    "half_height": 2,
                    "radius": {"type": "uniform", "min_inclusive": 2, "max_inclusive": 8},
                    "state_provider": {"fallback": simple("test:disk"), "rules": []},
                    "target": {"type": "not", "predicate": {
                        "type": "matching_blocks", "blocks": "air"}},
                }}),
                3,
                Some("WORLD_SURFACE"),
            ),
            (
                "top",
                json!({"type": "simple_block", "config": {"to_place": simple("test:top")}}),
                40,
                Some("WORLD_SURFACE"),
            ),
        ];
        for (name, feature, count, surface) in features {
            let height = match surface {
                Some(kind) => json!({"type": "heightmap", "heightmap": kind}),
                None => json!({"type": "height_range", "height": {
                    "type": "uniform",
                    "min_inclusive": {"above_bottom": 0},
                    "max_inclusive": {"absolute": 24},
                }}),
            };
            data.configured.insert(format!("test:{name}"), feature);
            data.placed.insert(
                format!("test:{name}"),
                json!({"feature": format!("test:{name}"), "placement": [
                    {"type": "count", "count": count}, {"type": "in_square"}, height,
                ]}),
            );
        }
        let names = ["big", "small", "disk", "top"].map(|name| format!("test:{name}"));
        data.biomes.insert("test:here".into(), vec![names.to_vec()]);
        data
    }

    fn setup() -> (Decorator, Blocks, State) {
        let mut blocks = Blocks::new(HashMap::new());
        let stone = blocks.intern("minecraft:stone");
        let names = ["test:here".to_owned()];
        let decorator =
            Decorator::new(&data(), &mut blocks, 99, &names, &names).expect("decorator");
        assert!(
            decorator.unsupported().is_empty(),
            "{:?}",
            decorator.unsupported()
        );
        (decorator, blocks, stone)
    }

    fn terrain(stone: State) -> impl Fn(Chunk) -> RegionChunk + Sync {
        move |(cx, cz)| RegionChunk {
            states: (0..64 * 256)
                .map(|i| {
                    let (x, y, z) = (cx * 16 + i % 16, i / 256, cz * 16 + i / 16 % 16);
                    let top = 30 + (x * 5 + z * 3).rem_euclid(23) / 4;
                    if y < top { stone } else { Blocks::AIR }
                })
                .collect(),
            biomes: vec![0; 16 * 16],
        }
    }

    #[test]
    fn chunks_that_share_blocks_have_different_turns() {
        for at in around((0, 0), 4) {
            for other in around(at, 2).filter(|&other| other != at) {
                assert_ne!(turn(at), turn(other), "{at:?} {other:?}");
            }
        }
    }

    #[test]
    fn any_order_of_asking_gives_the_blocks_of_one_order_of_decorating() {
        let (decorator, blocks, stone) = setup();
        let terrain = terrain(stone);
        let wanted: Vec<Chunk> = around((0, 0), 2).collect();
        let (low, side) = ((-10, -10), 21);
        let chunks = (0..side * side)
            .map(|i| terrain((low.0 + i % side, low.1 + i / side)))
            .collect();
        let mut region =
            Region::new(low, (side, side), BOUNDS, 1, &blocks, chunks).expect("region");
        let mut decorated: Vec<Chunk> = around((0, 0), 9).collect();
        decorated.sort_by_key(|&chunk| turn(chunk));
        for (cx, cz) in decorated {
            decorator.decorate(&mut region, &blocks, cx, cz);
        }
        for state in ["test:big", "test:small", "test:disk", "test:top"] {
            let state = blocks.find(state).expect("state");
            assert!(region.chunk(0, 0).expect("chunk").contains(&state));
        }
        let check = |finisher: &Finisher, order: &mut dyn Iterator<Item = &Chunk>| {
            for &at in order {
                let ours = finisher.finish(&terrain, at).expect("chunk");
                assert!(region.chunk(at.0, at.1) == Some(&ours[..]), "{at:?}");
            }
        };
        for keep in [1, 40, 1024] {
            let (decorator, blocks, _) = setup();
            let finisher = Finisher::new(decorator, blocks, BOUNDS, 1).keeping(keep);
            finisher.finish(&terrain, (50, -70)).expect("far chunk");
            check(&finisher, &mut wanted.iter());
            check(&finisher, &mut wanted.iter().rev());
            check(&finisher, &mut wanted.iter().step_by(7));
        }
    }

    #[test]
    fn a_chunk_alone_decorates_each_neighbour_once() {
        let (decorator, blocks, stone) = setup();
        let finisher = Finisher::new(decorator, blocks, BOUNDS, 1).keeping(1);
        let made = AtomicUsize::new(0);
        let terrain = terrain(stone);
        let counted = |at| {
            made.fetch_add(1, Ordering::Relaxed);
            terrain(at)
        };
        finisher.finish(&counted, (0, 0)).expect("chunk");
        let cache = finisher.cache.lock().expect("cache");
        assert!(
            cache.changes.found.len() <= 52,
            "{}",
            cache.changes.found.len()
        );
        assert_eq!(made.load(Ordering::Relaxed), cache.grounds.found.len());
    }

    #[test]
    fn packed_layers_keep_their_states() {
        for kinds in [1usize, 5, 400] {
            let states: Vec<State> = (0..LAYER).map(|i| (i * 7 % kinds) as State).collect();
            let mut back = Vec::new();
            Layer::pack(&states).unpack(&mut back);
            assert_eq!(back, states);
        }
    }
}
