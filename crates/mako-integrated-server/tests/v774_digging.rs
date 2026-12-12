#![allow(clippy::unwrap_used)]

use std::sync::Arc;
use std::time::Duration;

use mako_integrated_server::GameMode;
use mako_integrated_server::v774::{FlatBlocks, LocalConnection, LocalServer, ServerConfig};
use mako_protocol::packet::{Handshake, NextState, Packet, packet_id};
use mako_protocol::v774::PROTOCOL;
use mako_protocol::v774::chunk::ChunkData;
use mako_protocol::v774::configuration::clientbound as cfg_cb;
use mako_protocol::v774::configuration::serverbound as cfg_sb;
use mako_protocol::v774::entities::clientbound::AcknowledgeBlockChange;
use mako_protocol::v774::entities::serverbound::PlayerAction;
use mako_protocol::v774::login::{LoginAcknowledged, LoginStart, LoginSuccess};
use mako_protocol::v774::play::BlockPos;
use mako_protocol::v774::play::clientbound as play_cb;
use mako_protocol::v774::play::serverbound as play_sb;
use mako_world_v774::{AIR, BlockRegistry, Dimension, World};

const WAIT: Duration = Duration::from_secs(10);
const START: i32 = 0;
const STOP: i32 = 2;
const TARGET: BlockPos = BlockPos { x: 1, y: -61, z: 1 };
const DIRT: u32 = 3;

const BLOCKS_REPORT: &[u8] = br#"{
    "minecraft:air": {"states": [{"id": 0, "default": true}]},
    "minecraft:stone": {"states": [{"id": 1, "default": true}]},
    "minecraft:grass_block": {"states": [{"id": 2, "default": true}]},
    "minecraft:dirt": {"states": [{"id": 3, "default": true}]},
    "minecraft:bedrock": {"states": [{"id": 4, "default": true}]}
}"#;

struct Client {
    connection: LocalConnection,
    world: World,
}

impl Client {
    fn send(&self, packet: &impl Packet) {
        self.connection.send(packet.encode().unwrap()).unwrap();
    }

    fn next(&self) -> Vec<u8> {
        self.connection.recv_timeout(WAIT).unwrap()
    }

    fn connect(server: &LocalServer) -> Self {
        let mut client = Self {
            connection: server.connect().unwrap(),
            world: World::new(Dimension::OVERWORLD),
        };
        client.send(&Handshake {
            protocol_version: PROTOCOL,
            server_address: "localhost".into(),
            server_port: 25565,
            next_state: NextState::Login,
        });
        client.send(&LoginStart {
            name: "Digger".into(),
            uuid: 42,
        });
        LoginSuccess::decode(&client.next()).unwrap();
        client.send(&LoginAcknowledged);
        loop {
            let payload = client.next();
            match packet_id(&payload).unwrap() {
                cfg_cb::KnownPacks::ID => {
                    client.send(&cfg_sb::ClientInformation::default());
                    client.send(&cfg_sb::KnownPacks { packs: Vec::new() });
                }
                cfg_cb::FinishConfiguration::ID => {
                    client.send(&cfg_sb::AcknowledgeFinishConfiguration);
                    break;
                }
                _ => {}
            }
        }
        loop {
            let payload = client.next();
            match packet_id(&payload).unwrap() {
                play_cb::SyncPosition::ID => {
                    let sync = play_cb::SyncPosition::decode(&payload).unwrap();
                    client.send(&play_sb::ConfirmTeleport {
                        teleport_id: sync.teleport_id,
                    });
                }
                ChunkData::ID => {
                    client
                        .world
                        .load_chunk(&ChunkData::decode(&payload).unwrap())
                        .unwrap();
                }
                play_cb::ChunkBatchFinished::ID => {
                    client.send(&play_sb::ChunkBatchReceived {
                        chunks_per_tick: 10.0,
                    });
                    break;
                }
                _ => {}
            }
        }
        client.send(&play_sb::PlayerLoaded);
        client
    }

    fn act(&self, status: i32, sequence: i32) {
        self.send(&PlayerAction {
            status,
            location: TARGET,
            face: 1,
            sequence,
        });
    }

    fn pump_until_target_is(&mut self, state: u32) {
        while self.world.block(TARGET.x, TARGET.y, TARGET.z) != Some(state) {
            let payload = self.next();
            if packet_id(&payload).unwrap() == play_cb::BlockUpdate::ID {
                let update = play_cb::BlockUpdate::decode(&payload).unwrap();
                self.world.apply_block_update(&update).unwrap();
            }
        }
    }

    /// Applies block updates until the server acknowledges `sequence` and
    /// returns the states it sent for the target block.
    fn pump_until_ack(&mut self, sequence: i32) -> Vec<i32> {
        let mut target_states = Vec::new();
        loop {
            let payload = self.next();
            match packet_id(&payload).unwrap() {
                play_cb::BlockUpdate::ID => {
                    let update = play_cb::BlockUpdate::decode(&payload).unwrap();
                    self.world.apply_block_update(&update).unwrap();
                    if update.location == TARGET {
                        target_states.push(update.block_state);
                    }
                }
                AcknowledgeBlockChange::ID => {
                    let ack = AcknowledgeBlockChange::decode(&payload).unwrap();
                    if ack.sequence == sequence {
                        return target_states;
                    }
                }
                _ => {}
            }
        }
    }
}

#[test]
fn survival_dirt_digging_takes_several_ticks_then_breaks() {
    let blocks = Arc::new(BlockRegistry::from_blocks_report(BLOCKS_REPORT).unwrap());
    let flat = FlatBlocks::from_registry(&blocks);
    let config = ServerConfig {
        game_mode: GameMode::Survival,
        blocks,
        ..ServerConfig::default()
    };
    let server = LocalServer::spawn(config, flat).unwrap();
    let mut client = Client::connect(&server);
    client.send(&play_sb::MovePlayerPos {
        x: 0.5,
        y: -60.0,
        z: 0.5,
        flags: 1,
    });
    server.set_block(TARGET, DIRT).unwrap();
    client.pump_until_target_is(DIRT);

    client.act(START, 1);
    assert!(
        client.pump_until_ack(1).is_empty(),
        "START alone breaks nothing"
    );
    client.act(STOP, 2);
    let states = client.pump_until_ack(2);
    assert_eq!(states, [DIRT as i32], "an early STOP gets the block back");
    assert_eq!(client.world.block(1, -61, 1), Some(DIRT));

    client.act(START, 3);
    assert!(client.pump_until_ack(3).is_empty());
    // Dirt takes 15 ticks (0.75 s) by hand; the server wants 70 % of that.
    std::thread::sleep(Duration::from_millis(1500));
    client.act(STOP, 4);
    let states = client.pump_until_ack(4);
    assert_eq!(states, [AIR as i32]);
    assert_eq!(client.world.block(1, -61, 1), Some(AIR));
    server.shutdown().unwrap();
}
