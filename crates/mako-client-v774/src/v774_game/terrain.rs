//! Builds the meshes of the sections that wait for one, nearest first, for a few milliseconds a
//! frame, on the caller's thread. While a world is loading, other threads help.

use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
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
/// Threads help no longer than this after a join, a change of dimension or a far teleport, however
/// slowly the world comes in.
const HELP_TIME: Duration = Duration::from_secs(30);
/// Coming this many columns further within a frame is a far teleport: most of the view is new.
const FAR: u32 = 8;
/// Up to this many sections are built on the caller's thread: a block change is done faster than
/// other threads wake up.
const FEW: usize = 4;
const MAX_THREADS: usize = 8;
/// Finished meshes that may wait for their upload, for each thread.
const WAITING: usize = 4;

/// No column for this long means the server has sent the view.
const VIEW_COMPLETE: Duration = Duration::from_secs(1);

/// Knows whether a world is loading, and logs how long its terrain takes to show.
#[derive(Default)]
pub struct LoadTimer {
    since: Option<Instant>,
    /// It began with a far teleport: no loading screen, so the frames keep their budget.
    teleport: bool,
    columns: usize,
    last_column: Option<Instant>,
    drawn: Option<Instant>,
    center: Option<(i32, i32)>,
}

impl LoadTimer {
    /// A join or a change of dimension.
    pub fn begin(&mut self, now: Instant) {
        *self = Self {
            since: Some(now),
            ..Self::default()
        };
    }

    /// The column the camera is in, every frame.
    pub fn center(&mut self, now: Instant, center: (i32, i32)) {
        let Some((x, z)) = self.center.replace(center) else {
            return;
        };
        let far = x.abs_diff(center.0).max(z.abs_diff(center.1)) >= FAR;
        if far && self.since.is_none() {
            *self = Self {
                since: Some(now),
                teleport: true,
                center: self.center,
                ..Self::default()
            };
        }
    }

    /// How long the terrain may take in this frame.
    pub fn budget(&self) -> Duration {
        match self.since {
            Some(since) if !self.teleport && since.elapsed() < LOADING_TIME => LOADING_BUDGET,
            _ => BUDGET,
        }
    }

    pub fn loading(&self) -> bool {
        self.since.is_some_and(|since| since.elapsed() < HELP_TIME)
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
        let Some(since) = self.since else {
            return;
        };
        // After a teleport into terrain that is there already no column comes.
        let Some(last) = self.last_column.or(self.teleport.then_some(since)) else {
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

/// What the meshes are made from. The world comes back unchanged.
pub struct Source<'a> {
    pub world: &'a mut World,
    pub registry: &'a Arc<BlockRegistry>,
    pub models: &'a Arc<ModelSetV774>,
}

pub struct TerrainMesher {
    settings: TerrainSettings,
    blend: u8,
    own: MesherV774,
    /// Started with the first world that loads.
    helpers: Option<Helpers>,
}

impl TerrainMesher {
    pub fn new(settings: TerrainSettings, blend: u8) -> Self {
        let mut own = MesherV774::with_settings(settings);
        own.set_biome_blend(blend);
        Self {
            settings,
            blend,
            own,
            helpers: None,
        }
    }

    pub fn set_settings(&mut self, settings: TerrainSettings) {
        self.settings = settings;
        self.own.set_settings(settings);
    }

    pub fn set_biome_blend(&mut self, blend: u8) {
        self.blend = blend;
        self.own.set_biome_blend(blend);
    }

    /// Builds sections from `queue` until the frame's time is up and hands each mesh to `upload`,
    /// in the order of the queue. Other threads help only while a world is `loading`: at the end
    /// the caller waits for the sections they have begun, which must not happen in a fight.
    pub fn run(
        &mut self,
        queue: &mut DirtyQueue,
        source: Source<'_>,
        budget: Duration,
        loading: bool,
        upload: impl FnMut(SectionPos, &SectionMesh),
    ) {
        let until = Instant::now() + budget;
        if loading && queue.len() > FEW && self.helpers.is_none() {
            self.helpers = Helpers::start();
        }
        match &self.helpers {
            Some(helpers) if loading && queue.len() > FEW => {
                let look = (self.settings, self.blend);
                helpers.run(&mut self.own, look, queue, source, until, upload);
            }
            _ => self.run_here(queue, source, until, upload),
        }
    }

    fn run_here(
        &mut self,
        queue: &mut DirtyQueue,
        source: Source<'_>,
        until: Instant,
        mut upload: impl FnMut(SectionPos, &SectionMesh),
    ) {
        while let Some(pos) = queue.pop() {
            let mesh = self
                .own
                .mesh_section(source.world, source.registry, source.models, pos);
            upload(pos, &mesh);
            if Instant::now() >= until {
                break;
            }
        }
    }
}

/// The number of a section in the order they left the queue, its place and its mesh.
type Built = (usize, SectionPos, SectionMesh);

/// The threads that help. A thread gets the world together with a section, so one that the system
/// has not given a turn yet has nothing the caller could wait for: when it wakes up after the
/// frame, there is no frame to work on.
struct Helpers {
    shared: Arc<Shared>,
    threads: usize,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    work: Condvar,
    finished: Condvar,
}

#[derive(Default)]
struct State {
    frame: Option<Frame>,
    /// Sections the threads have begun and not finished.
    begun: usize,
    done: Vec<Built>,
    closed: bool,
}

struct Frame {
    world: Arc<World>,
    registry: Arc<BlockRegistry>,
    models: Arc<ModelSetV774>,
    look: (TerrainSettings, u8),
    queue: DirtyQueue,
    until: Instant,
    taken: usize,
    uploaded: usize,
    /// Meshes that may be ahead of the upload.
    ahead: usize,
}

struct Job {
    index: usize,
    pos: SectionPos,
    world: Arc<World>,
    registry: Arc<BlockRegistry>,
    models: Arc<ModelSetV774>,
    look: (TerrainSettings, u8),
}

impl Frame {
    fn take(&mut self) -> Option<(usize, SectionPos)> {
        let pos = self.queue.pop()?;
        self.taken += 1;
        Some((self.taken - 1, pos))
    }

    fn job(&mut self) -> Option<Job> {
        if self.taken >= self.uploaded + self.ahead || Instant::now() >= self.until {
            return None;
        }
        let (index, pos) = self.take()?;
        Some(Job {
            index,
            pos,
            world: Arc::clone(&self.world),
            registry: Arc::clone(&self.registry),
            models: Arc::clone(&self.models),
            look: self.look,
        })
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The next section to help with; `None` when the threads are no longer needed.
    fn begin(&self) -> Option<Job> {
        let mut state = self.lock();
        loop {
            if state.closed {
                return None;
            }
            if let Some(job) = state.frame.as_mut().and_then(Frame::job) {
                state.begun += 1;
                return Some(job);
            }
            state = self
                .work
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// Takes the job, so that its world is back before the caller hears of it.
    fn finish(&self, job: Job, mesh: SectionMesh) {
        let (index, pos) = (job.index, job.pos);
        drop(job);
        let mut state = self.lock();
        state.begun -= 1;
        state.done.push((index, pos, mesh));
        self.finished.notify_one();
    }

    fn help(&self) {
        let mut mesher = MesherV774::with_settings(TerrainSettings::default());
        while let Some(job) = self.begin() {
            mesher.set_settings(job.look.0);
            mesher.set_biome_blend(job.look.1);
            let mesh = mesher.mesh_section(&job.world, &job.registry, &job.models, job.pos);
            self.finish(job, mesh);
        }
    }
}

impl Drop for Helpers {
    fn drop(&mut self) {
        self.shared.lock().closed = true;
        self.shared.work.notify_all();
    }
}

impl Helpers {
    fn start() -> Option<Self> {
        let threads = mako_sysmem::background::budget().min(MAX_THREADS);
        if threads < 2 {
            return None;
        }
        let shared = Arc::<Shared>::default();
        let mut started = 0;
        for index in 0..threads {
            let shared = Arc::clone(&shared);
            let thread = std::thread::Builder::new()
                .name(format!("v774-mesh-{index}"))
                .spawn(move || shared.help());
            match thread {
                Ok(_) => started += 1,
                Err(error) => log::warn!("a terrain thread did not start: {error}"),
            }
        }
        (started > 0).then_some(Self {
            shared,
            threads: started,
        })
    }

    fn run(
        &self,
        own: &mut MesherV774,
        look: (TerrainSettings, u8),
        queue: &mut DirtyQueue,
        source: Source<'_>,
        until: Instant,
        upload: impl FnMut(SectionPos, &SectionMesh),
    ) {
        let empty = World::new(source.world.dimension);
        let world = Arc::new(std::mem::replace(source.world, empty));
        let mut uploads = InOrder {
            early: Vec::new(),
            turn: 0,
            upload,
        };
        self.shared.lock().frame = Some(Frame {
            world: Arc::clone(&world),
            registry: Arc::clone(source.registry),
            models: Arc::clone(source.models),
            look,
            queue: std::mem::take(queue),
            until,
            taken: 0,
            uploaded: 0,
            ahead: self.threads * WAITING,
        });
        loop {
            let mut state = self.shared.lock();
            let done = std::mem::take(&mut state.done);
            let next = state.frame.as_mut().and_then(|frame| {
                frame.uploaded = uploads.turn;
                frame.take()
            });
            drop(state);
            self.shared.work.notify_all();
            done.into_iter().for_each(|mesh| uploads.add(mesh));
            // The caller builds too: on a busy processor the threads may not wake up in time.
            let Some((index, pos)) = next else {
                break;
            };
            let mesh = own.mesh_section(&world, source.registry, source.models, pos);
            uploads.add((index, pos, mesh));
            if Instant::now() >= until {
                break;
            }
        }
        let mut state = self.shared.lock();
        let frame = state.frame.take();
        while state.begun > 0 {
            state = self
                .shared
                .finished
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
        let done = std::mem::take(&mut state.done);
        drop(state);
        done.into_iter().for_each(|mesh| uploads.add(mesh));
        // Also drops the frame's hold on the world.
        *queue = frame.map(|frame| frame.queue).unwrap_or_default();
        *source.world = Arc::unwrap_or_clone(world);
    }
}

/// Hands the meshes on in the order their sections left the queue.
struct InOrder<U> {
    early: Vec<Built>,
    turn: usize,
    upload: U,
}

impl<U: FnMut(SectionPos, &SectionMesh)> InOrder<U> {
    fn add(&mut self, mesh: Built) {
        self.early.push(mesh);
        while let Some(at) = self
            .early
            .iter()
            .position(|(index, ..)| *index == self.turn)
        {
            let (_, pos, mesh) = self.early.swap_remove(at);
            (self.upload)(pos, &mesh);
            self.turn += 1;
        }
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

    struct Scene {
        world: World,
        registry: Arc<BlockRegistry>,
        models: Arc<ModelSetV774>,
    }

    impl Scene {
        fn new(radius: i32) -> Self {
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
            for x in -radius..=radius {
                for z in -radius..=radius {
                    world.load_chunk(&server.chunk_packet(x, z)).unwrap();
                }
            }
            Self {
                world,
                registry: Arc::new(registry),
                models: Arc::new(models),
            }
        }

        fn source(&mut self) -> Source<'_> {
            Source {
                world: &mut self.world,
                registry: &self.registry,
                models: &self.models,
            }
        }
    }

    fn terrain() -> TerrainMesher {
        TerrainMesher::new(TerrainSettings::default(), 2)
    }

    fn run_helpers(
        helpers: &Helpers,
        scene: &mut Scene,
        queue: &mut DirtyQueue,
        upload: impl FnMut(SectionPos, &SectionMesh),
    ) {
        let look = (TerrainSettings::default(), 2);
        let mut own = MesherV774::with_settings(look.0);
        helpers.run(
            &mut own,
            look,
            queue,
            scene.source(),
            Instant::now(),
            upload,
        );
    }

    #[test]
    fn helpers_build_the_same_meshes_in_the_same_order() {
        let mut scene = Scene::new(3);
        let mut terrain = terrain();
        let mut meshes = [Vec::new(), Vec::new()];
        for (loading, built) in [false, true].into_iter().zip(&mut meshes) {
            let mut queue = waiting(&scene.world);
            while !queue.is_empty() {
                terrain.run(&mut queue, scene.source(), BUDGET, loading, |pos, mesh| {
                    built.push((pos, mesh.vertices.clone()));
                });
            }
            assert_eq!(scene.world.column_positions().count(), 49);
        }
        let [alone, helped] = meshes;
        assert_eq!(alone.len(), 49 * 24);
        assert!(alone.iter().any(|(_, vertices)| !vertices.is_empty()));
        assert!(alone == helped);
    }

    #[test]
    fn a_frame_without_time_left_still_builds() {
        let mut scene = Scene::new(1);
        for loading in [false, true] {
            let mut queue = waiting(&scene.world);
            let all = queue.len();
            let mut built = 0;
            terrain().run(
                &mut queue,
                scene.source(),
                Duration::ZERO,
                loading,
                |_, _| built += 1,
            );
            assert!(built > 0);
            assert_eq!(built + queue.len(), all);
        }
    }

    #[test]
    fn no_thread_helps_once_the_world_is_there() {
        let mut scene = Scene::new(1);
        let mut terrain = terrain();
        let mut queue = waiting(&scene.world);
        terrain.run(&mut queue, scene.source(), BUDGET, false, |_, _| ());
        assert!(terrain.helpers.is_none());
    }

    #[test]
    fn a_thread_without_a_turn_holds_nothing_up() {
        let mut scene = Scene::new(1);
        // Threads the system never lets run.
        let helpers = Helpers {
            shared: Arc::default(),
            threads: 2,
        };
        let mut queue = waiting(&scene.world);
        let all = queue.len();
        let mut built = 0;
        run_helpers(&helpers, &mut scene, &mut queue, |_, _| built += 1);
        assert_eq!((built, queue.len()), (1, all - 1));
        assert_eq!(scene.world.column_positions().count(), 9);

        // One of them runs at last, after the frame: there is nothing for it.
        let shared = Arc::clone(&helpers.shared);
        let late = std::thread::spawn(move || shared.begin().is_none());
        std::thread::sleep(Duration::from_millis(20));
        assert_eq!(helpers.shared.lock().begun, 0);
        drop(helpers);
        assert!(late.join().unwrap());
    }

    #[test]
    fn a_section_a_thread_has_begun_is_waited_for() {
        let mut scene = Scene::new(1);
        let helpers = Helpers {
            shared: Arc::default(),
            threads: 2,
        };
        let shared = Arc::clone(&helpers.shared);
        let (begun, has_begun) = std::sync::mpsc::channel();
        let slow = std::thread::spawn(move || {
            let job = shared.begin().unwrap();
            begun.send(job.pos).unwrap();
            std::thread::sleep(Duration::from_millis(30));
            let mut mesher = MesherV774::with_settings(job.look.0);
            let mesh = mesher.mesh_section(&job.world, &job.registry, &job.models, job.pos);
            shared.finish(job, mesh);
        });
        let mut queue = waiting(&scene.world);
        let all = queue.len();
        let (mut built, mut theirs) = (Vec::new(), None);
        let look = (TerrainSettings::default(), 2);
        let mut own = MesherV774::with_settings(look.0);
        let until = Instant::now() + Duration::from_secs(5);
        helpers.run(
            &mut own,
            look,
            &mut queue,
            scene.source(),
            until,
            |pos, _| {
                // The caller's first section is not done before the thread has begun one.
                theirs.get_or_insert_with(|| has_begun.recv().unwrap());
                built.push(pos);
            },
        );
        slow.join().unwrap();
        assert!(built.contains(&theirs.unwrap()));
        assert_eq!((built.len(), queue.len()), (all, 0));
        assert_eq!(scene.world.column_positions().count(), 9);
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
        assert!(!timer.loading());
        assert_eq!(timer.budget(), BUDGET);
    }

    #[test]
    fn a_far_teleport_loads_a_world_too() {
        let start = Instant::now();
        let mut timer = LoadTimer::default();
        timer.center(start, (100, 100));
        timer.center(start, (100, 107));
        assert!(!timer.loading());
        timer.center(start, (92, 107));
        assert!(timer.loading());
        assert_eq!(timer.budget(), BUDGET);
        // Everything was there already.
        timer.frame(start + 2 * VIEW_COMPLETE, true);
        assert!(!timer.loading());

        // The way to the spawn point after a join does not start it again.
        timer.begin(start);
        timer.center(start, (0, 0));
        timer.center(start, (50, 0));
        assert_eq!(timer.budget(), LOADING_BUDGET);
    }
}
