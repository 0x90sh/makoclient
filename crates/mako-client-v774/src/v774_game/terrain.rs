//! Builds the meshes of the sections that wait for one, nearest first, for a few milliseconds a
//! frame. A handful is built right here; a world that is loading is built on all cores.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError, mpsc};
use std::time::{Duration, Instant};

use mako_render::v774::{MesherV774, ModelSetV774};
use mako_render::{SectionMesh, TerrainSettings};
use mako_world::SectionPos;
use mako_world_v774::{BlockRegistry, World};

use super::dirty::DirtyQueue;

const BUDGET: Duration = Duration::from_millis(4);
/// The budget right after a join or a change of dimension, when most of the view is still empty.
/// It still fits a frame at 60 Hz.
const LOADING_BUDGET: Duration = Duration::from_millis(8);
const LOADING_TIME: Duration = Duration::from_secs(5);
/// Up to this many sections are built on the caller's thread: a block change is done faster than
/// other threads wake up.
const FEW: usize = 4;
const MAX_THREADS: usize = 8;
/// Finished meshes that may wait for their upload, for each thread.
const WAITING: usize = 4;

/// No column for this long means the server has sent the view.
const VIEW_COMPLETE: Duration = Duration::from_secs(1);

/// Logs how long the terrain takes to show after a join or a change of dimension.
#[derive(Default)]
pub struct LoadTimer {
    since: Option<Instant>,
    columns: usize,
    last_column: Option<Instant>,
    drawn: Option<Instant>,
}

impl LoadTimer {
    pub fn begin(&mut self, now: Instant) {
        *self = Self {
            since: Some(now),
            ..Self::default()
        };
    }

    /// How long the terrain may take in this frame.
    pub fn budget(&self) -> Duration {
        match self.since {
            Some(since) if since.elapsed() < LOADING_TIME => LOADING_BUDGET,
            _ => BUDGET,
        }
    }

    pub fn column(&mut self) {
        if self.since.is_some() {
            self.columns += 1;
            self.last_column = Some(Instant::now());
            self.drawn = None;
        }
    }

    /// `drawn`: no section waits for its mesh.
    pub fn frame(&mut self, now: Instant, drawn: bool) {
        let (Some(since), Some(last)) = (self.since, self.last_column) else {
            return;
        };
        if !drawn {
            self.drawn = None;
            return;
        }
        let done = *self.drawn.get_or_insert(now);
        if now.saturating_duration_since(last) >= VIEW_COMPLETE {
            log::info!(
                "terrain: {} columns came within {} ms and were drawn after {} ms",
                self.columns,
                last.saturating_duration_since(since).as_millis(),
                done.saturating_duration_since(since).as_millis()
            );
            self.since = None;
        }
    }
}

/// What a mesh is made from.
#[derive(Clone, Copy)]
pub struct Source<'a> {
    pub world: &'a World,
    pub registry: &'a BlockRegistry,
    pub models: &'a ModelSetV774,
}

pub struct TerrainMesher {
    settings: TerrainSettings,
    blend: u8,
    own: MesherV774,
    /// Started with the first world that loads.
    helpers: Option<Helpers>,
}

struct Helpers {
    pool: rayon::ThreadPool,
    meshers: Vec<MesherV774>,
}

impl TerrainMesher {
    pub fn new(settings: TerrainSettings, blend: u8) -> Self {
        Self {
            settings,
            blend,
            own: mesher(settings, blend),
            helpers: None,
        }
    }

    pub fn set_settings(&mut self, settings: TerrainSettings) {
        self.settings = settings;
        self.each(|mesher| mesher.set_settings(settings));
    }

    pub fn set_biome_blend(&mut self, blend: u8) {
        self.blend = blend;
        self.each(|mesher| mesher.set_biome_blend(blend));
    }

    fn each(&mut self, change: impl Fn(&mut MesherV774)) {
        change(&mut self.own);
        if let Some(helpers) = &mut self.helpers {
            helpers.meshers.iter_mut().for_each(change);
        }
    }

    /// Builds sections from `queue` until the frame's time is up and hands each mesh to `upload`,
    /// in the order of the queue.
    pub fn run(
        &mut self,
        queue: &mut DirtyQueue,
        source: Source<'_>,
        budget: Duration,
        upload: impl FnMut(SectionPos, &SectionMesh),
    ) {
        let until = Instant::now() + budget;
        if queue.len() <= FEW || self.start_helpers().is_none() {
            self.run_here(queue, source, upload, until);
        } else if let Some(helpers) = &mut self.helpers {
            helpers.run(&mut self.own, queue, source, upload, until);
        }
    }

    fn run_here(
        &mut self,
        queue: &mut DirtyQueue,
        source: Source<'_>,
        mut upload: impl FnMut(SectionPos, &SectionMesh),
        until: Instant,
    ) {
        while let Some(pos) = queue.pop() {
            upload(pos, &build(&mut self.own, source, pos));
            if Instant::now() >= until {
                break;
            }
        }
    }

    fn start_helpers(&mut self) -> Option<()> {
        if self.helpers.is_none() {
            let threads = mako_sysmem::background::budget().min(MAX_THREADS);
            if threads < 2 {
                return None;
            }
            let pool = rayon::ThreadPoolBuilder::new()
                .num_threads(threads)
                .thread_name(|index| format!("v774-mesh-{index}"))
                .build()
                .map_err(|error| log::warn!("terrain is built on one thread: {error}"))
                .ok()?;
            let meshers = (0..threads)
                .map(|_| mesher(self.settings, self.blend))
                .collect();
            self.helpers = Some(Helpers { pool, meshers });
        }
        Some(())
    }
}

fn mesher(settings: TerrainSettings, blend: u8) -> MesherV774 {
    let mut mesher = MesherV774::with_settings(settings);
    mesher.set_biome_blend(blend);
    mesher
}

fn build(mesher: &mut MesherV774, source: Source<'_>, pos: SectionPos) -> SectionMesh {
    mesher.mesh_section(source.world, source.registry, source.models, pos)
}

impl Helpers {
    /// The caller builds too: on a busy processor the helpers may not wake up in time.
    fn run(
        &mut self,
        own: &mut MesherV774,
        queue: &mut DirtyQueue,
        source: Source<'_>,
        mut upload: impl FnMut(SectionPos, &SectionMesh),
        until: Instant,
    ) {
        let threads = self.meshers.len();
        let queue = Mutex::new((0usize, queue));
        let next = || {
            let mut guard = queue.lock().unwrap_or_else(PoisonError::into_inner);
            let (taken, queue) = &mut *guard;
            let pos = queue.pop()?;
            *taken += 1;
            Some((*taken - 1, pos))
        };
        let uploaded = AtomicUsize::new(0);
        let (done, meshes) = mpsc::channel();
        self.pool.in_place_scope(|scope| {
            for mesher in &mut self.meshers {
                let (done, next, uploaded) = (done.clone(), &next, &uploaded);
                scope.spawn(move |_| {
                    while Instant::now() < until {
                        let Some((index, pos)) = next() else {
                            return;
                        };
                        let mesh = build(mesher, source, pos);
                        if done.send((index, pos, mesh)).is_err()
                            || index >= uploaded.load(Ordering::Relaxed) + threads * WAITING
                        {
                            return;
                        }
                    }
                });
            }
            drop(done);
            let mut early: Vec<(usize, SectionPos, SectionMesh)> = Vec::new();
            let mut hand_on = |mesh| {
                early.push(mesh);
                let mut turn = uploaded.load(Ordering::Relaxed);
                while let Some(at) = early.iter().position(|(index, ..)| *index == turn) {
                    let (_, pos, mesh) = early.swap_remove(at);
                    upload(pos, &mesh);
                    turn += 1;
                    uploaded.store(turn, Ordering::Relaxed);
                }
            };
            while let Some((index, pos)) = next() {
                hand_on((index, pos, build(own, source, pos)));
                meshes.try_iter().for_each(&mut hand_on);
                if Instant::now() >= until {
                    break;
                }
            }
            meshes.iter().for_each(&mut hand_on);
        });
    }
}

#[cfg(test)]
mod tests {
    use mako_integrated_server::v774::{FlatBlocks, ServerWorld};
    use mako_world_v774::Dimension;

    use super::*;

    const REPORT: &[u8] = br#"{
        "minecraft:air": {"states": [{"id": 0, "default": true}]},
        "minecraft:stone": {"states": [{"id": 1, "default": true}]}
    }"#;

    fn file(path: &str) -> Option<Vec<u8>> {
        let json = match path {
            "assets/minecraft/blockstates/stone.json" => {
                r#"{"variants": {"": {"model": "minecraft:block/stone"}}}"#
            }
            "assets/minecraft/models/block/stone.json" => {
                r##"{"textures": {"all": "minecraft:block/stone"}, "elements": [
                    {"from": [0, 0, 0], "to": [16, 16, 16], "faces": {
                        "up": {"texture": "#all", "cullface": "up"},
                        "north": {"texture": "#all", "cullface": "north"}}}]}"##
            }
            _ => return None,
        };
        Some(json.into())
    }

    fn waiting(world: &World) -> DirtyQueue {
        let mut queue = DirtyQueue::default();
        for (x, z) in world.column_positions() {
            for y in -4..20 {
                queue.insert(SectionPos { x, y, z });
            }
        }
        queue
    }

    #[test]
    fn helpers_build_the_same_meshes_in_the_same_order() {
        let registry = BlockRegistry::from_blocks_report(REPORT).unwrap();
        let models = ModelSetV774::build(&registry, &mut file);
        let blocks = FlatBlocks {
            bedrock: 1,
            dirt: 1,
            grass: 1,
            stone: 1,
        };
        let mut server = ServerWorld::flat(Dimension::OVERWORLD, blocks);
        let mut world = World::new(Dimension::OVERWORLD);
        for x in -3..=3 {
            for z in -3..=3 {
                world.load_chunk(&server.chunk_packet(x, z)).unwrap();
            }
        }
        let source = Source {
            world: &world,
            registry: &registry,
            models: &models,
        };
        let mut terrain = TerrainMesher::new(TerrainSettings::default(), 2);

        let mut expected = Vec::new();
        let mut queue = waiting(&world);
        while !queue.is_empty() {
            let upload = |pos, mesh: &SectionMesh| expected.push((pos, mesh.vertices.clone()));
            terrain.run_here(&mut queue, source, upload, Instant::now() + BUDGET);
        }
        assert_eq!(expected.len(), 49 * 24);
        assert!(expected.iter().any(|(_, vertices)| !vertices.is_empty()));

        let mut built = Vec::new();
        let mut queue = waiting(&world);
        while !queue.is_empty() {
            terrain.run(&mut queue, source, BUDGET, |pos, mesh| {
                built.push((pos, mesh.vertices.clone()));
            });
        }
        assert!(built == expected);
    }

    #[test]
    fn a_frame_without_time_left_still_builds() {
        let registry = BlockRegistry::from_blocks_report(REPORT).unwrap();
        let models = ModelSetV774::build(&registry, &mut file);
        let world = World::new(Dimension::OVERWORLD);
        let source = Source {
            world: &world,
            registry: &registry,
            models: &models,
        };
        let mut terrain = TerrainMesher::new(TerrainSettings::default(), 2);
        let mut queue = DirtyQueue::default();
        for y in 0..10 {
            queue.insert(SectionPos { x: 0, y, z: 0 });
        }
        let mut built = 0;
        terrain.run(&mut queue, source, Duration::ZERO, |_, _| built += 1);
        assert!(built > 0);
        assert_eq!(built + queue.len(), 10);
    }

    #[test]
    fn the_load_time_ends_once_no_more_columns_come() {
        let start = Instant::now();
        let mut timer = LoadTimer::default();
        assert_eq!(timer.budget(), BUDGET);
        timer.begin(start);
        assert_eq!(timer.budget(), LOADING_BUDGET);
        timer.column();
        timer.frame(Instant::now(), false);
        assert!(timer.drawn.is_none());
        timer.frame(Instant::now(), true);
        assert!(timer.drawn.is_some());
        timer.frame(Instant::now() + 2 * VIEW_COMPLETE, true);
        assert!(timer.since.is_none());
        assert_eq!(timer.budget(), BUDGET);
    }
}
