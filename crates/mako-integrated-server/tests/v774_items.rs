#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use mako_integrated_server::v774::{
    FlatBlocks, ItemPatch, LocalConnection, LocalServer, PlayerDataV774, SavedItemV774,
    SavedSlotV774, SavesV774, ServerConfig, WorldTypeV774, read_item_entities, read_player,
    write_player,
};
use mako_integrated_server::{GameMode, now_ms};
use mako_protocol::packet::{Handshake, NextState, Packet, packet_id};
use mako_protocol::v774::PROTOCOL;
use mako_protocol::v774::configuration::clientbound as cfg_cb;
use mako_protocol::v774::configuration::serverbound as cfg_sb;
use mako_protocol::v774::entities::clientbound::{MoveEntityPos, RemoveEntities, SpawnEntity};
use mako_protocol::v774::entities::serverbound::PlayerAction;
use mako_protocol::v774::hud::clientbound::TakeItemEntity;
use mako_protocol::v774::login::{LoginAcknowledged, LoginStart, LoginSuccess};
use mako_protocol::v774::metadata::EntityDataValue;
use mako_protocol::v774::metadata::clientbound::SetEntityData;
use mako_protocol::v774::play::BlockPos;
use mako_protocol::v774::play::clientbound as play_cb;
use mako_protocol::v774::play::serverbound as play_sb;
use mako_protocol::v774::screens::serverbound::EditBook;
use mako_protocol::v774::slot::DataComponent;
use mako_protocol::v774::slot::clientbound::ContainerSetSlot;
use mako_world_v774::{BlockRegistry, ItemRegistry};

const WAIT: Duration = Duration::from_secs(10);
const START: i32 = 0;
const STOP: i32 = 2;
const DROP_ITEM: i32 = 4;
const TARGET: BlockPos = BlockPos { x: 1, y: -60, z: 1 };
const DIRT_STATE: u32 = 10;
const ITEM_KIND: i32 = 1;
const DIRT: i32 = 0;
const STONE: i32 = 2;

const BLOCKS_REPORT: &[u8] = br#"{
    "minecraft:air": {"states": [{"id": 0, "default": true}]},
    "minecraft:stone": {"states": [{"id": 1, "default": true}]},
    "minecraft:grass_block": {"states": [{"id": 9, "default": true}]},
    "minecraft:dirt": {"states": [{"id": 10, "default": true}]},
    "minecraft:sand": {"states": [{"id": 12, "default": true}]},
    "minecraft:bedrock": {"states": [{"id": 85, "default": true}]}
}"#;

const ITEMS_REPORT: &[u8] = br#"{
    "minecraft:dirt": {"components": {"minecraft:item_name": {"translate": "block.minecraft.dirt"}}},
    "minecraft:grass_block": {"components": {"minecraft:item_name": {"translate": "block.minecraft.grass_block"}}},
    "minecraft:stone": {"components": {"minecraft:item_name": {"translate": "block.minecraft.stone"}}},
    "minecraft:writable_book": {},
    "minecraft:written_book": {}
}"#;

#[derive(Debug)]
enum Seen {
    Spawn(SpawnEntity),
    Data(SetEntityData),
    Moved(MoveEntityPos),
    Take(TakeItemEntity),
    Removed(RemoveEntities),
    Slot(ContainerSetSlot),
}

struct Client {
    connection: LocalConnection,
    entity_id: i32,
    /// The hotbar slot the server put the player on.
    held: Option<i32>,
}

impl Client {
    fn send(&self, packet: &impl Packet) {
        self.connection.send(packet.encode().unwrap()).unwrap();
    }

    fn connect(server: &LocalServer, uuid: u128) -> Self {
        let connection = server.connect().unwrap();
        let mut client = Self {
            connection,
            entity_id: 0,
            held: None,
        };
        client.send(&Handshake {
            protocol_version: PROTOCOL,
            server_address: "localhost".into(),
            server_port: 25565,
            next_state: NextState::Login,
        });
        client.send(&LoginStart {
            name: "Dropper".into(),
            uuid,
        });
        let next = |client: &Client| client.connection.recv_timeout(WAIT).unwrap();
        LoginSuccess::decode(&next(&client)).unwrap();
        client.send(&LoginAcknowledged);
        loop {
            let payload = next(&client);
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
            let payload = next(&client);
            match packet_id(&payload).unwrap() {
                play_cb::Login::ID => {
                    client.entity_id = play_cb::Login::decode(&payload).unwrap().entity_id;
                }
                play_cb::SetHeldSlot::ID => {
                    client.held = Some(play_cb::SetHeldSlot::decode(&payload).unwrap().slot);
                }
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
        client.send(&play_sb::MovePlayerPos {
            x: 0.5,
            y: -60.0,
            z: 0.5,
            flags: 1,
        });
        client
    }

    /// The next packet about items, or `None` after `wait`.
    fn next_seen(&self, wait: Duration) -> Option<Seen> {
        let deadline = Instant::now() + wait;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let payload = self.connection.recv_timeout(left).ok()?;
            let seen = match packet_id(&payload).unwrap() {
                SpawnEntity::ID => Seen::Spawn(SpawnEntity::decode(&payload).unwrap()),
                SetEntityData::ID => Seen::Data(SetEntityData::decode(&payload).unwrap()),
                MoveEntityPos::ID => Seen::Moved(MoveEntityPos::decode(&payload).unwrap()),
                TakeItemEntity::ID => Seen::Take(TakeItemEntity::decode(&payload).unwrap()),
                RemoveEntities::ID => Seen::Removed(RemoveEntities::decode(&payload).unwrap()),
                ContainerSetSlot::ID => Seen::Slot(ContainerSetSlot::decode(&payload).unwrap()),
                _ => continue,
            };
            return Some(seen);
        }
    }

    fn wait_for<T>(&self, wait: Duration, mut pick: impl FnMut(Seen) -> Option<T>) -> Option<T> {
        let deadline = Instant::now() + wait;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if let Some(found) = pick(self.next_seen(left)?) {
                return Some(found);
            }
        }
    }

    /// Everything seen until `done` accepts the list or `wait` is over.
    fn gather(&self, wait: Duration, done: impl Fn(&[Seen]) -> bool) -> Vec<Seen> {
        let deadline = Instant::now() + wait;
        let mut seen = Vec::new();
        while !done(&seen) {
            let left = deadline.saturating_duration_since(Instant::now());
            let Some(next) = self.next_seen(left) else {
                break;
            };
            seen.push(next);
        }
        seen
    }

    fn act(&self, status: i32, at: BlockPos, sequence: i32) {
        self.send(&PlayerAction {
            status,
            location: at,
            face: 1,
            sequence,
        });
    }
}

fn stack(item: &str, count: i64) -> SavedItemV774 {
    SavedItemV774 {
        item: item.into(),
        count,
        patch: ItemPatch::default(),
    }
}

struct World {
    _temp: tempfile::TempDir,
    saves: SavesV774,
    folder: String,
}

impl World {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let saves = SavesV774::new(Some(temp.path().join("saves-1.21.11")));
        let (folder, _) = saves
            .create(
                "Items",
                0,
                GameMode::Survival,
                WorldTypeV774::Flat,
                now_ms(),
            )
            .unwrap();
        Self {
            _temp: temp,
            saves,
            folder,
        }
    }

    fn dir(&self) -> PathBuf {
        self.saves.dir(&self.folder).unwrap()
    }

    fn give(&self, uuid: u128, slots: Vec<(i64, SavedItemV774)>) {
        let mut data = PlayerDataV774::new();
        data.inventory = slots
            .into_iter()
            .map(|(slot, stack)| SavedSlotV774 { slot, stack })
            .collect();
        write_player(&self.dir(), uuid, &data).unwrap();
    }

    fn serve(&self) -> LocalServer {
        self.serve_with(ServerConfig::default())
    }

    fn serve_with(&self, config: ServerConfig) -> LocalServer {
        let blocks = Arc::new(BlockRegistry::from_blocks_report(BLOCKS_REPORT).unwrap());
        let items = Arc::new(ItemRegistry::from_items_report(ITEMS_REPORT).unwrap());
        let target = self
            .saves
            .open_locked(&self.folder, blocks.clone(), items)
            .unwrap();
        let flat = FlatBlocks::from_registry(&blocks);
        LocalServer::spawn_saved(config, flat, target).unwrap()
    }
}

fn spawned_stack(client: &Client, wait: Duration) -> (SpawnEntity, SetEntityData) {
    let spawn = client
        .wait_for(wait, |seen| match seen {
            Seen::Spawn(spawn) if spawn.kind == ITEM_KIND => Some(spawn),
            _ => None,
        })
        .expect("an item entity is spawned");
    let data = client
        .wait_for(WAIT, |seen| match seen {
            Seen::Data(data) if data.entity_id == spawn.entity_id => Some(data),
            _ => None,
        })
        .expect("its stack follows");
    (spawn, data)
}

fn stack_of(data: &SetEntityData) -> (i32, i32) {
    assert_eq!(data.entries[0].index, 8);
    let EntityDataValue::ItemStack(slot) = &data.entries[0].value else {
        panic!("not an item stack: {:?}", data.entries[0].value);
    };
    (slot.item_id, slot.count)
}

fn break_target(server: &LocalServer, client: &Client) {
    server.set_block(TARGET, DIRT_STATE).unwrap();
    std::thread::sleep(Duration::from_millis(200));
    client.act(START, TARGET, 1);
    // Dirt takes 15 ticks by hand; the server wants 70 % of that.
    std::thread::sleep(Duration::from_millis(1500));
    client.act(STOP, TARGET, 2);
}

/// The client starts on the first slot, so what it placed from there did not exist.
#[test]
fn the_selected_slot_comes_back_with_the_world() {
    let world = World::new();
    let server = world.serve();
    let client = Client::connect(&server, 7);
    assert_eq!(client.held, Some(0));
    client.send(&play_sb::SetHeldSlot { slot: 3 });
    drop(client);
    server.shutdown().unwrap();

    let server = world.serve();
    assert_eq!(Client::connect(&server, 7).held, Some(3));
    server.shutdown().unwrap();
}

#[test]
fn a_broken_block_becomes_an_item_entity_the_player_picks_up() {
    let world = World::new();
    world.give(7, vec![(20, stack("minecraft:stone", 1))]);
    let server = world.serve();
    let client = Client::connect(&server, 7);
    break_target(&server, &client);

    let (spawn, data) = spawned_stack(&client, WAIT);
    assert_eq!(stack_of(&data), (DIRT, 1));
    assert!((spawn.position[0] - 1.5).abs() <= 0.5);
    assert!((spawn.position[2] - 1.5).abs() <= 0.5);
    assert!(
        spawn.velocity.0[1] > 0.0,
        "the drop pops up: {:?}",
        spawn.velocity
    );

    let seen = client.gather(WAIT, |seen| {
        let has = |f: fn(&Seen) -> bool| seen.iter().any(f);
        has(|s| matches!(s, Seen::Take(_)))
            && has(|s| matches!(s, Seen::Slot(_)))
            && has(|s| matches!(s, Seen::Removed(_)))
    });
    let take = seen
        .iter()
        .find_map(|s| match s {
            Seen::Take(take) => Some(take),
            _ => None,
        })
        .expect("the player picks the item up");
    assert_eq!(take.item_entity_id, spawn.entity_id);
    assert_eq!(take.collector_id, client.entity_id);
    assert_eq!(take.amount, 1);
    let slot = seen
        .iter()
        .find_map(|s| match s {
            Seen::Slot(slot) => Some(slot),
            _ => None,
        })
        .expect("and the inventory slot is reported");
    assert_eq!(
        (slot.slot, slot.item.item_id, slot.item.count),
        (36, DIRT, 1)
    );
    let removed = seen
        .iter()
        .find_map(|s| match s {
            Seen::Removed(removed) => Some(removed),
            _ => None,
        })
        .expect("the entity is removed");
    assert_eq!(removed.entity_ids, vec![spawn.entity_id]);
    server.shutdown().unwrap();
    assert!(read_item_entities(&world.dir()).unwrap().is_empty());
}

#[test]
fn a_paused_world_is_saved_and_closes_when_its_player_vanishes() {
    let world = World::new();
    let config = ServerConfig::default();
    let pause = config.pause.clone();
    let server = world.serve_with(config);
    let client = Client::connect(&server, 7);
    client.send(&play_sb::SetHeldSlot { slot: 3 });
    std::thread::sleep(Duration::from_millis(200));
    pause.want(true);
    let begun = Instant::now();
    let selected = || read_player(&world.dir(), 7).unwrap().map(|p| p.selected);
    while !pause.stands() || selected() != Some(3) {
        assert!(begun.elapsed() < WAIT, "{:?}", selected());
        std::thread::sleep(Duration::from_millis(20));
    }
    // A block of the host's still gets in and is saved, though nothing ticks.
    server.set_block(TARGET, DIRT_STATE).unwrap();
    drop(client);
    server.shutdown().unwrap();
    assert!(begun.elapsed() < WAIT);
    let server = world.serve();
    let block = server.block(TARGET.x, TARGET.y, TARGET.z).unwrap();
    assert_eq!(block, Some(DIRT_STATE));
    server.shutdown().unwrap();
}

#[test]
fn sand_in_the_air_is_on_the_ground_after_loading() {
    const SAND_STATE: u32 = 12;
    let world = World::new();
    let server = world.serve();
    let high = BlockPos {
        y: TARGET.y + 5,
        ..TARGET
    };
    server.set_block(high, SAND_STATE).unwrap();
    // At once, so that it is saved before it is down.
    server.shutdown().unwrap();
    let server = world.serve();
    let block = |pos: BlockPos| server.block(pos.x, pos.y, pos.z).unwrap();
    assert_eq!(block(TARGET), Some(SAND_STATE));
    assert_eq!(block(high), Some(0));
    server.shutdown().unwrap();
}

#[test]
fn an_item_that_does_not_fit_stays_on_the_ground_and_is_saved() {
    let world = World::new();
    world.give(
        8,
        (0..36)
            .map(|slot| (slot, stack("minecraft:stone", 64)))
            .collect(),
    );
    let server = world.serve();
    let client = Client::connect(&server, 8);
    break_target(&server, &client);

    let (spawn, data) = spawned_stack(&client, WAIT);
    assert_eq!(stack_of(&data), (DIRT, 1));
    let taken = client.wait_for(Duration::from_millis(1500), |seen| match seen {
        Seen::Take(take) => Some(take),
        _ => None,
    });
    assert!(taken.is_none(), "a full inventory picks nothing up");
    server.shutdown().unwrap();

    let saved = read_item_entities(&world.dir()).unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].stack.item, "minecraft:dirt");
    assert_eq!(saved[0].stack.count, 1);
    assert!(saved[0].age > 0);

    let server = world.serve();
    let client = Client::connect(&server, 8);
    let (respawn, data) = spawned_stack(&client, WAIT);
    assert_ne!(respawn.entity_id, 0);
    assert_eq!(stack_of(&data), (DIRT, 1));
    assert!((respawn.position[1] - spawn.position[1]).abs() < 1.0);
    server.shutdown().unwrap();
}

#[test]
fn q_throws_an_item_that_cannot_be_picked_up_for_two_seconds() {
    let world = World::new();
    world.give(9, vec![(0, stack("minecraft:stone", 5))]);
    let server = world.serve();
    let client = Client::connect(&server, 9);
    client.send(&play_sb::MovePlayerPosRot {
        x: 0.5,
        y: -60.0,
        z: 0.5,
        yaw: 0.0,
        pitch: 90.0,
        flags: 1,
    });
    std::thread::sleep(Duration::from_millis(300));
    client.act(DROP_ITEM, BlockPos { x: 0, y: 0, z: 0 }, 0);
    let thrown_at = Instant::now();

    let (spawn, data) = spawned_stack(&client, WAIT);
    assert_eq!(stack_of(&data), (STONE, 1));
    let slot = client
        .wait_for(WAIT, |seen| match seen {
            Seen::Slot(slot) => Some(slot),
            _ => None,
        })
        .expect("the held stack shrinks");
    assert_eq!(
        (slot.slot, slot.item.item_id, slot.item.count),
        (36, STONE, 4)
    );
    let speed = spawn.velocity.0;
    assert!(
        speed[1] < -0.1 && speed[2].abs() < 0.05,
        "thrown along the look direction (down at pitch 90): {speed:?}"
    );

    let take = client
        .wait_for(WAIT, |seen| match seen {
            Seen::Take(take) => Some(take),
            _ => None,
        })
        .expect("the item is picked up once the delay is over");
    assert_eq!(take.item_entity_id, spawn.entity_id);
    assert!(
        thrown_at.elapsed() >= Duration::from_millis(1700),
        "the 40 tick pickup delay held for {:?}",
        thrown_at.elapsed()
    );
    server.shutdown().unwrap();
}

#[test]
fn a_thrown_item_moves_and_comes_to_rest() {
    let world = World::new();
    world.give(10, vec![(0, stack("minecraft:stone", 5))]);
    let server = world.serve();
    let client = Client::connect(&server, 10);
    std::thread::sleep(Duration::from_millis(300));
    client.act(DROP_ITEM, BlockPos { x: 0, y: 0, z: 0 }, 0);
    let (spawn, _) = spawned_stack(&client, WAIT);
    let mut moves = 0;
    let mut landed = false;
    client.wait_for(Duration::from_millis(1500), |seen| {
        if let Seen::Moved(moved) = seen
            && moved.entity_id == spawn.entity_id
        {
            moves += 1;
            landed |= moved.on_ground;
        }
        None::<()>
    });
    assert!(moves > 3, "the item flies and falls: {moves} moves");
    assert!(landed, "and lands on the ground");
    server.shutdown().unwrap();
}

/// Protocol status "drop the whole stack".
const DROP_STACK: i32 = 3;

#[test]
fn a_named_item_keeps_its_name_in_the_hand_on_the_ground_and_in_the_file() {
    use base64::Engine;
    use base64::engine::general_purpose::STANDARD_NO_PAD;
    use mako_protocol::v774::nbt::Nbt;
    use mako_protocol::v774::slot::Slot;

    let name = vec![DataComponent::CustomName(Nbt::String("Mine".into()))];
    let mut bytes = Vec::new();
    let named = Slot {
        count: 1,
        item_id: 0,
        added: name.clone(),
        removed: Vec::new(),
    };
    named.write(&mut bytes).unwrap();
    let mut saved = stack("minecraft:stone", 5);
    saved.patch.data = Some(STANDARD_NO_PAD.encode(bytes));
    let world = World::new();
    world.give(7, vec![(0, saved.clone()), (20, saved.clone())]);

    let shown = |client: &Client| {
        let (_, data) = spawned_stack(client, WAIT);
        let EntityDataValue::ItemStack(slot) = &data.entries[0].value else {
            panic!("not an item stack: {:?}", data.entries[0].value);
        };
        (slot.count, slot.added.clone())
    };
    let server = world.serve();
    let client = Client::connect(&server, 7);
    client.act(DROP_STACK, TARGET, 1);
    assert_eq!(shown(&client), (5, name.clone()));
    drop(client);
    server.shutdown().unwrap();

    let ground = read_item_entities(&world.dir()).unwrap();
    assert_eq!(ground.len(), 1);
    assert!(ground[0].stack.patch.data.is_some());
    let player = read_player(&world.dir(), 7).unwrap().unwrap();
    let kept: Vec<_> = player.inventory.iter().map(|slot| slot.slot).collect();
    assert_eq!(kept, [20]);
    assert!(player.inventory[0].stack.patch.data.is_some());

    let server = world.serve();
    let client = Client::connect(&server, 8);
    assert_eq!(shown(&client), (5, name));
    drop(client);
    server.shutdown().unwrap();
}

#[test]
fn a_book_keeps_what_was_written_in_it() {
    let world = World::new();
    world.give(7, vec![(0, stack("minecraft:writable_book", 1))]);
    let written = |client: &Client, title: Option<&str>| {
        client.send(&EditBook {
            slot: 0,
            pages: vec!["one".into(), "two".into()],
            title: title.map(Into::into),
        });
        let told = client.wait_for(WAIT, |seen| match seen {
            Seen::Slot(told) if !told.item.added.is_empty() => Some(told.item),
            _ => None,
        });
        told.expect("the client is told what is in the book").added
    };
    // Thrown out of the hand of the next visit, so that it comes out of the file.
    let after_loading = || {
        let server = world.serve();
        let client = Client::connect(&server, 7);
        client.act(DROP_STACK, TARGET, 1);
        let (_, data) = spawned_stack(&client, WAIT);
        let EntityDataValue::ItemStack(slot) = &data.entries[0].value else {
            panic!("not an item stack: {:?}", data.entries[0].value);
        };
        let content = slot.added.clone();
        drop(client);
        server.shutdown().unwrap();
        content
    };

    let server = world.serve();
    let client = Client::connect(&server, 7);
    let pages = written(&client, None);
    assert!(matches!(&pages[..], [DataComponent::WritableBookContent(p)] if p.len() == 2));
    drop(client);
    server.shutdown().unwrap();
    assert_eq!(after_loading(), pages);

    let world = World::new();
    world.give(7, vec![(0, stack("minecraft:writable_book", 1))]);
    let server = world.serve();
    let client = Client::connect(&server, 7);
    let signed = written(&client, Some("Diary"));
    let [DataComponent::WrittenBookContent(book)] = &signed[..] else {
        panic!("not signed: {signed:?}");
    };
    assert_eq!((&*book.title.raw, &*book.author), ("Diary", "Dropper"));
    drop(client);
    server.shutdown().unwrap();
    let saved = read_player(&world.dir(), 7).unwrap().unwrap();
    assert_eq!(saved.inventory[0].stack.item, "minecraft:written_book");
    assert!(saved.inventory[0].stack.patch.data.is_some());
}
