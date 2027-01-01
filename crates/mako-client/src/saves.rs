use std::path::PathBuf;
use std::sync::mpsc::{Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use mako_integrated_server::{
    ChunkStore, PlayerBytes, PlayerData, PlayerState, SaveLock, SavedChunk, SavedTiles, Terrain,
    TileBytes, WorldMeta, copy_at_closing, copy_at_opening, write_chunks, write_meta,
};
use mako_world::{Column, World};

use crate::sandbox::column_from_chunk;

pub const AUTOSAVE_EVERY: Duration = Duration::from_secs(45);

pub fn saved_chunk(column: &Column) -> SavedChunk {
    let sections = (0u8..)
        .zip(&column.sections)
        .filter_map(|(y, section)| {
            let section = section.as_ref().filter(|section| !section.is_empty())?;
            Some((y, section.blocks_only()))
        })
        .collect();
    SavedChunk { sections }
}

pub fn column_from_saved(chunk: &SavedChunk) -> Column {
    let mut column = Column::empty();
    for (y, section) in &chunk.sections {
        if let Some(slot) = column.sections.get_mut(usize::from(*y)) {
            *slot = Some(section.clone());
        }
    }
    column
}

pub struct Carry<'a> {
    pub force: bool,
    pub evicted: Vec<(i32, i32, SavedChunk)>,
    pub mirror: &'a mut ChunkStore,
}

#[cfg(test)]
impl<'a> Carry<'a> {
    pub fn new(force: bool, mirror: &'a mut ChunkStore) -> Self {
        Self {
            force,
            evicted: Vec::new(),
            mirror,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayerSample {
    pub position: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub time_of_day: i64,
}

struct Job {
    meta: WorldMeta,
    player: PlayerData,
    tiles: SavedTiles,
    edits: Vec<(i32, i32, SavedChunk)>,
}

struct Writer {
    dir: PathBuf,
    terrain: Terrain,
    store: ChunkStore,
    unsaved: bool,
}

impl Writer {
    fn write(&mut self, job: Job) {
        for (cx, cz, chunk) in job.edits {
            let generated = saved_chunk(&column_from_chunk(&self.terrain.chunk(cx, cz)));
            self.unsaved |= if chunk == generated {
                self.store.remove(cx, cz)
            } else {
                self.store.insert(cx, cz, chunk)
            };
        }
        if self.unsaved {
            match write_chunks(&self.dir, &self.store) {
                Ok(()) => self.unsaved = false,
                Err(error) => log::warn!("cannot save the world chunks: {error}"),
            }
        }
        // If one of them is refused, neither is written: an item that moved between them would be lost.
        let files = PlayerBytes::new(&job.player)
            .and_then(|player| Ok((player, TileBytes::new(&job.tiles)?)));
        match files {
            Ok((player, tiles)) => {
                if let Err(error) = player.write(&self.dir) {
                    log::warn!("cannot save the player file: {error}");
                }
                if let Err(error) = tiles.write(&self.dir) {
                    log::warn!("cannot save the tile file: {error}");
                }
            }
            Err(error) => log::warn!("cannot save the player and the tile file: {error}"),
        }
        if let Err(error) = write_meta(&self.dir, &job.meta) {
            log::warn!("cannot save the world file: {error}");
        }
    }
}

pub struct WorldSave {
    dir: PathBuf,
    meta: WorldMeta,
    last: Option<(PlayerSample, PlayerData, SavedTiles)>,
    next_autosave: Instant,
    sender: Sender<Job>,
    worker: JoinHandle<()>,
}

impl WorldSave {
    pub fn start(
        dir: PathBuf,
        meta: WorldMeta,
        store: ChunkStore,
        lock: Option<SaveLock>,
        now: Instant,
    ) -> std::io::Result<Self> {
        let (sender, receiver) = channel::<Job>();
        let terrain = meta.terrain();
        let mut writer = Writer {
            dir: dir.clone(),
            terrain,
            store,
            unsaved: false,
        };
        let worker = std::thread::Builder::new()
            .name("mako-world-save".into())
            .spawn(move || {
                // Given back after the last write, not when the player leaves.
                let _lock = lock;
                copy_at_opening(&writer.dir);
                while let Ok(job) = receiver.recv() {
                    writer.write(job);
                }
                if writer.unsaved {
                    log::error!("the world closed with chunk edits that could not be saved");
                }
                // The files are read back for it, so the chunks in memory have to go first.
                let Writer { dir, .. } = writer;
                copy_at_closing(&dir);
            })?;
        Ok(Self {
            dir,
            meta,
            last: None,
            next_autosave: now + AUTOSAVE_EVERY,
            sender,
            worker,
        })
    }

    pub fn meta(&self) -> &WorldMeta {
        &self.meta
    }

    pub fn dir(&self) -> &std::path::Path {
        &self.dir
    }

    pub fn meta_mut(&mut self) -> &mut WorldMeta {
        &mut self.meta
    }

    pub fn autosave_due(&self, now: Instant) -> bool {
        now >= self.next_autosave
    }

    pub fn capture(
        &mut self,
        world: &mut World,
        sample: PlayerSample,
        (player, tiles): (PlayerData, SavedTiles),
        now_ms: i64,
        now: Instant,
        carry: Carry<'_>,
    ) -> bool {
        self.next_autosave = now + AUTOSAVE_EVERY;
        let Carry {
            force,
            evicted,
            mirror,
        } = carry;
        let mut edits = evicted;
        edits.extend(world.take_edited_columns().into_iter().filter_map(|pos| {
            let column = world.column(pos)?;
            Some((pos.x, pos.z, saved_chunk(column)))
        }));
        for (cx, cz, chunk) in &edits {
            mirror.insert(*cx, *cz, chunk.clone());
        }
        let state = (sample, player, tiles);
        if !force && edits.is_empty() && self.last.as_ref() == Some(&state) {
            return false;
        }
        let (sample, player, tiles) = state.clone();
        self.last = Some(state);
        self.meta.last_played = now_ms;
        self.meta.time_of_day = sample.time_of_day;
        self.meta.player = Some(PlayerState {
            x: sample.position[0],
            y: sample.position[1],
            z: sample.position[2],
            yaw: sample.yaw,
            pitch: sample.pitch,
        });
        self.sender
            .send(Job {
                meta: self.meta.clone(),
                player,
                tiles,
                edits,
            })
            .is_ok()
    }

    pub fn close(self) -> SaveFlush {
        drop(self.sender);
        SaveFlush(self.worker)
    }
}

pub struct SaveFlush(JoinHandle<()>);

impl SaveFlush {
    pub fn is_finished(&self) -> bool {
        self.0.is_finished()
    }

    pub fn wait(self) {
        if self.0.join().is_err() {
            log::warn!("the world save thread stopped unexpectedly");
        }
    }
}

#[cfg(test)]
mod tests {
    use mako_integrated_server::{
        GameMode, SaveError, SavedContainer, SavedSlot, SavedStack, Saves, read_player, read_tiles,
    };
    use mako_world::{BlockState, ColumnPos};

    use super::*;
    use crate::sandbox;

    const SEED: i64 = 777;

    fn sample() -> PlayerSample {
        PlayerSample {
            position: [8.5, 70.0, -3.5],
            yaw: 45.0,
            pitch: 10.0,
            time_of_day: 6000,
        }
    }

    fn world_with_saves() -> (tempfile::TempDir, Saves, String, WorldSave, World) {
        let dir = tempfile::tempdir().expect("temp dir");
        let saves = Saves::new(Some(dir.path().join("singleplayer")));
        let (folder, meta) = saves
            .create("Test", SEED, GameMode::Survival, 1_000)
            .expect("create");
        let path = saves.dir(&folder).expect("dir");
        let lock = saves.lock(&folder).expect("lock");
        let save = WorldSave::start(path, meta, ChunkStore::default(), lock, Instant::now())
            .expect("start");
        let (_, world, _) = sandbox::open(Terrain::new(SEED), ChunkStore::default(), None);
        (dir, saves, folder, save, world)
    }

    fn corner(world: &World) -> (i32, i32) {
        let (pos, _) = world
            .columns()
            .min_by_key(|(pos, _)| (pos.x, pos.z))
            .expect("a column");
        (pos.x * 16 + 1, pos.z * 16 + 2)
    }

    #[test]
    fn edits_survive_a_save_and_load() {
        let (_guard, saves, folder, mut save, mut world) = world_with_saves();
        let (x, z) = corner(&world);
        let stone = BlockState::new(1, 0);
        let glass = BlockState::new(20, 0);
        let top = (0..128)
            .rev()
            .find(|y| !world.block(x, *y, z).is_air())
            .expect("ground");
        world.set_block(x, 120, z, glass);
        world.set_block(x, top, z, BlockState::AIR);
        world.set_block(x, 3, z, stone);
        let before = (
            world.block(x, 120, z),
            world.block(x, top, z),
            world.block(x, 3, z),
        );
        assert!(save.capture(
            &mut world,
            sample(),
            (PlayerData::default(), SavedTiles::default()),
            2_000,
            Instant::now(),
            Carry::new(false, &mut ChunkStore::default())
        ));
        save.close().wait();

        let (meta, store) = saves.open(&folder).expect("open");
        assert_eq!(meta.last_played, 2_000);
        assert_eq!(meta.time_of_day, 6000);
        assert_eq!(meta.player.map(|p| p.x), Some(8.5));
        assert_eq!(store.len(), 1);
        let (_, loaded, _) = sandbox::open(meta.terrain(), store, None);
        assert_eq!(
            (
                loaded.block(x, 120, z),
                loaded.block(x, top, z),
                loaded.block(x, 3, z)
            ),
            before
        );
        assert_eq!(before.0, glass);
        assert!(before.1.is_air());
    }

    #[cfg(unix)]
    #[test]
    fn chunk_edits_are_written_by_the_next_save_after_a_failed_write() {
        use std::os::unix::fs::PermissionsExt;
        let (_guard, saves, folder, save, mut world) = world_with_saves();
        save.close().wait();
        let dir = saves.dir(&folder).expect("dir");
        let (meta, _) = saves.open(&folder).expect("open");
        let (x, z) = corner(&world);
        world.set_block(x, 120, z, BlockState::new(20, 0));
        let pos = world.take_edited_columns()[0];
        let chunk = saved_chunk(world.column(pos).expect("column"));
        let job = |edits| Job {
            meta: meta.clone(),
            player: PlayerData::default(),
            tiles: SavedTiles::default(),
            edits,
        };
        let mut writer = Writer {
            dir: dir.clone(),
            terrain: Terrain::new(SEED),
            store: ChunkStore::default(),
            unsaved: false,
        };
        let set_mode = |mode| {
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(mode)).expect("chmod")
        };
        set_mode(0o555);
        if std::fs::write(dir.join("probe"), b"").is_ok() {
            set_mode(0o755);
            return;
        }
        writer.write(job(vec![(pos.x, pos.z, chunk)]));
        set_mode(0o755);
        assert!(writer.unsaved);
        writer.write(job(Vec::new()));
        assert!(!writer.unsaved);
        let (_, store) = saves.open(&folder).expect("open");
        assert_eq!(store.len(), 1);
    }

    #[test]
    fn autosave_writes_nothing_when_nothing_changed() {
        let (_guard, saves, folder, mut save, mut world) = world_with_saves();
        let now = Instant::now();
        assert!(save.capture(
            &mut world,
            sample(),
            (PlayerData::default(), SavedTiles::default()),
            2_000,
            now,
            Carry::new(false, &mut ChunkStore::default())
        ));
        assert!(!save.capture(
            &mut world,
            sample(),
            (PlayerData::default(), SavedTiles::default()),
            3_000,
            now,
            Carry::new(false, &mut ChunkStore::default())
        ));
        assert!(!save.autosave_due(now));
        assert!(save.autosave_due(now + AUTOSAVE_EVERY));
        let mut moved = sample();
        moved.position[0] += 1.0;
        assert!(save.capture(
            &mut world,
            moved,
            (PlayerData::default(), SavedTiles::default()),
            4_000,
            now,
            Carry::new(false, &mut ChunkStore::default())
        ));
        assert!(!save.capture(
            &mut world,
            moved,
            (PlayerData::default(), SavedTiles::default()),
            5_000,
            now,
            Carry::new(false, &mut ChunkStore::default())
        ));
        assert!(save.capture(
            &mut world,
            moved,
            (PlayerData::default(), SavedTiles::default()),
            6_000,
            now,
            Carry::new(true, &mut ChunkStore::default())
        ));
        save.close().wait();
        let (meta, store) = saves.open(&folder).expect("open");
        assert_eq!(meta.last_played, 6_000);
        assert!(store.is_empty());
        assert!(!saves.dir(&folder).expect("dir").join("chunks.bin").exists());
    }

    #[test]
    fn a_world_is_open_in_one_game_until_its_last_write_is_done() {
        let (_guard, saves, folder, mut save, mut world) = world_with_saves();
        let locked = |result| matches!(result, Err(SaveError::Locked));
        assert!(locked(saves.lock(&folder).map(drop)));
        assert!(locked(saves.edit(
            &folder,
            "Other",
            GameMode::Creative.into()
        )));
        assert!(locked(saves.delete(&folder)));
        save.capture(
            &mut world,
            sample(),
            (PlayerData::default(), SavedTiles::default()),
            2_000,
            Instant::now(),
            Carry::new(true, &mut ChunkStore::default()),
        );
        save.close().wait();
        let again = saves.lock(&folder).expect("lock");
        assert!(again.is_some());
        drop(again);
        assert_eq!(saves.open(&folder).expect("open").0.last_played, 2_000);
        saves.delete(&folder).expect("delete");
    }

    #[test]
    fn undoing_an_edit_drops_the_chunk_from_the_save() {
        let (_guard, saves, folder, mut save, mut world) = world_with_saves();
        let (x, z) = corner(&world);
        let original = world.block(x, 120, z);
        world.set_block(x, 120, z, BlockState::new(20, 0));
        assert!(save.capture(
            &mut world,
            sample(),
            (PlayerData::default(), SavedTiles::default()),
            2_000,
            Instant::now(),
            Carry::new(false, &mut ChunkStore::default())
        ));
        world.set_block(x, 120, z, original);
        assert!(save.capture(
            &mut world,
            sample(),
            (PlayerData::default(), SavedTiles::default()),
            3_000,
            Instant::now(),
            Carry::new(false, &mut ChunkStore::default())
        ));
        save.close().wait();
        let (_, store) = saves.open(&folder).expect("open");
        assert!(store.is_empty());
    }

    #[test]
    fn a_save_from_a_long_walk_loads_where_the_player_stood() {
        let terrain = Terrain::new(SEED);
        let spawn = terrain.spawn_pos();
        let mut store = ChunkStore::default();
        let cx = (spawn[0] as i32).div_euclid(16) + 12;
        let cz = (spawn[2] as i32).div_euclid(16);
        let mut chunk = saved_chunk(&column_from_chunk(&terrain.chunk(cx, cz)));
        chunk.sections.clear();
        store.insert(cx, cz, chunk);
        let start = [f64::from(cx * 16 + 8), 90.0, f64::from(cz * 16 + 8)];
        let (_, world, at) = sandbox::open(terrain, store, Some(start));
        assert_eq!(at, start);
        assert!(world.column(ColumnPos { x: cx, z: cz }).is_some());
        assert!(world.block(cx * 16 + 8, 60, cz * 16 + 8).is_air());
        let far = [spawn[0] + 100_000.0, 70.0, spawn[2]];
        let (_, world, back) = sandbox::open(terrain, ChunkStore::default(), Some(far));
        assert_eq!(back, far);
        let far_column = ColumnPos {
            x: (far[0] as i32).div_euclid(16),
            z: (far[2] as i32).div_euclid(16),
        };
        assert!(world.column(far_column).is_some());
    }

    #[test]
    fn an_item_moved_into_chests_too_large_to_save_is_still_with_the_player() {
        let (_guard, saves, folder, mut save, mut world) = world_with_saves();
        let item = |slot, item, tag: Option<&String>| SavedSlot {
            slot,
            stack: SavedStack {
                item,
                count: 1,
                tag: tag.cloned(),
                ..SavedStack::default()
            },
        };
        let holding = PlayerData {
            inventory: vec![item(36, 264, None)],
            ..PlayerData::default()
        };
        let text = "A".repeat(40_000);
        let mut chests: Vec<SavedContainer> = (0..130)
            .map(|x| SavedContainer {
                position: [x, 64, 0],
                slots: (0..27).map(|slot| item(slot, 387, Some(&text))).collect(),
            })
            .collect();
        chests[0].slots[0] = item(0, 264, None);
        let stored = SavedTiles {
            chests,
            ..SavedTiles::default()
        };
        let moments = [
            (holding, SavedTiles::default()),
            (PlayerData::default(), stored),
        ];
        for moment in &moments {
            save.capture(
                &mut world,
                sample(),
                moment.clone(),
                2_000,
                Instant::now(),
                Carry::new(true, &mut ChunkStore::default()),
            );
        }
        save.close().wait();
        let dir = saves.dir(&folder).expect("dir");
        let player = read_player(&dir).expect("the player opens");
        let tiles = read_tiles(&dir).expect("the chests open");
        assert!(
            moments.contains(&(player, tiles)),
            "the player and the chests are from different moments"
        );
    }

    const FILES: [&str; 4] = ["world.json", "chunks.bin", "tiles.json", "player.json"];

    fn older(dir: &std::path::Path, file: &str) -> PathBuf {
        dir.join(format!("{file}.old"))
    }

    /// A block, an item and a chest, so that the world has all four files.
    fn save_everything(save: &mut WorldSave, world: &mut World, now_ms: i64) {
        let (x, z) = corner(world);
        world.set_block(x, 120, z, BlockState::new(20, 0));
        let slot = SavedSlot {
            slot: 9,
            stack: SavedStack {
                item: 264,
                count: 1,
                ..SavedStack::default()
            },
        };
        let player = PlayerData {
            inventory: vec![slot.clone()],
            ..PlayerData::default()
        };
        let tiles = SavedTiles {
            chests: vec![SavedContainer {
                position: [x, 64, z],
                slots: vec![slot],
            }],
            ..SavedTiles::default()
        };
        save.capture(
            world,
            sample(),
            (player, tiles),
            now_ms,
            Instant::now(),
            Carry::new(true, &mut ChunkStore::default()),
        );
    }

    fn start_again(saves: &Saves, folder: &str) -> WorldSave {
        let (meta, store) = saves.open(folder).expect("open");
        let lock = saves.lock(folder).expect("lock");
        let dir = saves.dir(folder).expect("dir");
        WorldSave::start(dir, meta, store, lock, Instant::now()).expect("start")
    }

    #[test]
    fn closing_a_world_leaves_an_older_copy_of_every_file() {
        let (_guard, saves, folder, mut save, mut world) = world_with_saves();
        save_everything(&mut save, &mut world, 2_000);
        save.close().wait();
        let dir = saves.dir(&folder).expect("dir");
        for file in FILES {
            let copy = std::fs::read(older(&dir, file))
                .unwrap_or_else(|error| panic!("no older copy of {file}: {error}"));
            let now = std::fs::read(dir.join(file)).expect("the file");
            assert!(copy == now, "{file}");
        }
    }

    #[test]
    fn a_world_from_before_the_copies_gets_them_when_it_is_opened() {
        let (_guard, saves, folder, mut save, mut world) = world_with_saves();
        save_everything(&mut save, &mut world, 2_000);
        save.close().wait();
        let dir = saves.dir(&folder).expect("dir");
        for file in FILES {
            let _ = std::fs::remove_file(older(&dir, file));
        }
        let before = FILES.map(|file| std::fs::read(dir.join(file)).expect("the file"));
        let save = start_again(&saves, &folder);
        let deadline = Instant::now() + Duration::from_secs(10);
        while FILES.iter().any(|file| !older(&dir, file).exists()) {
            assert!(
                Instant::now() < deadline,
                "a world that is open has no older copy"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        save.close().wait();
        for (file, before) in FILES.iter().zip(before) {
            let copy = std::fs::read(older(&dir, file)).expect("the copy");
            assert!(copy == before, "{file}");
        }
    }

    #[test]
    fn a_file_damaged_while_the_world_is_open_never_replaces_the_good_copy() {
        for damaged in FILES {
            let (_guard, saves, folder, mut save, mut world) = world_with_saves();
            save_everything(&mut save, &mut world, 2_000);
            save.close().wait();
            let dir = saves.dir(&folder).expect("dir");
            let good = std::fs::read(older(&dir, damaged))
                .unwrap_or_else(|error| panic!("no older copy of {damaged}: {error}"));

            let mut save = start_again(&saves, &folder);
            save_everything(&mut save, &mut world, 3_000);
            let written = || {
                mako_integrated_server::read_meta(&dir).is_ok_and(|meta| meta.last_played == 3_000)
            };
            let deadline = Instant::now() + Duration::from_secs(10);
            while !written() {
                assert!(Instant::now() < deadline, "the save never came");
                std::thread::sleep(Duration::from_millis(10));
            }
            std::fs::write(dir.join(damaged), b"rubbish").expect("damage");
            save.close().wait();
            let copy = std::fs::read(older(&dir, damaged)).expect("the copy");
            assert!(copy != b"rubbish", "{damaged}");
            if damaged != "world.json" {
                assert!(copy == good, "{damaged}");
            }
        }
    }

    /// Nobody can write `file` while a folder has the name of its temporary file.
    fn block(dir: &std::path::Path, file: &str) -> PathBuf {
        let blocked = dir.join(format!("{file}.tmp"));
        std::fs::create_dir(&blocked).expect("block");
        blocked
    }

    fn holds_the_diamond(dir: &std::path::Path) -> bool {
        read_player(dir).is_ok_and(|player| player.inventory.iter().any(|s| s.stack.item == 264))
    }

    #[test]
    fn a_save_that_failed_is_tried_again_without_a_new_change() {
        let (_guard, saves, folder, mut save, mut world) = world_with_saves();
        let dir = saves.dir(&folder).expect("dir");
        let blocked = block(&dir, "player.json");
        save_everything(&mut save, &mut world, 2_000);
        let deadline = Instant::now() + Duration::from_secs(10);
        while read_tiles(&dir).is_ok_and(|tiles| tiles.chests.is_empty()) {
            assert!(Instant::now() < deadline, "the other files never came");
            std::thread::sleep(Duration::from_millis(10));
        }
        std::thread::sleep(Duration::from_millis(200));
        std::fs::remove_dir(&blocked).expect("unblock");
        let deadline = Instant::now() + Duration::from_secs(15);
        while !holds_the_diamond(&dir) {
            assert!(Instant::now() < deadline, "the save was never tried again");
            std::thread::sleep(Duration::from_millis(20));
        }
        save.close().wait();
    }

    #[test]
    fn the_last_save_waits_for_a_file_that_is_held_for_a_moment() {
        let (_guard, saves, folder, mut save, mut world) = world_with_saves();
        let dir = saves.dir(&folder).expect("dir");
        let blocked = FILES.map(|file| block(&dir, file));
        save_everything(&mut save, &mut world, 2_000);
        let flush = save.close();
        std::thread::sleep(Duration::from_millis(1_500));
        for blocked in blocked {
            std::fs::remove_dir(blocked).expect("unblock");
        }
        flush.wait();
        let (meta, store) = saves.open(&folder).expect("open");
        assert_eq!(meta.last_played, 2_000, "the last save is lost");
        assert_eq!(store.len(), 1);
        assert!(holds_the_diamond(&dir));
        assert_eq!(read_tiles(&dir).expect("tiles").chests.len(), 1);
    }

    /// Runs in a process of its own: hands a large save over and ends the way `how` says.
    fn end_while_saving(how: &str, root: &std::path::Path) -> ! {
        let saves = Saves::new(Some(root.join("singleplayer")));
        let (folder, meta) = saves
            .create("Test", SEED, GameMode::Survival, 1_000)
            .expect("create");
        let dir = saves.dir(&folder).expect("dir");
        let mut save = WorldSave::start(dir, meta, ChunkStore::default(), None, Instant::now())
            .expect("start");
        let glass = mako_world::Section::pack(&[BlockState::new(20, 0); 4096]);
        let sections: Vec<_> = (0..16).map(|y| (y, glass.clone())).collect();
        let chunk = SavedChunk { sections };
        let mut mirror = ChunkStore::default();
        let mut carry = Carry::new(true, &mut mirror);
        carry.evicted = (0..1_500).map(|cx| (cx, 0, chunk.clone())).collect();
        let state = (PlayerData::default(), SavedTiles::default());
        save.capture(
            &mut World::new(),
            sample(),
            state,
            9_000,
            Instant::now(),
            carry,
        );
        match how {
            "device" => {
                crate::crash::test_device_lost("test");
                save.close().wait();
            }
            _ => {
                crate::crash::test_install(root.join("crash-reports"));
                let _ = std::panic::catch_unwind(|| {
                    panic!("test");
                });
            }
        }
        std::process::exit(101);
    }

    fn a_save_in_hand_survives(how: &str, test: &str) {
        const HOW: &str = "MAKO_TEST_END_WHILE_SAVING";
        if std::env::var(HOW).is_ok_and(|asked| asked == how) {
            let root = std::env::var_os("MAKO_CONFIG_DIR").expect("the folder");
            end_while_saving(how, std::path::Path::new(&root));
        }
        let root = tempfile::tempdir().expect("temp dir");
        let output = std::process::Command::new(std::env::current_exe().expect("this test"))
            .args(["--exact", test, "--nocapture"])
            .env(HOW, how)
            .env("MAKO_CONFIG_DIR", root.path())
            .output()
            .expect("the child");
        let log = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(101), "{log}");
        let saves = Saves::new(Some(root.path().join("singleplayer")));
        let (meta, store) = saves.open("Test").expect("open");
        assert_eq!(
            (meta.last_played, store.len()),
            (9_000, 1_500),
            "the save that was handed over is lost"
        );
    }

    #[test]
    fn a_lost_graphics_device_lets_a_running_save_finish() {
        a_save_in_hand_survives(
            "device",
            "saves::tests::a_lost_graphics_device_lets_a_running_save_finish",
        );
    }

    #[test]
    fn a_crash_lets_a_running_save_finish() {
        a_save_in_hand_survives("panic", "saves::tests::a_crash_lets_a_running_save_finish");
    }
}
