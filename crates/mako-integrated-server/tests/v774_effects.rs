//! Status effects are still there when the world is opened again.
//!
//! What the real server does is in `mako-difftest/traces/1.21.11-own-effects/scenes.json`, scenes `rejoin_healthy` and
//! `rejoin_cloud`: the same strength, flags and time left, and no time goes by while the player is away.

#![allow(clippy::unwrap_used)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use mako_integrated_server::GameMode;
use mako_integrated_server::v774::{
    FlatBlocks, LocalConnection, LocalServer, PlayerDataV774, SavedEffectV774, SavesV774,
    ServerConfig, Vitals, WorldTypeV774, read_player, write_player,
};
use mako_protocol::packet::{Handshake, NextState, Packet, packet_id};
use mako_protocol::v774::PROTOCOL;
use mako_protocol::v774::configuration::clientbound as cfg_cb;
use mako_protocol::v774::configuration::serverbound as cfg_sb;
use mako_protocol::v774::entities::clientbound::UpdateMobEffect;
use mako_protocol::v774::entities::serverbound::UseItem;
use mako_protocol::v774::login::{LoginAcknowledged, LoginStart, LoginSuccess};
use mako_protocol::v774::metadata::EntityDataValue;
use mako_protocol::v774::metadata::clientbound::SetEntityData;
use mako_protocol::v774::play::clientbound as play_cb;
use mako_protocol::v774::play::serverbound as play_sb;
use mako_protocol::v774::slot::clientbound::ContainerSetContent;
use mako_protocol::v774::slot::serverbound::SetCreativeModeSlot;
use mako_protocol::v774::slot::{DataComponent, EffectDetails, PotionContents, PotionEffect, Slot};
use mako_world_v774::{BlockRegistry, ItemRegistry};

const WAIT: Duration = Duration::from_secs(10);
/// Network ids, from the registries report of 1.21.11.
const SPEED: i32 = 0;
const ABSORPTION: i32 = 21;
const GLOWING: i32 = 23;
const DATA_ABSORPTION: u8 = 17;
const HOTBAR: i16 = 36;
/// Particles and icon; the bit 8 of a new effect is not told again.
const PLAIN: u8 = 6;
const AMBIENT: u8 = 7;
const LONG: i32 = 6000;
const SHORT: i32 = 60;

const BLOCKS: &[u8] = br#"{
    "minecraft:air": {"states": [{"id": 0, "default": true}]},
    "minecraft:stone": {"states": [{"id": 1, "default": true}]},
    "minecraft:grass_block": {"states": [{"id": 9, "default": true}]},
    "minecraft:dirt": {"states": [{"id": 10, "default": true}]},
    "minecraft:bedrock": {"states": [{"id": 85, "default": true}]}
}"#;
const ITEMS: &[u8] = br#"{
    "minecraft:air": {},
    "minecraft:potion": {"components": {"minecraft:max_stack_size": 1,
        "minecraft:consumable": {"animation": "drink", "consume_seconds": 0.05}}}
}"#;

struct Client {
    connection: LocalConnection,
    effects: Vec<UpdateMobEffect>,
    absorption: f32,
    /// The numbers of all packets, in order.
    order: Vec<i32>,
}

impl Client {
    fn send(&self, packet: &impl Packet) {
        self.connection.send(packet.encode().unwrap()).unwrap();
    }

    fn join(server: &LocalServer) -> Self {
        let mut client = Self {
            connection: server.connect().unwrap(),
            effects: Vec::new(),
            absorption: 0.0,
            order: Vec::new(),
        };
        client.send(&Handshake {
            protocol_version: PROTOCOL,
            server_address: "localhost".into(),
            server_port: 25565,
            next_state: NextState::Login,
        });
        client.send(&LoginStart {
            name: "Probe".into(),
            uuid: 42,
        });
        client.until::<LoginSuccess>();
        client.send(&LoginAcknowledged);
        client.until::<cfg_cb::KnownPacks>();
        client.send(&cfg_sb::ClientInformation::default());
        client.send(&cfg_sb::KnownPacks { packs: Vec::new() });
        client.until::<cfg_cb::FinishConfiguration>();
        client.send(&cfg_sb::AcknowledgeFinishConfiguration);
        let at = client.until::<play_cb::SyncPosition>();
        client.send(&play_sb::ConfirmTeleport {
            teleport_id: at.teleport_id,
        });
        client.send(&play_sb::PlayerLoaded);
        client
    }

    fn until<P: Packet>(&mut self) -> P {
        loop {
            let payload = self.connection.recv_timeout(WAIT).unwrap();
            self.order.push(packet_id(&payload).unwrap());
            if packet_id(&payload).unwrap() == P::ID {
                return P::decode(&payload).unwrap();
            }
        }
    }

    /// Listens until the player has heard of `count` effects.
    fn hear(&mut self, count: usize) {
        let end = Instant::now() + WAIT;
        while self.effects.len() < count {
            assert!(
                Instant::now() < end,
                "the player heard only of {:?}",
                self.effects
            );
            let Ok(payload) = self.connection.recv_timeout(Duration::from_millis(100)) else {
                continue;
            };
            self.order.push(packet_id(&payload).unwrap());
            match packet_id(&payload).unwrap() {
                UpdateMobEffect::ID => {
                    let effect = UpdateMobEffect::decode(&payload).unwrap();
                    self.effects.push(effect);
                }
                SetEntityData::ID => {
                    let data = SetEntityData::decode(&payload).unwrap();
                    for entry in data.entries {
                        if let (DATA_ABSORPTION, EntityDataValue::Float(hearts)) =
                            (entry.index, entry.value)
                        {
                            self.absorption = hearts;
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn drink(&self, effects: &[(i32, i32, i32, bool)]) {
        let effects = effects.iter();
        let custom_effects = effects.map(|&(id, amplifier, duration, ambient)| PotionEffect {
            id,
            details: EffectDetails {
                amplifier,
                duration,
                ambient,
                show_particles: true,
                show_icon: true,
                hidden_effect: None,
            },
        });
        let contents = PotionContents {
            potion_id: None,
            custom_color: None,
            custom_effects: custom_effects.collect(),
            custom_name: None,
        };
        let items = ItemRegistry::from_items_report(ITEMS).unwrap();
        self.send(&SetCreativeModeSlot {
            slot: HOTBAR,
            item: Slot {
                count: 1,
                item_id: items.index("minecraft:potion").unwrap().into(),
                added: vec![DataComponent::PotionContents(Box::new(contents))],
                removed: Vec::new(),
            },
        });
        self.send(&UseItem {
            hand: 0,
            sequence: 1,
            yaw: 0.0,
            pitch: 0.0,
        });
    }
}

fn open(saves: &SavesV774, folder: &str) -> LocalServer {
    let blocks = Arc::new(BlockRegistry::from_blocks_report(BLOCKS).unwrap());
    let items = Arc::new(ItemRegistry::from_items_report(ITEMS).unwrap());
    let save = saves.open_locked(folder, blocks.clone(), items).unwrap();
    let config = ServerConfig {
        view_distance: 2,
        ..ServerConfig::default()
    };
    LocalServer::spawn_saved(config, FlatBlocks::from_registry(&blocks), save).unwrap()
}

#[test]
fn effects_come_back_with_the_world() {
    let dir = tempfile::tempdir().unwrap();
    let saves = SavesV774::new(Some(dir.path().join("worlds")));
    let flat = WorldTypeV774::Flat;
    let (folder, _) = saves
        .create("Effects", 0, GameMode::Creative, flat, 0)
        .unwrap();

    let server = open(&saves, &folder);
    let mut client = Client::join(&server);
    client.drink(&[
        (SPEED, 0, LONG, false),
        (SPEED, 1, SHORT, false),
        (ABSORPTION, 0, LONG, true),
        (GLOWING, 0, -1, false),
    ]);
    client.hear(4);
    drop(client);
    server.shutdown().unwrap();

    let server = open(&saves, &folder);
    let mut client = Client::join(&server);
    client.hear(3);
    // Scene `rejoin` of run 53169258267: position, effects, inventory.
    let last = client.connection.recv_timeout(WAIT).unwrap();
    client.order.push(packet_id(&last).unwrap());
    let told = [
        play_cb::SyncPosition::ID,
        UpdateMobEffect::ID,
        ContainerSetContent::ID,
    ];
    let mut order = client.order.clone();
    order.retain(|id| told.contains(id));
    order.dedup();
    assert_eq!(order, told);
    let found = |id: i32| *client.effects.iter().find(|e| e.effect_id == id).unwrap();
    let speed = found(SPEED);
    assert_eq!((speed.amplifier, speed.flags), (1, PLAIN));
    assert!((1..=SHORT).contains(&speed.duration), "{speed:?}");
    let hearts = found(ABSORPTION);
    assert_eq!((hearts.amplifier, hearts.flags), (0, AMBIENT));
    assert!((LONG - 200..=LONG).contains(&hearts.duration), "{hearts:?}");
    let glowing = found(GLOWING);
    assert_eq!((glowing.duration, glowing.flags), (-1, PLAIN));

    // The weaker speed waited below the stronger one, in the file as well.
    client.hear(4);
    assert_eq!(client.absorption, 4.0);
    let speed = client.effects[3];
    assert_eq!((speed.effect_id, speed.amplifier), (SPEED, 0));
    assert!((LONG - 400..LONG).contains(&speed.duration), "{speed:?}");
}

/// Scene `rejoin_healthy` of the real server: 28 health with Health Boost II. Mako 0.2.0 refuses a file with more
/// than 20 in `vitals`, so it must not find more there.
#[test]
fn more_than_twenty_health_comes_back_and_an_older_version_can_read_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let saves = SavesV774::new(Some(dir.path().join("worlds")));
    let flat = WorldTypeV774::Flat;
    let (folder, _) = saves
        .create("Healthy", 0, GameMode::Survival, flat, 0)
        .unwrap();
    let world = saves.dir(&folder).unwrap();
    let boost = SavedEffectV774 {
        id: "minecraft:health_boost".into(),
        amplifier: 1,
        duration: LONG,
        ambient: false,
        show_particles: true,
        show_icon: true,
        hidden: None,
    };
    let full = Vitals::new().to_saved();
    for (effects, health) in [(vec![boost], 28.0), (Vec::new(), 20.0)] {
        let mut data = PlayerDataV774::new();
        data.vitals = Some(full);
        data.health_over = 8.0;
        data.effects = effects;
        write_player(&world, 42, &data).unwrap();
        let server = open(&saves, &folder);
        let client = Client::join(&server);
        // What is told last counts: who has no effect loses the rest with the first tick.
        let end = Instant::now() + WAIT;
        let mut told = None;
        while told != Some(health) && Instant::now() < end {
            let Ok(payload) = client.connection.recv_timeout(Duration::from_millis(100)) else {
                continue;
            };
            if packet_id(&payload).unwrap() == play_cb::SetHealth::ID {
                told = Some(play_cb::SetHealth::decode(&payload).unwrap().health);
            }
        }
        assert_eq!(told, Some(health));
        drop(client);
        server.shutdown().unwrap();
        let data = read_player(&world, 42).unwrap().unwrap();
        assert_eq!(data.vitals.unwrap().health, 20.0);
        assert_eq!(data.health_over, health - 20.0);
    }
}
