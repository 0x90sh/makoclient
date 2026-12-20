#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Duration;

use std::sync::Arc;

use mako_integrated_server::GameMode;
use mako_integrated_server::v774::{FlatBlocks, LocalConnection, LocalServer, ServerConfig};
use mako_protocol::packet::{Handshake, NextState, Packet, packet_id};
use mako_protocol::v774::PROTOCOL;
use mako_protocol::v774::configuration::clientbound as cfg_cb;
use mako_protocol::v774::configuration::serverbound as cfg_sb;
use mako_protocol::v774::entities::clientbound as ent_cb;
use mako_protocol::v774::entities::serverbound::{Interact, InteractKind};
use mako_protocol::v774::hud::clientbound::DamageEvent;
use mako_protocol::v774::login::{LoginAcknowledged, LoginStart, LoginSuccess};
use mako_protocol::v774::metadata::EntityDataValue;
use mako_protocol::v774::metadata::clientbound::SetEntityData;
use mako_protocol::v774::play::clientbound as play_cb;
use mako_protocol::v774::play::serverbound as play_sb;
use mako_world_v774::{BlockRegistry, ItemRegistry};

const WAIT: Duration = Duration::from_secs(10);
const LONG: Duration = Duration::from_secs(60);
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

const BLOCKS: &[u8] = br#"{
    "minecraft:air": {"states": [{"id": 0, "default": true}]},
    "minecraft:stone": {"states": [{"id": 1, "default": true}]},
    "minecraft:grass_block": {"states": [{"id": 9, "default": true}]},
    "minecraft:dirt": {"states": [{"id": 10, "default": true}]},
    "minecraft:bedrock": {"states": [{"id": 85, "default": true}]}
}"#;
const ITEMS: &[u8] = br#"{"minecraft:porkchop": {}, "minecraft:beef": {}, "minecraft:leather": {},
    "minecraft:feather": {}, "minecraft:chicken": {}, "minecraft:mutton": {}, "minecraft:white_wool": {}}"#;
const MOB_KIND_BASE: i32 = 4;

fn survival_server() -> LocalServer {
    let blocks = Arc::new(BlockRegistry::from_blocks_report(BLOCKS).unwrap());
    let config = ServerConfig {
        game_mode: GameMode::Survival,
        items: Arc::new(ItemRegistry::from_items_report(ITEMS).unwrap()),
        blocks: blocks.clone(),
        view_distance: 4,
        ..ServerConfig::default()
    };
    LocalServer::spawn(config, FlatBlocks::from_registry(&blocks)).unwrap()
}

impl Client {
    /// Reads packets until one of the entity spawns for a mob arrives.
    fn wait_for_mob(&self) -> ent_cb::SpawnEntity {
        let deadline = std::time::Instant::now() + LONG;
        loop {
            let payload = self
                .connection
                .recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
                .expect("a mob appears within a minute");
            if packet_id(&payload).unwrap() == ent_cb::SpawnEntity::ID {
                let spawn = ent_cb::SpawnEntity::decode(&payload).unwrap();
                if spawn.kind >= MOB_KIND_BASE {
                    return spawn;
                }
            }
        }
    }
}

#[test]
fn animals_appear_around_a_survival_player_with_their_health() {
    let server = survival_server();
    let client = Client::connect(&server, "Farmer", ALPHA_UUID);
    let spawn = client.wait_for_mob();
    assert!(spawn.entity_id >= 0x2000_0000);
    // The data packet follows with the health entry, as the real server's does.
    let data: SetEntityData = loop {
        let data: SetEntityData = client.pump_until();
        if data.entity_id == spawn.entity_id {
            break data;
        }
    };
    let health = data
        .entries
        .iter()
        .find(|entry| entry.index == 9)
        .expect("health entry");
    assert!(matches!(health.value, EntityDataValue::Float(h) if h > 0.0));
    server.shutdown().unwrap();
}

#[test]
fn attacking_a_mob_hurts_it_and_a_killing_blow_follows_the_death_sequence() {
    let server = survival_server();
    let client = Client::connect(&server, "Fighter", BETA_UUID);
    let spawn = client.wait_for_mob();
    // Walk to the animal and hit it until it dies.
    client.send(&play_sb::MovePlayerPos {
        x: spawn.position[0] + 1.0,
        y: spawn.position[1],
        z: spawn.position[2],
        flags: 1,
    });
    let mut seen_damage = false;
    let mut died = false;
    let mut removed = false;
    let deadline = std::time::Instant::now() + LONG;
    let mut last_hit = std::time::Instant::now() - Duration::from_secs(1);
    let mut at = spawn.position;
    while std::time::Instant::now() < deadline && !removed {
        if !died && last_hit.elapsed() > Duration::from_millis(1300) {
            client.send(&play_sb::MovePlayerPos {
                x: at[0] + 1.0,
                y: at[1],
                z: at[2],
                flags: 1,
            });
            client.send(&Interact {
                target: spawn.entity_id,
                kind: InteractKind::Attack,
                sneaking: false,
            });
            last_hit = std::time::Instant::now();
        }
        let Ok(payload) = client.connection.recv_timeout(Duration::from_millis(100)) else {
            continue;
        };
        match packet_id(&payload).unwrap() {
            ent_cb::MoveEntityPos::ID => {
                let step = ent_cb::MoveEntityPos::decode(&payload).unwrap();
                if step.entity_id == spawn.entity_id {
                    at[0] += f64::from(step.dx) / 4096.0;
                    at[1] += f64::from(step.dy) / 4096.0;
                    at[2] += f64::from(step.dz) / 4096.0;
                }
            }
            ent_cb::MoveEntityPosRot::ID => {
                let step = ent_cb::MoveEntityPosRot::decode(&payload).unwrap();
                if step.entity_id == spawn.entity_id {
                    at[0] += f64::from(step.dx) / 4096.0;
                    at[1] += f64::from(step.dy) / 4096.0;
                    at[2] += f64::from(step.dz) / 4096.0;
                }
            }
            DamageEvent::ID => {
                let event = DamageEvent::decode(&payload).unwrap();
                if event.entity_id == spawn.entity_id {
                    seen_damage = true;
                    assert_eq!(event.source_cause_id, Some(client.entity_id));
                }
            }
            ent_cb::EntityEvent::ID => {
                let event = ent_cb::EntityEvent::decode(&payload).unwrap();
                if event.entity_id == spawn.entity_id && event.status == 3 {
                    died = true;
                }
            }
            ent_cb::RemoveEntities::ID => {
                let gone = ent_cb::RemoveEntities::decode(&payload).unwrap();
                removed |= died && gone.entity_ids.contains(&spawn.entity_id);
            }
            _ => {}
        }
    }
    assert!(seen_damage, "the hit was reported");
    assert!(died, "the mob died after a few hits");
    assert!(removed, "and was removed after its death animation");
    server.shutdown().unwrap();
}
