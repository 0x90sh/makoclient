use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use mako_integrated_server::v774::{
    FlatBlocks, LocalConnection, LocalServer, SavesV774, ServerConfig, WorldTypeV774,
};
use mako_integrated_server::{GameMode, now_ms};
use mako_protocol::packet::{Handshake, NextState, Packet, packet_id};
use mako_protocol::v774::PROTOCOL;
use mako_protocol::v774::configuration::clientbound as cfg_cb;
use mako_protocol::v774::configuration::serverbound as cfg_sb;
use mako_protocol::v774::entities::clientbound::SpawnEntity;
use mako_protocol::v774::hud::clientbound::PongResponse;
use mako_protocol::v774::hud::serverbound::PingRequest;
use mako_protocol::v774::login::{LoginAcknowledged, LoginStart, LoginSuccess};
use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::play::clientbound as play_cb;
use mako_protocol::v774::play::serverbound as play_sb;
use mako_world_v774::{BlockRegistry, ItemRegistry};
use serde_json::Value;

const WAIT: Duration = Duration::from_secs(10);
pub const NAME: &str = "Typer";
pub const UUID: u128 = 7;
/// Where a player stands on the flat land, and the middle of the block they start in.
pub const FLOOR: i32 = -60;
/// The world rules of a folder are in this file, under `rules`.
const META: &str = "world.json";

const BLOCKS: &[u8] = br#"{
    "minecraft:air": {"states": [{"id": 0, "default": true}]},
    "minecraft:stone": {"states": [{"id": 1, "default": true}]},
    "minecraft:grass_block": {"states": [{"id": 9, "default": true}]},
    "minecraft:dirt": {"states": [{"id": 10, "default": true}]},
    "minecraft:bedrock": {"states": [{"id": 85, "default": true}]},
    "minecraft:water": {"states": [{"id": 86, "default": true, "properties": {"level": "0"}}]},
    "minecraft:powder_snow": {"states": [{"id": 87, "default": true}]},
    "minecraft:sand": {"states": [{"id": 88, "default": true}]},
    "minecraft:torch": {"states": [{"id": 89, "default": true}]},
    "minecraft:chest": {"states": [{"id": 90, "default": true, "properties": {"facing": "north", "type": "single"}}]},
    "minecraft:fire": {"states": [{"id": 97, "default": true, "properties": {"age": "0"}}]},
    "minecraft:red_bed": {"states": [
        {"id": 100, "default": true, "properties": {"facing": "south", "occupied": "false", "part": "foot"}},
        {"id": 101, "properties": {"facing": "south", "occupied": "false", "part": "head"}},
        {"id": 102, "properties": {"facing": "south", "occupied": "true", "part": "foot"}},
        {"id": 103, "properties": {"facing": "south", "occupied": "true", "part": "head"}}
    ]}
}"#;

const ITEMS: &[u8] = br#"{
    "minecraft:air": {},
    "minecraft:stone": {"components": {"minecraft:max_stack_size": 64}},
    "minecraft:cobblestone": {"components": {"minecraft:max_stack_size": 64}},
    "minecraft:dirt": {"components": {"minecraft:max_stack_size": 64}},
    "minecraft:chest": {"components": {"minecraft:max_stack_size": 64}},
    "minecraft:sand": {"components": {"minecraft:max_stack_size": 64}},
    "minecraft:torch": {"components": {"minecraft:max_stack_size": 64}},
    "minecraft:diamond": {"components": {"minecraft:max_stack_size": 64}},
    "minecraft:leather": {"components": {"minecraft:max_stack_size": 64}},
    "minecraft:beef": {"components": {"minecraft:max_stack_size": 64}}
}"#;

/// A world on the disk that can be opened again and again.
pub struct World {
    dir: tempfile::TempDir,
    folder: String,
}

impl World {
    pub fn new(mode: GameMode) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let (folder, _) = saves(dir.path())
            .create("Test", 0, mode, WorldTypeV774::Flat, now_ms())
            .unwrap();
        saves(dir.path()).set_commands(&folder, true).unwrap();
        Self { dir, folder }
    }

    pub fn open(&self) -> LocalServer {
        let blocks = Arc::new(BlockRegistry::from_blocks_report(BLOCKS).unwrap());
        let items = Arc::new(ItemRegistry::from_items_report(ITEMS).unwrap());
        let target = saves(self.dir.path())
            .open_locked(&self.folder, blocks.clone(), items)
            .unwrap();
        let config = ServerConfig {
            one_player: true,
            ..Default::default()
        };
        LocalServer::spawn_saved(config, FlatBlocks::from_registry(&blocks), target).unwrap()
    }

    pub fn meta(&self) -> std::path::PathBuf {
        let dir = saves(self.dir.path()).dir(&self.folder).unwrap();
        dir.join(META)
    }

    pub fn read_meta(&self) -> Value {
        serde_json::from_slice(&std::fs::read(self.meta()).unwrap()).unwrap()
    }
}

pub fn saves(dir: &Path) -> SavesV774 {
    SavesV774::new(Some(dir.join("saves")))
}

/// Opens a new survival world, types the rules and plays in it.
pub fn with_rules<T>(rules: &[&str], play: impl FnOnce(&LocalServer, &Client) -> T) -> T {
    let world = World::new(GameMode::Survival);
    let server = world.open();
    let client = Client::join(&server, NAME, UUID);
    for rule in rules {
        client.run(&format!("gamerule {rule}"));
    }
    let played = play(&server, &client);
    server.shutdown().unwrap();
    played
}

pub struct Client {
    connection: LocalConnection,
    /// What came until the player was in the world.
    pub joined: Vec<Vec<u8>>,
}

impl Client {
    pub fn send(&self, packet: &impl Packet) {
        self.connection.send(packet.encode().unwrap()).unwrap();
    }

    pub fn join(server: &LocalServer, name: &str, uuid: u128) -> Self {
        let mut client = Self {
            connection: server.connect().unwrap(),
            joined: Vec::new(),
        };
        client.send(&Handshake {
            protocol_version: PROTOCOL,
            server_address: "localhost".into(),
            server_port: 25565,
            next_state: NextState::Login,
        });
        client.send(&LoginStart {
            name: name.into(),
            uuid,
        });
        LoginSuccess::decode(&client.connection.recv_timeout(WAIT).unwrap()).unwrap();
        client.send(&LoginAcknowledged);
        loop {
            let payload = client.connection.recv_timeout(WAIT).unwrap();
            match packet_id(&payload).unwrap() {
                cfg_cb::KnownPacks::ID => {
                    client.send(&cfg_sb::ClientInformation::default());
                    client.send(&cfg_sb::KnownPacks { packs: Vec::new() });
                }
                cfg_cb::FinishConfiguration::ID => break,
                _ => {}
            }
        }
        client.send(&cfg_sb::AcknowledgeFinishConfiguration);
        client.joined = client.answers();
        client.run("clear");
        client
    }

    pub fn join_as_is(server: &LocalServer, name: &str, uuid: u128) -> Self {
        let mut client = Self {
            connection: server.connect().unwrap(),
            joined: Vec::new(),
        };
        client.send(&Handshake {
            protocol_version: PROTOCOL,
            server_address: "localhost".into(),
            server_port: 25565,
            next_state: NextState::Login,
        });
        client.send(&LoginStart {
            name: name.into(),
            uuid,
        });
        LoginSuccess::decode(&client.connection.recv_timeout(WAIT).unwrap()).unwrap();
        client.send(&LoginAcknowledged);
        loop {
            let payload = client.connection.recv_timeout(WAIT).unwrap();
            match packet_id(&payload).unwrap() {
                cfg_cb::KnownPacks::ID => {
                    client.send(&cfg_sb::ClientInformation::default());
                    client.send(&cfg_sb::KnownPacks { packs: Vec::new() });
                }
                cfg_cb::FinishConfiguration::ID => break,
                _ => {}
            }
        }
        client.send(&cfg_sb::AcknowledgeFinishConfiguration);
        client.joined = client.answers();
        client
    }

    /// Everything that comes before the answer to a ping.
    pub fn answers(&self) -> Vec<Vec<u8>> {
        const PAYLOAD: i64 = 774;
        self.send(&PingRequest { payload: PAYLOAD });
        let mut came = Vec::new();
        loop {
            let payload = self.connection.recv_timeout(WAIT).unwrap();
            if PongResponse::decode(&payload).is_ok_and(|pong| pong.payload == PAYLOAD)
                && packet_id(&payload).unwrap() == PongResponse::ID
            {
                return came;
            }
            came.push(payload);
        }
    }

    pub fn run(&self, typed: &str) -> Vec<Vec<u8>> {
        self.send(&play_sb::ChatCommand {
            command: typed.into(),
        });
        self.answers()
    }

    /// Everything that comes within this time.
    pub fn wait(&self, seconds: f32) -> Vec<Vec<u8>> {
        let end = Instant::now() + Duration::from_secs_f32(seconds);
        let mut came = Vec::new();
        while let Some(left) = end.checked_duration_since(Instant::now()) {
            came.extend(self.connection.recv_timeout(left).ok());
        }
        came
    }
}

pub fn all<P: Packet>(came: &[Vec<u8>]) -> Vec<P> {
    came.iter()
        .filter(|payload| packet_id(payload).unwrap() == P::ID)
        .map(|payload| P::decode(payload).unwrap())
        .collect()
}

pub fn chat(came: &[Vec<u8>]) -> Vec<String> {
    all::<play_cb::SystemChat>(came)
        .iter()
        .map(|line| plain(&line.content))
        .collect()
}

/// A text without the ways to write the same one: a part in a mixed list is wrapped in a compound
/// with an empty name, and a plain text can be a string.
pub fn plain(nbt: &Nbt) -> String {
    match nbt {
        Nbt::Compound(entries) => {
            if let [(name, inner)] = &entries[..]
                && (name.is_empty() || name == "text")
            {
                return plain(inner);
            }
            let sorted: BTreeMap<&str, String> = entries
                .iter()
                .map(|(name, inner)| (name.as_str(), plain(inner)))
                .collect();
            format!("{sorted:?}")
        }
        Nbt::List(list) => format!("{:?}", list.iter().map(plain).collect::<Vec<_>>()),
        other => format!("{other:?}"),
    }
}

pub fn came_in(came: &[Vec<u8>], kind: i32) -> usize {
    let spawned = all::<SpawnEntity>(came);
    spawned.iter().filter(|entity| entity.kind == kind).count()
}
