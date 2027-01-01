//! Saves that fail: the player hears of it, nothing is given up, and the world is written as soon as
//! it can be. A folder with the name of the temporary file stands for a file that another program
//! holds or a disk that is full.
#![allow(clippy::unwrap_used)]

use std::fs;
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use mako_integrated_server::v774::{
    FlatBlocks, HostConfig, LocalConnection, LocalServer, Pause, SaveTarget, SavesV774,
    ServerConfig, TcpHost, WorldTypeV774, read_chunks, read_meta, read_player,
};
use mako_integrated_server::{GameMode, SaveError, ServerError};
use mako_protocol::packet::{Handshake, NextState, Packet, packet_id};
use mako_protocol::v774::PROTOCOL;
use mako_protocol::v774::configuration::clientbound as cfg_cb;
use mako_protocol::v774::configuration::serverbound as cfg_sb;
use mako_protocol::v774::login::{LoginAcknowledged, LoginStart};
use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::play::BlockPos;
use mako_protocol::v774::play::clientbound::{ChunkBatchFinished, SystemChat};
use mako_world_v774::{BlockRegistry, ItemRegistry};

const WAIT: Duration = Duration::from_secs(10);
/// Longer than the time between two tries.
const SOON: Duration = Duration::from_secs(15);
const PLAYER: u128 = 7;
const STONE: u32 = 1;
const BUILT: BlockPos = BlockPos { x: 3, y: 90, z: 3 };
const FAILS: &str = "[Mako] This world could not be saved: ";
const TRIES: &str = ". Mako keeps trying.";
const WORKS: &str = "[Mako] This world is saved again.";

const BLOCKS: &[u8] = br#"{
    "minecraft:air": {"states": [{"id": 0, "default": true}]},
    "minecraft:stone": {"states": [{"id": 1, "default": true}]},
    "minecraft:grass_block": {"states": [{"id": 2, "default": true}]},
    "minecraft:dirt": {"states": [{"id": 3, "default": true}]},
    "minecraft:bedrock": {"states": [{"id": 4, "default": true}]}
}"#;

struct Place {
    _temp: tempfile::TempDir,
    saves: SavesV774,
    folder: String,
    dir: PathBuf,
    blocks: Arc<BlockRegistry>,
    pause: Arc<Pause>,
}

impl Place {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let saves = SavesV774::new(Some(temp.path().join("saves")));
        let (folder, _) = saves
            .create("Home", 0, GameMode::Creative, WorldTypeV774::Flat, 0)
            .unwrap();
        Self {
            dir: saves.dir(&folder).unwrap(),
            _temp: temp,
            saves,
            folder,
            blocks: Arc::new(BlockRegistry::from_blocks_report(BLOCKS).unwrap()),
            pause: Arc::default(),
        }
    }

    fn target(&self) -> Result<SaveTarget, SaveError> {
        let items = Arc::new(ItemRegistry::empty());
        let blocks = self.blocks.clone();
        self.saves.open_locked(&self.folder, blocks, items)
    }

    fn open(&self) -> LocalServer {
        let config = ServerConfig {
            one_player: true,
            view_distance: 2,
            pause: self.pause.clone(),
            ..ServerConfig::default()
        };
        let flat = FlatBlocks::from_registry(&self.blocks);
        LocalServer::spawn_saved(config, flat, self.target().unwrap()).unwrap()
    }

    /// From now on `file` cannot be written.
    fn hold(&self, file: &str) {
        let held = self.dir.join(format!("{file}.tmp"));
        fs::create_dir_all(held.join("held")).unwrap();
    }

    fn release(&self, file: &str) {
        let held = self.dir.join(format!("{file}.tmp"));
        fs::remove_dir(held.join("held")).unwrap();
        fs::remove_dir(held).unwrap();
    }

    fn has_built(&self) -> bool {
        read_chunks(&self.dir, &self.blocks).is_ok_and(|chunks| !chunks.is_empty())
    }

    /// The chunks are written before the world file and the players after it.
    fn last_played(&self) -> i64 {
        read_meta(&self.dir).unwrap().last_played
    }

    /// Waits for a save that began after `before`, whether all of it worked or not.
    fn wait_for_save(&self, before: i64) {
        soon("the world is not saved", || {
            read_meta(&self.dir).is_ok_and(|meta| meta.last_played > before)
        });
    }

    /// Opens the pause menu, which saves.
    fn save(&self) {
        let before = self.last_played();
        self.pause.want(false);
        soon("the world does not go on", || !self.pause.stands());
        self.pause.want(true);
        self.wait_for_save(before);
    }
}

fn player_file() -> String {
    format!("players/{PLAYER:032x}.json")
}

fn soon(what: &str, mut done: impl FnMut() -> bool) {
    let until = Instant::now() + SOON;
    while !done() {
        assert!(Instant::now() < until, "{what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

struct Client(LocalConnection);

impl Client {
    fn send(&self, packet: &impl Packet) {
        self.0.send(packet.encode().unwrap()).unwrap();
    }

    fn wait_for(&self, id: i32) {
        while packet_id(&self.0.recv_timeout(WAIT).unwrap()).unwrap() != id {}
    }

    fn join(server: &LocalServer) -> Self {
        let client = Self(server.connect().unwrap());
        client.send(&Handshake {
            protocol_version: PROTOCOL,
            server_address: "localhost".into(),
            server_port: 25565,
            next_state: NextState::Login,
        });
        client.send(&LoginStart {
            name: "Steve".into(),
            uuid: PLAYER,
        });
        client.0.recv_timeout(WAIT).unwrap();
        client.send(&LoginAcknowledged);
        client.wait_for(cfg_cb::KnownPacks::ID);
        client.send(&cfg_sb::ClientInformation::default());
        client.send(&cfg_sb::KnownPacks { packs: Vec::new() });
        client.wait_for(cfg_cb::FinishConfiguration::ID);
        client.send(&cfg_sb::AcknowledgeFinishConfiguration);
        client.wait_for(ChunkBatchFinished::ID);
        client
    }

    /// The lines of Mako in the chat, until one comes that `ends` the wait or the time is over.
    fn told(&self, time: Duration, ends: impl Fn(&str) -> bool) -> Vec<String> {
        let (until, mut told) = (Instant::now() + time, Vec::new());
        while let Some(left) = until.checked_duration_since(Instant::now()) {
            let Ok(payload) = self.0.recv_timeout(left) else {
                break;
            };
            if packet_id(&payload).unwrap() != SystemChat::ID {
                continue;
            }
            let line = plain(&SystemChat::decode(&payload).unwrap().content);
            if line.starts_with("[Mako]") {
                let last = ends(&line);
                told.push(line);
                if last {
                    break;
                }
            }
        }
        told
    }
}

/// The text of a line, without colours.
fn plain(line: &Nbt) -> String {
    let codes = match line {
        Nbt::String(text) => text.clone(),
        Nbt::List(parts) => parts.iter().map(plain).collect(),
        Nbt::Compound(_) => {
            let parts = [line.get("text"), line.get("extra")];
            parts.into_iter().flatten().map(plain).collect()
        }
        _ => String::new(),
    };
    let mut letters = codes.chars();
    let mut text = String::new();
    while let Some(letter) = letters.next() {
        if letter == '\u{a7}' {
            letters.next();
        } else {
            text.push(letter);
        }
    }
    text
}

#[test]
fn a_failed_save_is_told_once_and_so_is_the_next_good_one() {
    let place = Place::new();
    let server = place.open();
    let client = Client::join(&server);
    place.hold("chunks.bin");
    server.set_block(BUILT, STONE).unwrap();
    place.save();
    let told = client.told(WAIT, |_| true);
    assert_eq!(told.len(), 1, "nothing tells that the save failed");
    let reason = told[0].strip_prefix(FAILS);
    let reason = reason.and_then(|rest| rest.strip_suffix(TRIES));
    assert!(reason.is_some_and(|reason| !reason.is_empty()), "{told:?}");

    place.save();
    place.save();
    let again = client.told(Duration::from_secs(7), |_| false);
    assert!(again.is_empty(), "told again: {again:?}");

    place.release("chunks.bin");
    assert_eq!(client.told(SOON, |_| true), [WORKS]);
    assert!(place.has_built());
    drop(client);
    server.shutdown().unwrap();
}

/// The world stands still behind the pause menu, and nobody changes anything any more.
#[test]
fn a_save_that_failed_is_tried_again_by_itself() {
    let place = Place::new();
    let server = place.open();
    let client = Client::join(&server);
    place.hold("chunks.bin");
    server.set_block(BUILT, STONE).unwrap();
    place.save();
    assert!(!place.has_built());
    place.release("chunks.bin");
    soon("the world is not saved again", || place.has_built());
    drop(client);
    server.shutdown().unwrap();
}

/// Nobody has this player in memory after that, so only the save that failed can still be tried.
#[test]
fn a_player_who_left_while_the_file_was_held_is_saved_later() {
    let place = Place::new();
    let server = place.open();
    place.hold(&player_file());
    let client = Client::join(&server);
    let before = place.last_played();
    drop(client);
    place.wait_for_save(before);
    place.release(&player_file());
    soon("the player is lost", || {
        read_player(&place.dir, PLAYER).unwrap().is_some()
    });
    server.shutdown().unwrap();
}

/// Closing hands back why the world is not saved. It stays locked and is written later.
#[test]
fn the_last_save_goes_on_until_it_works() {
    let place = Place::new();
    let host = TcpHost::start(place.open(), HostConfig::localhost(0)).unwrap();
    let address = host.local_addr();
    place.hold("chunks.bin");
    host.server().unwrap().set_block(BUILT, STONE).unwrap();
    let begun = Instant::now();
    let closed = host.stop();
    assert!(begun.elapsed() < WAIT, "the player waits for the file");
    assert!(
        matches!(closed, Err(ServerError::Save(SaveError::Io { .. }))),
        "nobody hears that the last save failed: {closed:?}"
    );
    assert!(TcpStream::connect(address).is_err(), "nobody can join");
    let open = place.target().map(|_| ());
    assert!(matches!(open, Err(SaveError::Locked)), "{open:?}");

    place.release("chunks.bin");
    soon("the last save is given up", || place.target().is_ok());
    assert!(place.has_built());
}
