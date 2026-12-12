#![allow(clippy::unwrap_used)]

use std::time::Duration;

use mako_integrated_server::v774::{FlatBlocks, LocalConnection, LocalServer, ServerConfig};
use mako_protocol::packet::{Handshake, NextState, Packet, packet_id};
use mako_protocol::v774::PROTOCOL;
use mako_protocol::v774::configuration::clientbound as cfg_cb;
use mako_protocol::v774::configuration::serverbound as cfg_sb;
use mako_protocol::v774::entities::clientbound as ent_cb;
use mako_protocol::v774::login::{LoginAcknowledged, LoginStart, LoginSuccess};
use mako_protocol::v774::play::clientbound as play_cb;
use mako_protocol::v774::play::serverbound as play_sb;

const WAIT: Duration = Duration::from_secs(10);
const ALPHA_UUID: u128 = 11;
const BETA_UUID: u128 = 22;

struct Client {
    connection: LocalConnection,
    entity_id: i32,
}

impl Client {
    fn send(&self, packet: &impl Packet) {
        self.connection.send(packet.encode().unwrap()).unwrap();
    }

    fn next(&self) -> Vec<u8> {
        self.connection.recv_timeout(WAIT).unwrap()
    }

    fn pump_until<P: Packet>(&self) -> P {
        loop {
            let payload = self.next();
            if packet_id(&payload).unwrap() == P::ID {
                return P::decode(&payload).unwrap();
            }
        }
    }

    fn connect(server: &LocalServer, name: &str, uuid: u128) -> Self {
        let connection = server.connect().unwrap();
        let client = Self {
            connection,
            entity_id: 0,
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
        let success: LoginSuccess = client.pump_until();
        assert_eq!(success.name, name);
        client.send(&LoginAcknowledged);
        client.configure();
        client.play_entry()
    }

    fn configure(&self) {
        loop {
            let payload = self.next();
            match packet_id(&payload).unwrap() {
                cfg_cb::PluginMessage::ID | cfg_cb::FeatureFlags::ID => {}
                cfg_cb::KnownPacks::ID => {
                    self.send(&cfg_sb::ClientInformation::default());
                    self.send(&cfg_sb::KnownPacks { packs: Vec::new() });
                }
                cfg_cb::RegistryData::ID | cfg_cb::UpdateTags::ID => {}
                cfg_cb::FinishConfiguration::ID => {
                    self.send(&cfg_sb::AcknowledgeFinishConfiguration);
                    break;
                }
                other => panic!("unexpected configuration packet {other:#04x}"),
            }
        }
    }

    fn play_entry(self) -> Self {
        let login: play_cb::Login = self.pump_until();
        let client = Self {
            entity_id: login.entity_id,
            ..self
        };
        loop {
            let payload = client.next();
            match packet_id(&payload).unwrap() {
                play_cb::SyncPosition::ID => {
                    let sync = play_cb::SyncPosition::decode(&payload).unwrap();
                    client.send(&play_sb::ConfirmTeleport {
                        teleport_id: sync.teleport_id,
                    });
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
}

#[test]
fn two_players_see_each_other_spawn_move_and_leave() {
    let server = LocalServer::spawn(ServerConfig::default(), FlatBlocks::default()).unwrap();
    let alpha = Client::connect(&server, "Alpha", ALPHA_UUID);
    let beta = Client::connect(&server, "Beta", BETA_UUID);
    assert_ne!(alpha.entity_id, beta.entity_id);
    let beta_id = beta.entity_id;

    let info: ent_cb::PlayerInfoUpdate = alpha.pump_until();
    assert!(info.actions & ent_cb::ACTION_ADD_PLAYER != 0);
    assert_eq!(info.entries.len(), 1);
    assert_eq!(info.entries[0].uuid, BETA_UUID);
    assert_eq!(info.entries[0].name.as_deref(), Some("Beta"));

    let spawn: ent_cb::SpawnEntity = alpha.pump_until();
    assert_eq!(spawn.entity_id, beta.entity_id);
    assert_eq!(spawn.uuid, BETA_UUID);
    assert_eq!(spawn.kind, 0);
    assert_eq!(spawn.position, [0.5, -60.0, 0.5]);

    beta.send(&play_sb::MovePlayerPosRot {
        x: 2.5,
        y: -60.0,
        z: 0.5,
        yaw: 90.0,
        pitch: 0.0,
        flags: 1,
    });
    let movement: ent_cb::MoveEntityPosRot = alpha.pump_until();
    assert_eq!(movement.entity_id, beta.entity_id);
    assert_eq!(
        (movement.dx, movement.dy, movement.dz),
        (2 * 4096, 0, 0),
        "2.5 - 0.5 blocks quantize to 8192 steps"
    );
    assert_eq!(movement.yaw, 64);
    assert_eq!(movement.pitch, 0);
    assert!(movement.on_ground);
    let head: ent_cb::RotateHead = alpha.pump_until();
    assert_eq!(head.entity_id, beta.entity_id);
    assert_eq!(head.head_yaw, 64);

    beta.send(&play_sb::MovePlayerPos {
        x: 40.0,
        y: -60.0,
        z: 0.5,
        flags: 1,
    });
    let teleport: ent_cb::TeleportEntity = alpha.pump_until();
    assert_eq!(teleport.entity_id, beta.entity_id);
    assert_eq!(teleport.position, [40.0, -60.0, 0.5]);
    assert!(teleport.on_ground);

    drop(beta);
    let removed: ent_cb::RemoveEntities = alpha.pump_until();
    assert_eq!(removed.entity_ids, vec![beta_id]);
    let unlisted: ent_cb::PlayerInfoRemove = alpha.pump_until();
    assert_eq!(unlisted.players, vec![BETA_UUID]);

    server.shutdown().unwrap();
}

#[test]
fn the_first_player_is_not_spawned_for_itself() {
    let server = LocalServer::spawn(ServerConfig::default(), FlatBlocks::default()).unwrap();
    let client = Client::connect(&server, "Solo", ALPHA_UUID);
    assert!(
        client.connection.try_recv().unwrap().is_none(),
        "no packets besides the join stream"
    );
    server.shutdown().unwrap();
}
