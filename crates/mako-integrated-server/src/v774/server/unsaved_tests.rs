//! Files that cannot be written for a while. A folder with the name of the temporary file, with
//! something in it, stands for what holds them.

use std::path::{Path, PathBuf};

use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::play::clientbound::SystemChat;

use super::super::guests::Guest as Known;
use super::super::save::{SavesV774, WorldMetaV774, read_meta};
use super::hostile_tests::{OWNER, Server, command, config, stones};
use super::unsaved::Unsaved;
use super::*;
use crate::failed_saves::{FIRST_RETRY, NEXT_RETRY};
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
