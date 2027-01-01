//! Files that cannot be written for a while. A folder with the name of the temporary file, with
//! something in it, stands for what holds them.

use std::path::{Path, PathBuf};

use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::play::clientbound::SystemChat;

use super::super::guests::Guest as Known;
use super::super::save::{SavesV774, WorldMetaV774, read_meta};
use super::hostile_tests::{OWNER, Server, command, config, stones};
use super::unsaved::{Unsaved, WorldFile, close};
use super::*;
use crate::failed_saves::{FIRST_RETRY, LastSave, NEXT_RETRY, UnsavedWorld, told, unsaved_worlds};
use crate::save::GameMode;

const GUEST: u64 = 2;

struct Place {
    _temp: tempfile::TempDir,
    saves: SavesV774,
    folder: String,
    dir: PathBuf,
}

impl Place {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let saves = SavesV774::new(Some(temp.path().join("saves")));
        let (folder, _) = saves
            .create("Home", 0, GameMode::Survival, WorldTypeV774::Flat, 5)
            .unwrap();
        Self {
            dir: saves.dir(&folder).unwrap(),
            _temp: temp,
            saves,
            folder,
        }
    }

    fn target(&self) -> Result<SaveTarget, SaveError> {
        let config = config();
        self.saves
            .open_locked(&self.folder, config.blocks, config.items)
    }

    fn server(&self) -> Server {
        let mut server = Server::new(config());
        server.state.save = Some(self.target().unwrap());
        server
    }

    fn hold(&self, file: &str) {
        std::fs::create_dir_all(self.dir.join(format!("{file}.tmp")).join("held")).unwrap();
    }

    fn release(&self, file: &str) {
        std::fs::remove_dir_all(self.dir.join(format!("{file}.tmp"))).unwrap();
    }

    fn listed(&self) -> Option<UnsavedWorld> {
        let mut worlds = unsaved_worlds().into_iter();
        worlds.find(|world| world.dir == self.dir)
    }

    fn wait_for(&self, state: LastSave) {
        let until = Instant::now() + NEXT_RETRY * 3;
        while self.listed().is_none_or(|world| world.state != state) {
            assert!(Instant::now() < until, "{:?}", self.listed());
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Closes the world as the thread of the server does.
    fn close(&self, state: State) -> Option<SaveError> {
        let (answer, saved) = crossbeam_channel::bounded(1);
        let (save, error) = (state.save, state.save_error);
        std::thread::spawn(move || close(save, error, &answer));
        saved.recv().unwrap()
    }
}

/// The lines of Mako among what a player got.
fn lines(got: &Receiver<Vec<u8>>) -> Vec<String> {
    let text = |part: &Nbt| match part.get("text") {
        Some(Nbt::String(text)) => text.clone(),
        _ => String::new(),
    };
    got.try_iter()
        .filter(|payload| packet_id(payload).is_ok_and(|id| id == SystemChat::ID))
        .filter_map(
            |payload| match SystemChat::decode(&payload).ok()?.content.get("extra")? {
                Nbt::List(parts) => Some(parts.iter().map(text).collect::<String>()),
                _ => None,
            },
        )
        .filter(|line| line.starts_with("[Mako]"))
        .collect()
}

/// Lets the first try after a failed save pass.
fn first_try(server: &mut Server) {
    std::thread::sleep(FIRST_RETRY + Duration::from_millis(50));
    server.state.rest();
}

/// Lets the time until the next try pass.
fn later(server: &mut Server) {
    let until = Instant::now() + NEXT_RETRY + Duration::from_secs(1);
    while Instant::now() < until && !server.state.save.as_ref().unwrap().unsaved.is_empty() {
        server.state.rest();
        std::thread::sleep(Duration::from_millis(20));
    }
    server.state.rest();
}

#[test]
fn a_guest_who_comes_back_before_the_file_is_written_has_everything() {
    let place = Place::new();
    let mut server = place.server();
    let known = || Known::new("Guest".into(), None);
    let survival = PlayerMode::Survival;
    let first = server.guest_known(known(), GUEST, survival, false);
    server.send(OWNER, &command("give Guest minecraft:stone 3"));
    server.state.handle(Inbound::Close(GUEST));
    drop(first);
    // The good file has three, and five more came into the one that cannot be written.
    let second = server.guest_known(known(), GUEST + 1, survival, false);
    assert_eq!(stones(&server, GUEST + 1), 3);
    server.send(OWNER, &command("give Guest minecraft:stone 5"));
    let file = server.session(GUEST + 1).file();
    let file = format!("players/{file:032x}.json");
    place.hold(&file);
    server.state.handle(Inbound::Close(GUEST + 1));
    drop(second);
    assert!(server.state.save_error.is_some());

    let third = server.guest_known(known(), GUEST + 2, survival, false);
    assert_eq!(stones(&server, GUEST + 2), 8, "the old file is the answer");
    server.owner.try_iter().for_each(drop);
    server.state.rest();
    assert!(lines(&server.owner).is_empty(), "it can work in a moment");
    first_try(&mut server);
    assert_eq!(lines(&server.owner).len(), 1);
    server.send(OWNER, &command("give Guest minecraft:stone 1"));
    server.state.handle(Inbound::Close(GUEST + 2));
    server.state.rest();
    assert!(lines(&server.owner).is_empty(), "told once");
    place.release(&file);
    later(&mut server);
    assert_eq!(lines(&server.owner), ["[Mako] This world is saved again."]);
    assert!(lines(&third.rx).is_empty(), "a guest can do nothing");
    let last = server.guest_known(known(), GUEST + 3, survival, false);
    assert_eq!(stones(&server, GUEST + 3), 9);
    drop((third, last));
}

/// A virus scanner holds a file for a moment.
#[test]
fn a_save_that_works_a_second_later_costs_no_line() {
    let place = Place::new();
    let mut server = place.server();
    server.owner.try_iter().for_each(drop);
    place.hold("world.json");
    server.state.save_all();
    server.state.rest();
    place.release("world.json");
    first_try(&mut server);
    assert!(server.state.save_error.is_none());
    server.state.rest();
    assert!(lines(&server.owner).is_empty());
}

#[test]
fn a_save_is_tried_again_after_one_second_and_then_every_five() {
    let place = Place::new();
    let mut server = place.server();
    let next = |server: &Server| server.state.save.as_ref().unwrap().unsaved.next_try();
    place.hold("world.json");
    server.state.save_all();
    let first = next(&server).unwrap();
    assert!(first <= FIRST_RETRY && !first.is_zero(), "{first:?}");
    first_try(&mut server);
    assert!(next(&server).unwrap() > NEXT_RETRY / 2);
    server.state.save_all();
    assert!(next(&server).unwrap() > NEXT_RETRY / 2);
}

#[test]
fn a_closed_world_is_tried_again_after_one_second_and_then_every_five() {
    let place = Place::new();
    let mut server = place.server();
    place.hold("world.json");
    server.state.handle(Inbound::Shutdown);
    assert!(place.close(server.state).is_some());
    std::thread::sleep(FIRST_RETRY + Duration::from_millis(700));
    place.release("world.json");
    std::thread::sleep(FIRST_RETRY * 2);
    assert_eq!(place.listed().unwrap().state, LastSave::Trying);
    place.wait_for(LastSave::Saved);
}

/// Fresh content for one file alone would not fit the others.
#[test]
fn only_the_file_that_failed_is_written_again_and_with_what_it_was_to_hold() {
    let place = Place::new();
    let mut server = place.server();
    place.hold("world.json");
    server.state.time_of_day = 100;
    server.state.save_all();
    let others = || {
        let files = std::fs::read_dir(&place.dir).unwrap().flatten();
        let files = files.filter(|file| file.path().is_file());
        let times = files.map(|file| (file.file_name(), file.metadata().unwrap().modified()));
        let mut times: Vec<_> = times.map(|(name, time)| (name, time.unwrap())).collect();
        times.sort();
        times.retain(|(name, _)| name != "world.json" && name != "session.lock");
        times
    };
    let before = others();
    assert!(!before.is_empty());
    server.state.time_of_day = 200;
    place.release("world.json");
    later(&mut server);
    assert!(server.state.save_error.is_none());
    assert_eq!(read_meta(&place.dir).unwrap().time_of_day, 100);
    assert_eq!(others(), before);

    place.hold("world.json");
    server.state.save_all();
    server.state.time_of_day = 300;
    place.release("world.json");
    server.state.save_all();
    later(&mut server);
    assert_eq!(read_meta(&place.dir).unwrap().time_of_day, 300);
}

#[test]
fn the_owner_hears_of_the_map_file_and_also_when_they_come_later() {
    let place = Place::new();
    let mut server = place.server();
    server.state.config.maps.lock().unwrap().zoom_out(0);
    place.hold("maps.json");
    server.state.save_all();
    assert!(server.state.save_error.is_some(), "the map ids are lost");
    let peer = server.state.peers.remove(&OWNER).unwrap();
    server.owner.try_iter().for_each(drop);
    first_try(&mut server);
    server.state.peers.insert(OWNER, peer);
    server.state.rest();
    let told = lines(&server.owner);
    assert!(
        told.len() == 1 && told[0].starts_with("[Mako] This world could not be saved: "),
        "{told:?}"
    );
    place.release("maps.json");
    later(&mut server);
    assert_eq!(lines(&server.owner), ["[Mako] This world is saved again."]);
    assert!(place.dir.join("maps.json").exists());
}

/// The world that is in the folder now is not the one that the old files belong to.
#[test]
fn a_deleted_world_is_not_written_into_the_next_one_with_its_folder() {
    for again in [false, true] {
        let place = Place::new();
        let mut server = place.server();
        server.state.world.set_block(0, 70, 0, 1);
        place.hold("chunks.bin");
        server.state.handle(Inbound::Shutdown);
        assert!(place.close(server.state).is_some());
        assert!(matches!(place.target(), Err(SaveError::Locked)));
        let listed = place.listed().unwrap();
        assert!(listed.notice().starts_with("'Home' could not be saved: "));
        assert!(listed.notice().ends_with(". Mako keeps trying."));
        // Another window of Mako can do that.
        place.saves.delete(&place.folder).unwrap();
        if again {
            let (folder, _) = place
                .saves
                .create("Home", 0, GameMode::Creative, WorldTypeV774::Flat, 6)
                .unwrap();
            assert_eq!(folder, place.folder);
        }
        place.wait_for(LastSave::Overtaken);
        assert!(
            place.listed().unwrap().notice().starts_with(
                "'Home' was changed or deleted by something else before it was saved. "
            )
        );
        assert_eq!(place.dir.exists(), again);
        assert!(!place.dir.join("chunks.bin").exists());
        told(&place.listed().unwrap());
        assert!(place.listed().is_none());
    }
}

/// What can never be written must not keep the world locked.
#[test]
fn a_world_with_a_file_that_is_too_large_can_be_opened_again() {
    let place = Place::new();
    let mut server = place.server();
    let file = || {
        let path = place.dir.join("containers.json");
        WorldFile::new(path, "container file", Ok(vec![b' '; 9])).at_most(8)
    };
    let save = server.state.save.as_mut().unwrap();
    save.unsaved.write(file());
    server.state.save_error = save.unsaved.finish();
    assert!(place.close(server.state).is_some());
    assert!(place.target().is_ok());
    assert_eq!(
        place.listed().unwrap().notice(),
        "'Home' could not be saved: the container file would be too large."
    );

    let mut server = place.server();
    place.hold("world.json");
    let save = server.state.save.as_mut().unwrap();
    save.unsaved.write(file());
    save.unsaved
        .write(super::super::save::meta_file(&place.dir, &save.meta));
    server.state.save_error = save.unsaved.finish();
    assert!(place.close(server.state).is_some());
    assert!(matches!(place.target(), Err(SaveError::Locked)));
    place.release("world.json");
    place.wait_for(LastSave::GivenUp);
    assert!(place.target().is_ok());
}

/// The folder of the saves under another path, as the letter of a drive is. Gone with `unlink`.
fn link(link: &Path, to: &Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(to, link).unwrap();
    #[cfg(windows)]
    {
        let mut command = std::process::Command::new("cmd");
        command.args(["/c", "mklink", "/J"]).arg(link).arg(to);
        assert!(command.output().unwrap().status.success());
    }
}

fn unlink(link: &Path) {
    #[cfg(unix)]
    std::fs::remove_file(link).unwrap();
    #[cfg(windows)]
    std::fs::remove_dir(link).unwrap();
}

/// A copy of a world that is closed.
fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for item in std::fs::read_dir(from).unwrap().flatten() {
        let name = item.file_name();
        if name.to_string_lossy().ends_with(".tmp") || name == "session.lock" {
            continue;
        }
        if item.path().is_dir() {
            copy(&item.path(), &to.join(name));
        } else {
            std::fs::copy(item.path(), to.join(name)).unwrap();
        }
    }
}

/// A stick is pulled out before the last save works and comes back: as it was, from another PC where
/// the world was played on, from one whose clock is behind, or with a backup on it.
#[test]
fn a_drive_that_comes_back_keeps_what_was_saved_on_it_meanwhile() {
    std::thread::scope(|scope| {
        for held in ["world.json", "chunks.bin"] {
            for (played_on, clock) in [(false, 0), (true, 60_000), (true, -60_000)] {
                scope.spawn(move || come_back(held, played_on, clock));
            }
        }
    });
}

fn come_back(held: &str, played_on: bool, clock: i64) {
    let temp = tempfile::tempdir().unwrap();
    let path = |name| temp.path().join(name);
    let (here, there, stick) = (path("here"), path("there"), path("stick"));
    std::fs::create_dir_all(&here).unwrap();
    link(&stick, &here);
    let saves = SavesV774::new(Some(stick.join("saves")));
    let (folder, _) = saves
        .create("Home", 0, GameMode::Creative, WorldTypeV774::Flat, 5)
        .unwrap();
    let dir = saves.dir(&folder).unwrap();
    let mut server = Server::new(config());
    let (blocks, items) = (config().blocks, config().items);
    let target = saves.open_locked(&folder, blocks.clone(), items).unwrap();
    server.state.save = Some(target);
    server.state.time_of_day = 100;
    server.state.world.set_block(0, 70, 0, 1);
    std::fs::create_dir_all(dir.join(format!("{held}.tmp")).join("held")).unwrap();
    server.state.handle(Inbound::Shutdown);
    let (answer, saved) = crossbeam_channel::bounded(1);
    let (save, error) = (server.state.save, server.state.save_error);
    std::thread::spawn(move || close(save, error, &answer));
    assert!(saved.recv().unwrap().is_some());
    unlink(&stick);

    copy(&here, &there);
    let other = there.join("saves").join(&folder);
    let mut meta = read_meta(&other).unwrap();
    if played_on {
        meta.time_of_day = 9000;
        meta.last_played = crate::save::now_ms() + clock;
        super::super::save::write_meta(&other, &meta).unwrap();
    }
    // Nobody gives up because the drive is away.
    std::thread::sleep(Duration::from_millis(1500));
    let listed = || {
        let mut worlds = unsaved_worlds().into_iter();
        worlds.find(|world| world.dir == dir).unwrap()
    };
    assert_eq!(listed().state, LastSave::Trying);
    link(&stick, &there);
    let until = Instant::now() + NEXT_RETRY * 2;
    while listed().state == LastSave::Trying {
        assert!(Instant::now() < until, "{:?}", listed());
        std::thread::sleep(Duration::from_millis(20));
    }
    let now = read_meta(&other).unwrap();
    let chunks = super::super::save::read_chunks(&other, &blocks).unwrap();
    if played_on {
        assert_eq!(listed().state, LastSave::Overtaken);
        assert_eq!(now, meta, "older data went over newer data");
        assert_eq!(chunks.is_empty(), held == "chunks.bin");
    } else {
        assert_eq!(listed().state, LastSave::Saved);
        assert_eq!(now.time_of_day, 100);
        assert!(!chunks.is_empty());
    }
    unlink(&stick);
}

#[test]
fn a_backup_that_was_copied_back_stays_as_it_is() {
    let place = Place::new();
    let mut server = place.server();
    let backup = std::fs::read(place.dir.join("world.json")).unwrap();
    server.state.world.set_block(0, 70, 0, 1);
    server.state.save_all();
    assert!(server.state.save_error.is_none());
    std::fs::write(place.dir.join("world.json"), &backup).unwrap();
    server.state.world.set_block(0, 71, 0, 1);
    place.hold("chunks.bin");
    place.hold("world.json");
    server.state.handle(Inbound::Shutdown);
    let chunks = std::fs::read(place.dir.join("chunks.bin")).unwrap();
    assert!(place.close(server.state).is_some());
    place.release("chunks.bin");
    place.release("world.json");
    place.wait_for(LastSave::Overtaken);
    assert_eq!(std::fs::read(place.dir.join("world.json")).unwrap(), backup);
    assert_eq!(std::fs::read(place.dir.join("chunks.bin")).unwrap(), chunks);
}

#[test]
fn every_save_has_its_own_time() {
    let mut meta = read_meta(&Place::new().dir).unwrap();
    let mut times = vec![meta.last_played];
    for now in [5000, 5000, 5000, 5001, 5900, 100, 100] {
        meta.play(now);
        assert!(!times.contains(&meta.last_played), "{now}");
        times.push(meta.last_played);
    }
    assert_eq!(meta.last_played, 101, "the clock was set back");
    meta.last_played = i64::MAX;
    meta.play(7);
    assert_eq!(meta.last_played, 7);
}

/// What became of an earlier save is not told of a world that is good again.
#[test]
fn a_world_that_was_given_up_is_forgotten_when_it_is_opened_again() {
    let place = Place::new();
    let open = || {
        let target = place.target().unwrap();
        LocalServer::spawn_saved(config(), FlatBlocks::default(), target).unwrap()
    };
    let server = open();
    place.hold("world.json");
    assert!(server.shutdown().is_err());
    place.saves.delete(&place.folder).unwrap();
    place.wait_for(LastSave::Overtaken);
    place
        .saves
        .create("Home", 0, GameMode::Creative, WorldTypeV774::Flat, 6)
        .unwrap();
    let server = open();
    assert!(place.listed().is_none(), "{:?}", place.listed());
    server.shutdown().unwrap();
    assert!(place.listed().is_none());
}

#[test]
fn a_world_that_is_dropped_is_saved_later_as_well() {
    let place = Place::new();
    let target = place.target().unwrap();
    let server = LocalServer::spawn_saved(config(), FlatBlocks::default(), target).unwrap();
    place.hold("world.json");
    drop(server);
    assert!(matches!(place.target(), Err(SaveError::Locked)));
    place.release("world.json");
    place.wait_for(LastSave::Saved);
    assert_eq!(place.listed().unwrap().notice(), "'Home' is saved now.");
    let open = place.target().unwrap();
    assert!(open.meta.last_played > 5);
    drop(open);
    // The next close of the same world begins anew.
    let target = place.target().unwrap();
    let server = LocalServer::spawn_saved(config(), FlatBlocks::default(), target).unwrap();
    place.hold("world.json");
    assert!(server.shutdown().is_err());
    assert_eq!(place.listed().unwrap().state, LastSave::Trying);
    place.release("world.json");
    place.wait_for(LastSave::Saved);
}

/// The folder of the players can be missing, and a deleted world must not come back in parts.
#[test]
fn a_kept_player_makes_the_folder_of_the_players_but_not_the_one_of_the_world() {
    let place = Place::new();
    let data = PlayerDataV774::new();
    let file = |dir: &Path| player_file(dir, 7, &data);
    let mut unsaved = Unsaved::default();
    std::fs::write(place.dir.join("players"), b"in the way").unwrap();
    unsaved.write(file(&place.dir));
    assert!(unsaved.finish().is_some());
    std::fs::remove_file(place.dir.join("players")).unwrap();
    assert!(unsaved.finish().is_none());
    assert!(
        place
            .dir
            .join("players")
            .join(format!("{:032x}.json", 7))
            .is_file()
    );

    let gone = place.dir.join("gone");
    assert!(file(&gone).write().is_err() && !gone.exists());
    let meta = WorldMetaV774::new("A", 1, GameMode::Creative, WorldTypeV774::Flat, 1).unwrap();
    assert!(super::super::save::meta_file(&gone, &meta).write().is_err());
}
