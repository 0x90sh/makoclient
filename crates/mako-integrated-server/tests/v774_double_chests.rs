//! Two chests that are one, over the whole server: window, lids, sounds, breaking, saving
//! (`1.21.11-double-chests`, runs 52193683194 and 52196443970).
#![allow(clippy::unwrap_used)]

use std::sync::Arc;
use std::time::Duration;

use mako_integrated_server::v774::{
    FlatBlocks, ItemPatch, LocalConnection, LocalServer, SavedContainerV774, SavedItemV774,
    SavedSlotV774, SavesV774, ServerConfig, WorldTypeV774, read_containers, write_containers,
};
use mako_integrated_server::{GameMode, now_ms};
use mako_protocol::packet::{Handshake, NextState, Packet, packet_id};
use mako_protocol::v774::PROTOCOL;
use mako_protocol::v774::configuration::clientbound as cfg_cb;
use mako_protocol::v774::configuration::serverbound as cfg_sb;
use mako_protocol::v774::entities::clientbound::{
    CloseContainer as ServerCloses, OpenScreen, SpawnEntity,
};
use mako_protocol::v774::entities::serverbound::{
    CloseContainer, ContainerClick, PlayerAction, UseItemOn,
};
use mako_protocol::v774::hud::SoundHolder;
use mako_protocol::v774::hud::clientbound::{BlockEvent, Sound};
use mako_protocol::v774::login::{LoginAcknowledged, LoginStart};
use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::play::BlockPos;
use mako_protocol::v774::play::clientbound::SystemChat;
use mako_protocol::v774::play::serverbound::ChatCommand;
use mako_protocol::v774::slot::clientbound::ContainerSetContent;
use mako_world_v774::{BlockRegistry, ItemRegistry};

const WAIT: Duration = Duration::from_secs(10);
/// A pair that looks north: the partner of the right half is in the west.
const RIGHT: BlockPos = BlockPos { x: 0, y: -60, z: 2 };
const LEFT: BlockPos = BlockPos { x: -1, ..RIGHT };
const PAIR: [&str; 2] = [
    "setblock 0 -60 2 chest[facing=north,type=right]",
    "setblock -1 -60 2 chest[facing=north,type=left]",
];
const ITEMS: [&str; 5] = ["air", "stone", "dirt", "diamond", "apple"];
const CHEST_OPEN: i32 = 329;
const CHEST_CLOSE: i32 = 327;

fn blocks() -> BlockRegistry {
    let mut states = Vec::new();
    for half in ["single", "right", "left"] {
        states.push(serde_json::json!({
            "id": 10 + states.len(), "default": half == "single",
            "properties": {"facing": "north", "type": half}
        }));
    }
    let one = |id: u32| serde_json::json!({"states": [{"id": id, "default": true}]});
    let report = serde_json::json!({
        "minecraft:air": one(0), "minecraft:stone": one(1), "minecraft:grass_block": one(2),
        "minecraft:dirt": one(3), "minecraft:bedrock": one(4),
        "minecraft:chest": {"states": states},
    });
    BlockRegistry::from_blocks_report(&serde_json::to_vec(&report).unwrap()).unwrap()
}

struct Place {
    _temp: tempfile::TempDir,
    root: std::path::PathBuf,
    folder: String,
}

impl Place {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("saves");
        let saves = SavesV774::new(Some(root.clone()));
        let (folder, _) = saves
            .create("Test", 0, GameMode::Creative, WorldTypeV774::Flat, now_ms())
            .unwrap();
        saves.set_commands(&folder, true).unwrap();
        Self {
            _temp: temp,
            root,
            folder,
        }
    }

    fn dir(&self) -> std::path::PathBuf {
        let saves = SavesV774::new(Some(self.root.clone()));
        saves.dir(&self.folder).unwrap()
    }

    fn open(&self) -> LocalServer {
        let blocks = Arc::new(blocks());
        let items = ITEMS.map(|name| format!(r#""minecraft:{name}": {{}}"#));
        let items = format!("{{{}}}", items.join(","));
        let items = Arc::new(ItemRegistry::from_items_report(items.as_bytes()).unwrap());
        let saves = SavesV774::new(Some(self.root.clone()));
        let flat = FlatBlocks::from_registry(&blocks);
        let target = saves.open_locked(&self.folder, blocks, items).unwrap();
        let config = ServerConfig {
            one_player: true,
            ..ServerConfig::default()
        };
        LocalServer::spawn_saved(config, flat, target).unwrap()
    }

    /// The pair with a stack in the first and last place of each half, as it was recorded.
    fn filled(&self) -> LocalServer {
        let server = self.open();
        let client = Client::join(&server, 1);
        for typed in PAIR {
            client.run(typed);
        }
        drop(client);
        server.shutdown().unwrap();
        let half = |at: BlockPos, first: (&str, i64), last: (&str, i64)| SavedContainerV774 {
            position: [at.x, at.y, at.z],
            items: [(0, first), (26, last)]
                .map(|(slot, (item, count))| SavedSlotV774 {
                    slot,
                    stack: SavedItemV774 {
                        item: format!("minecraft:{item}"),
                        count,
                        patch: ItemPatch::default(),
                    },
                })
                .to_vec(),
            furnace: None,
            item: None,
        };
        let halves = [
            half(RIGHT, ("stone", 1), ("dirt", 2)),
            half(LEFT, ("diamond", 3), ("apple", 4)),
        ];
        write_containers(&self.dir(), &halves).unwrap();
        self.open()
    }
}

struct Client(LocalConnection);

impl Client {
    fn send(&self, packet: &impl Packet) {
        self.0.send(packet.encode().unwrap()).unwrap();
    }

    fn join(server: &LocalServer, number: u128) -> Self {
        let client = Self(server.connect().unwrap());
        client.send(&Handshake {
            protocol_version: PROTOCOL,
            server_address: "localhost".into(),
            server_port: 25565,
            next_state: NextState::Login,
        });
        client.send(&LoginStart {
            name: format!("Player{number}"),
            uuid: number,
        });
        client.0.recv_timeout(WAIT).unwrap();
        client.send(&LoginAcknowledged);
        loop {
            let payload = client.0.recv_timeout(WAIT).unwrap();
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
        client.run("tp 0.5 -60 0.5");
        client
    }

    /// Everything up to the answer to `seed`.
    fn rest(&self) -> Vec<Vec<u8>> {
        self.send(&ChatCommand {
            command: "seed".into(),
        });
        let mut came = Vec::new();
        loop {
            let payload = self.0.recv_timeout(WAIT).unwrap();
            if packet_id(&payload).unwrap() == SystemChat::ID {
                let line = SystemChat::decode(&payload).unwrap().content;
                if line.get("translate").and_then(Nbt::as_str) == Some("commands.seed.success") {
                    return came;
                }
            }
            came.push(payload);
        }
    }

    fn run(&self, typed: &str) -> Vec<Vec<u8>> {
        self.send(&ChatCommand {
            command: typed.into(),
        });
        self.rest()
    }

    fn click(&self, at: BlockPos) -> Vec<Vec<u8>> {
        self.send(&UseItemOn {
            hand: 0,
            location: at,
            direction: 2,
            cursor: [0.5, 0.5, 0.0625],
            inside_block: false,
            world_border_hit: false,
            sequence: 1,
        });
        self.rest()
    }

    fn take_or_put(&self, id: i32, state_id: i32, slot: i16) {
        self.send(&ContainerClick {
            container_id: id,
            state_id,
            slot,
            button: 0,
            mode: 0,
            changed_slots: Vec::new(),
            cursor: None,
        });
    }
}

fn all<P: Packet>(came: &[Vec<u8>]) -> Vec<P> {
    let wanted = came.iter().filter(|p| packet_id(p).unwrap() == P::ID);
    wanted.map(|p| P::decode(p).unwrap()).collect()
}

/// The viewers of each half as the first events tell them.
fn viewers(came: &[Vec<u8>], at: BlockPos) -> Option<u8> {
    let events = all::<BlockEvent>(came);
    let event = events.iter().find(|event| event.location == at)?;
    assert_eq!(event.b0, 1);
    Some(event.b1)
}

fn sounds(came: &[Vec<u8>]) -> Vec<(i32, [i32; 3])> {
    let sound = |sound: Sound| match sound.sound {
        SoundHolder::Registry(id) => (id, [sound.x, sound.y, sound.z]),
        SoundHolder::Direct(_) => panic!("a sound by name"),
    };
    all::<Sound>(came).into_iter().map(sound).collect()
}

#[test]
fn both_halves_open_the_same_window_and_lids() {
    let place = Place::new();
    let server = place.filled();
    let first = Client::join(&server, 1);
    let second = Client::join(&server, 2);
    first.rest();
    let came = first.click(LEFT);
    let window = &all::<OpenScreen>(&came)[0];
    assert_eq!(window.kind, 5, "generic_9x6");
    let title = window.title.get("translate").and_then(Nbt::as_str);
    assert_eq!(title, Some("container.chestDouble"));
    let content = &all::<ContainerSetContent>(&came)[0];
    let full: Vec<(usize, i32)> = content
        .items
        .iter()
        .enumerate()
        .filter(|(_, slot)| !slot.is_empty())
        .map(|(index, slot)| (index, slot.count))
        .collect();
    assert_eq!(content.items.len(), 90);
    assert_eq!(
        full,
        [(0, 1), (26, 2), (27, 3), (53, 4)],
        "right half first"
    );
    // Between the two halves: x 0, half a block up and south, in eighths.
    let middle = [0, -60 * 8 + 4, 2 * 8 + 4];
    assert_eq!(sounds(&came), [(CHEST_OPEN, middle)]);
    assert_eq!(
        (viewers(&came, RIGHT), viewers(&came, LEFT)),
        (Some(1), Some(1))
    );

    let came = second.click(RIGHT);
    assert_eq!(all::<ContainerSetContent>(&came)[0].items, content.items);
    let other = all::<OpenScreen>(&came)[0].container_id;
    let came = first.rest();
    assert!(all::<BlockEvent>(&came).iter().any(|event| event.b1 == 2));
    assert!(sounds(&came).is_empty(), "it is open already");

    first.send(&CloseContainer {
        container_id: window.container_id,
    });
    assert!(sounds(&first.rest()).is_empty(), "somebody still looks in");
    second.rest();
    second.send(&CloseContainer {
        container_id: other,
    });
    let came = second.rest();
    assert_eq!(sounds(&came), [(CHEST_CLOSE, middle)]);
    assert!(all::<BlockEvent>(&came).iter().any(|event| event.b1 == 0));
    server.shutdown().unwrap();
}

#[test]
fn what_is_put_into_the_second_half_is_saved_there() {
    let place = Place::new();
    let server = place.filled();
    let client = Client::join(&server, 1);
    let came = client.click(RIGHT);
    let content = &all::<ContainerSetContent>(&came)[0];
    client.take_or_put(content.container_id, content.state_id, 0);
    client.take_or_put(content.container_id, content.state_id + 1, 30);
    client.rest();
    drop(client);
    server.shutdown().unwrap();
    let saved = read_containers(&place.dir()).unwrap();
    let slots = |at: BlockPos| -> Vec<(i64, String)> {
        let of = saved.iter().find(|c| c.position == [at.x, at.y, at.z]);
        let items = &of.unwrap().items;
        items
            .iter()
            .map(|slot| (slot.slot, slot.stack.item.replace("minecraft:", "")))
            .collect()
    };
    assert_eq!(slots(RIGHT), [(26, "dirt".into())]);
    let left = [(0, "diamond"), (3, "stone"), (26, "apple")];
    assert_eq!(slots(LEFT), left.map(|(slot, item)| (slot, item.into())));
}

#[test]
fn breaking_one_half_leaves_the_other_with_its_things() {
    for (broken, kept) in [(RIGHT, LEFT), (LEFT, RIGHT)] {
        let place = Place::new();
        let server = place.filled();
        let client = Client::join(&server, 1);
        client.click(kept);
        client.send(&PlayerAction {
            status: 0,
            location: broken,
            face: 2,
            sequence: 2,
        });
        let came = client.rest();
        assert_eq!(all::<ServerCloses>(&came).len(), 1);
        assert_eq!(all::<SpawnEntity>(&came).len(), 2, "the stacks of one half");
        let single = server.block(kept.x, kept.y, kept.z).unwrap();
        assert_eq!(single, blocks().default_state("minecraft:chest"));
        let came = client.click(kept);
        assert_eq!(all::<OpenScreen>(&came)[0].kind, 2);
        drop(client);
        server.shutdown().unwrap();
        let saved = read_containers(&place.dir()).unwrap();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].position, [kept.x, kept.y, kept.z]);
    }
}

/// Then a new chest can join it again (`split`).
#[test]
fn a_command_that_takes_one_half_leaves_a_single_chest() {
    for (gone, kept) in [(RIGHT, LEFT), (LEFT, RIGHT)] {
        let place = Place::new();
        let server = place.filled();
        let client = Client::join(&server, 1);
        client.run(&format!("setblock {} -60 2 stone", gone.x));
        let single = blocks().default_state("minecraft:chest");
        assert_eq!(server.block(kept.x, kept.y, kept.z).unwrap(), single);
        let came = client.click(kept);
        assert_eq!(all::<OpenScreen>(&came)[0].kind, 2);
        drop(client);
        server.shutdown().unwrap();
        let saved = read_containers(&place.dir()).unwrap();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].position, [kept.x, kept.y, kept.z]);
    }
}

#[test]
fn a_block_on_either_half_keeps_both_shut() {
    let place = Place::new();
    let server = place.filled();
    let client = Client::join(&server, 1);
    client.run("setblock -1 -59 2 stone");
    for half in [RIGHT, LEFT] {
        assert!(all::<OpenScreen>(&client.click(half)).is_empty());
    }
    client.run("setblock -1 -59 2 air");
    assert_eq!(all::<OpenScreen>(&client.click(RIGHT)).len(), 1);
    drop(client);
    server.shutdown().unwrap();
}

/// Worlds from before are full of these. The real game keeps such a pair apart too.
#[test]
fn two_single_chests_side_by_side_stay_two() {
    let place = Place::new();
    let server = place.open();
    let client = Client::join(&server, 1);
    client.run("setblock 0 -60 2 chest");
    client.run("setblock -1 -60 2 chest");
    for at in [RIGHT, LEFT] {
        let came = client.click(at);
        assert_eq!(all::<OpenScreen>(&came)[0].kind, 2);
        assert_eq!(all::<ContainerSetContent>(&came)[0].items.len(), 63);
    }
    drop(client);
    server.shutdown().unwrap();
}
