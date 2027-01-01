//! An own world that is played through its packets only, and a player in it who throws things.

use std::sync::Arc;
use std::time::{Duration, Instant};

use mako_integrated_server::v774::{
    FlatBlocks, ItemPatch, LocalConnection, LocalServer, PlayerDataV774, SavedItemV774,
    SavedSlotV774, SavesV774, ServerConfig, WorldTypeV774, write_player,
};
use mako_integrated_server::{GameMode, now_ms};
use mako_protocol::packet::{Handshake, NextState, Packet, packet_id};
use mako_protocol::v774::PROTOCOL;
use mako_protocol::v774::configuration::clientbound as cfg_cb;
use mako_protocol::v774::configuration::serverbound as cfg_sb;
use mako_protocol::v774::entities::clientbound::SpawnEntity;
use mako_protocol::v774::entities::serverbound::{PlayerAction, UseItem};
use mako_protocol::v774::login::{LoginAcknowledged, LoginStart, LoginSuccess};
use mako_protocol::v774::play::BlockPos;
use mako_protocol::v774::play::clientbound as play_cb;
use mako_protocol::v774::play::serverbound as play_sb;
use mako_world_v774::{BlockRegistry, ItemRegistry};

pub const WAIT: Duration = Duration::from_secs(10);
/// Long enough for everything that is about to happen in the next tick.
pub const SOON: Duration = Duration::from_millis(1500);
pub const TICK: Duration = Duration::from_millis(50);
pub const ALPHA: u128 = 11;
pub const BETA: u128 = 22;
pub const STONE: u32 = 1;
/// Where the player's feet are, on the grass of the flat world.
pub const FLOOR: i32 = -60;

const RELEASE: i32 = 5;
const ENTITY_TYPES: &str = "minecraft:entity_type";

const BLOCKS: &[u8] = br#"{
    "minecraft:air": {"states": [{"id": 0, "default": true}]},
    "minecraft:stone": {"states": [{"id": 1, "default": true}]},
    "minecraft:grass_block": {"states": [{"id": 9, "default": true}]},
    "minecraft:dirt": {"states": [{"id": 10, "default": true}]},
    "minecraft:stone_slab": {"states": [
        {"id": 11, "default": true, "properties": {"type": "bottom", "waterlogged": "false"}}
    ]},
    "minecraft:bedrock": {"states": [{"id": 85, "default": true}]}
}"#;

const ITEMS: &[u8] = br#"{
    "minecraft:air": {},
    "minecraft:stone": {"components": {"minecraft:max_stack_size": 64}},
    "minecraft:arrow": {"components": {"minecraft:max_stack_size": 64}},
    "minecraft:spectral_arrow": {"components": {"minecraft:max_stack_size": 64}},
    "minecraft:bow": {"components": {"minecraft:max_stack_size": 1, "minecraft:max_damage": 384, "minecraft:damage": 0}},
    "minecraft:crossbow": {"components": {"minecraft:max_stack_size": 1, "minecraft:max_damage": 465, "minecraft:damage": 0, "minecraft:charged_projectiles": []}},
    "minecraft:snowball": {"components": {"minecraft:max_stack_size": 16}},
    "minecraft:egg": {"components": {"minecraft:max_stack_size": 16}},
    "minecraft:experience_bottle": {"components": {"minecraft:max_stack_size": 64}},
    "minecraft:ender_pearl": {"components": {"minecraft:max_stack_size": 16, "minecraft:use_cooldown": {"seconds": 1.0}}},
    "minecraft:chorus_fruit": {"components": {"minecraft:max_stack_size": 64,
        "minecraft:consumable": {"on_consume_effects": [{"type": "minecraft:teleport_randomly"}]},
        "minecraft:food": {"can_always_eat": true, "nutrition": 4, "saturation": 2.4},
        "minecraft:use_cooldown": {"seconds": 1.0}}},
    "minecraft:beef": {}, "minecraft:leather": {}, "minecraft:feather": {}, "minecraft:chicken": {},
    "minecraft:porkchop": {}, "minecraft:mutton": {}, "minecraft:white_wool": {}, "minecraft:bone": {},
    "minecraft:rotten_flesh": {}, "minecraft:gunpowder": {}, "minecraft:string": {}
}"#;

/// What to put into the hotbar: the slot, the item and how many.
pub type Carried<'a> = &'a [(i64, &'a str, i64)];

pub struct World {
    _temp: tempfile::TempDir,
    /// Nobody else plays in it. Only then commands work.
    one_player: bool,
    saves: SavesV774,
    folder: String,
}

impl World {
    pub fn new(mode: GameMode) -> Self {
        let temp = tempfile::tempdir().unwrap();
        let saves = SavesV774::new(Some(temp.path().join("saves-1.21.11")));
        let (folder, _) = saves
            .create("Thrown", 0, mode, WorldTypeV774::Flat, now_ms())
            .unwrap();
        saves.set_commands(&folder, true).unwrap();
        Self {
            _temp: temp,
            one_player: true,
            saves,
            folder,
        }
    }

    pub fn dir(&self) -> std::path::PathBuf {
        self.saves.dir(&self.folder).unwrap()
    }

    pub fn give(&self, uuid: u128, carried: Carried<'_>) {
        let mut data = PlayerDataV774::new();
        data.inventory = carried
            .iter()
            .map(|&(slot, item, count)| SavedSlotV774 {
                slot,
                stack: SavedItemV774 {
                    item: item.into(),
                    count,
                    patch: ItemPatch::default(),
                },
            })
            .collect();
        write_player(&self.dir(), uuid, &data).unwrap();
    }

    pub fn serve(&self) -> LocalServer {
        let blocks = Arc::new(BlockRegistry::from_blocks_report(BLOCKS).unwrap());
        let items = Arc::new(ItemRegistry::from_items_report(ITEMS).unwrap());
        let config = ServerConfig {
            view_distance: 4,
            one_player: self.one_player,
            blocks: blocks.clone(),
            items: items.clone(),
            ..ServerConfig::default()
        };
        let target = self
            .saves
            .open_locked(&self.folder, blocks.clone(), items)
            .unwrap();
        LocalServer::spawn_saved(config, FlatBlocks::from_registry(&blocks), target).unwrap()
    }
}

/// A new survival world with one player who carries `carried`.
pub fn alone(carried: Carried<'_>) -> (World, LocalServer, Client) {
    with_mode(GameMode::Survival, carried)
}

/// The same, and others can join.
pub fn shared(carried: Carried<'_>) -> (World, LocalServer, Client) {
    let mut world = World::new(GameMode::Survival);
    world.one_player = false;
    enter(world, carried)
}

pub fn with_mode(mode: GameMode, carried: Carried<'_>) -> (World, LocalServer, Client) {
    enter(World::new(mode), carried)
}

fn enter(world: World, carried: Carried<'_>) -> (World, LocalServer, Client) {
    world.give(ALPHA, carried);
    let server = world.serve();
    let client = Client::connect(&server, "Alpha", ALPHA);
    (world, server, client)
}

pub fn wall(server: &LocalServer, z: i32, state: u32) {
    for x in -2..=2 {
        for y in FLOOR..FLOOR + 5 {
            server.set_block(BlockPos { x, y, z }, state).unwrap();
        }
    }
    std::thread::sleep(TICK * 3);
}

pub struct Client {
    connection: LocalConnection,
    pub id: i32,
    /// The names of the entity types by their numbers, as this server sent them.
    kinds: Vec<String>,
}

impl Client {
    pub fn send(&self, packet: &impl Packet) {
        self.connection.send(packet.encode().unwrap()).unwrap();
    }

    pub fn connect(server: &LocalServer, name: &str, uuid: u128) -> Self {
        Self::connecting(server, name, uuid, |_, _| ())
    }

    /// Comes into the world; `seen` gets all packets of play until everything there is shown.
    pub fn connecting(
        server: &LocalServer,
        name: &str,
        uuid: u128,
        mut seen: impl FnMut(&Self, &[u8]),
    ) -> Self {
        let mut client = Self {
            connection: server.connect().unwrap(),
            id: 0,
            kinds: Vec::new(),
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
        LoginSuccess::decode(&client.next()).unwrap();
        client.send(&LoginAcknowledged);
        client.configure();
        client.enter(&mut seen);
        client
    }

    fn next(&self) -> Vec<u8> {
        self.connection.recv_timeout(WAIT).unwrap()
    }

    fn configure(&mut self) {
        loop {
            let payload = self.next();
            match packet_id(&payload).unwrap() {
                cfg_cb::KnownPacks::ID => {
                    self.send(&cfg_sb::ClientInformation::default());
                    self.send(&cfg_sb::KnownPacks { packs: Vec::new() });
                }
                cfg_cb::RegistryData::ID => {
                    let data = cfg_cb::RegistryData::decode(&payload).unwrap();
                    if data.registry.id == ENTITY_TYPES {
                        let entries = data.registry.entries.into_iter();
                        self.kinds = entries.map(|entry| entry.id).collect();
                    }
                }
                cfg_cb::FinishConfiguration::ID => {
                    self.send(&cfg_sb::AcknowledgeFinishConfiguration);
                    return;
                }
                _ => {}
            }
        }
    }

    fn enter(&mut self, seen: &mut impl FnMut(&Self, &[u8])) {
        loop {
            let payload = self.next();
            seen(self, &payload);
            match packet_id(&payload).unwrap() {
                play_cb::Login::ID => {
                    self.id = play_cb::Login::decode(&payload).unwrap().entity_id;
                }
                play_cb::SyncPosition::ID => {
                    let sync = play_cb::SyncPosition::decode(&payload).unwrap();
                    self.send(&play_sb::ConfirmTeleport {
                        teleport_id: sync.teleport_id,
                    });
                }
                play_cb::ChunkBatchFinished::ID => {
                    self.send(&play_sb::ChunkBatchReceived {
                        chunks_per_tick: 10.0,
                    });
                    break;
                }
                _ => {}
            }
        }
        self.send(&play_sb::PlayerLoaded);
        self.stand([0.5, f64::from(FLOOR), 0.5]);
        for payload in self.gather(TICK * 4) {
            seen(self, &payload);
        }
    }

    pub fn stand(&self, [x, y, z]: [f64; 3]) {
        self.send(&play_sb::MovePlayerPos { x, y, z, flags: 1 });
    }

    pub fn command(&self, command: &str) {
        self.send(&play_sb::ChatCommand {
            command: command.into(),
        });
    }

    pub fn hold(&self, slot: i16) {
        self.send(&play_sb::SetHeldSlot { slot });
    }

    /// A click with the use key, looking along `yaw` and `pitch`.
    pub fn use_item(&self, yaw: f32, pitch: f32) {
        self.send(&UseItem {
            hand: 0,
            sequence: 1,
            yaw,
            pitch,
        });
    }

    pub fn release(&self) {
        self.send(&PlayerAction {
            status: RELEASE,
            location: BlockPos { x: 0, y: 0, z: 0 },
            face: 0,
            sequence: 0,
        });
    }

    /// Holds the use key for about `time`.
    pub fn draw(&self, yaw: f32, pitch: f32, time: Duration) {
        self.use_item(yaw, pitch);
        std::thread::sleep(time);
        self.release();
    }

    /// The first thing that `pick` finds in the packets of the next `time`.
    pub fn find<T>(&self, time: Duration, mut pick: impl FnMut(&[u8]) -> Option<T>) -> Option<T> {
        let end = Instant::now() + time;
        loop {
            let left = end.saturating_duration_since(Instant::now());
            let payload = self.connection.recv_timeout(left).ok()?;
            if let Some(found) = pick(&payload) {
                return Some(found);
            }
        }
    }

    /// The next packet of this kind that `wanted` accepts.
    pub fn packet<P: Packet>(
        &self,
        time: Duration,
        mut wanted: impl FnMut(&P) -> bool,
    ) -> Option<P> {
        self.find(time, |payload| {
            let found = read::<P>(payload)?;
            wanted(&found).then_some(found)
        })
    }

    /// All packets of the next `time`.
    pub fn gather(&self, time: Duration) -> Vec<Vec<u8>> {
        let mut all = Vec::new();
        self.find(time, |payload| {
            all.push(payload.to_vec());
            None::<()>
        });
        all
    }

    pub fn kind_of(&self, spawn: &SpawnEntity) -> &str {
        let kind = usize::try_from(spawn.kind).ok();
        kind.and_then(|kind| self.kinds.get(kind))
            .map_or("?", |name| name.trim_start_matches("minecraft:"))
    }

    /// The next entity of `kind` that appears within a block of `at`. Animals come by themselves.
    pub fn appears_at(&self, kind: &str, at: [f64; 3]) -> SpawnEntity {
        self.packet(SOON, |spawn: &SpawnEntity| {
            self.kind_of(spawn) == kind && near(spawn, at)
        })
        .unwrap_or_else(|| panic!("no {kind} appears at {at:?}"))
    }

    /// The next entity of `kind` that appears.
    pub fn appears(&self, kind: &str) -> SpawnEntity {
        self.packet(SOON, |spawn: &SpawnEntity| self.kind_of(spawn) == kind)
            .unwrap_or_else(|| panic!("no {kind} appears"))
    }
}

pub fn near(spawn: &SpawnEntity, at: [f64; 3]) -> bool {
    (0..3).all(|axis| (spawn.position[axis] - at[axis]).abs() <= 1.0)
}

pub fn read<P: Packet>(payload: &[u8]) -> Option<P> {
    (packet_id(payload).ok()? == P::ID).then(|| P::decode(payload).unwrap())
}
