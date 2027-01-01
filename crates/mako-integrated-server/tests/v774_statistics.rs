//! Plays what `tools/server-probe/stats.py` played to the real 1.21.11 server in a world of ours and
//! asks for the statistics at the same places. The names and numbers of the statistics are ones of
//! this test, in an order that is not the game's.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use mako_integrated_server::v774::{
    BUILT_IN, DATA_DIR, EntityIds, FlatBlocks, GameData, ItemPatch, LocalConnection, LocalServer,
    MobKind, Pause, PlayerDataV774, RecipeBook, SavedItemV774, SavedSlotV774, SavesV774,
    ServerConfig, WorldTypeV774, read_player, write_player,
};
use mako_integrated_server::{GameMode, now_ms};
use mako_protocol::packet::{Handshake, NextState, Packet, packet_id};
use mako_protocol::v774::PROTOCOL;
use mako_protocol::v774::configuration::clientbound as cfg_cb;
use mako_protocol::v774::configuration::serverbound as cfg_sb;
use mako_protocol::v774::entities::clientbound::OpenScreen;
use mako_protocol::v774::entities::serverbound::{
    CloseContainer, ContainerClick, PlayerAction, PlayerCommand, UseItem, UseItemOn,
};
use mako_protocol::v774::hud::clientbound::Statistics;
use mako_protocol::v774::login::{LoginAcknowledged, LoginStart, LoginSuccess};
use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::play::BlockPos;
use mako_protocol::v774::play::clientbound as play_cb;
use mako_protocol::v774::play::serverbound as play_sb;
use mako_protocol::v774::slot::Slot;
use mako_protocol::v774::slot::clientbound::{ContainerSetContent, ContainerSetSlot};
use mako_protocol::v774::slot::serverbound::SetCreativeModeSlot;
use mako_world_v774::{BlockRegistry, ItemRegistry};
use serde_json::{Map, Value, json};

const WAIT: Duration = Duration::from_secs(10);
const TICK: Duration = Duration::from_millis(50);
const UUID: u128 = 0x1234;
const ASK_STATISTICS: i32 = 1;
const RESPAWN: i32 = 0;

const KINDS: [&str; 9] = [
    "custom",
    "killed_by",
    "dropped",
    "picked_up",
    "broken",
    "killed",
    "used",
    "crafted",
    "mined",
];
const CUSTOM: [&str; 15] = [
    "drop",
    "interact_with_crafting_table",
    "open_chest",
    "deaths",
    "time_since_rest",
    "sneak_time",
    "jump",
    "time_since_death",
    "total_world_time",
    "walk_one_cm",
    "sprint_one_cm",
    "fall_one_cm",
    "fly_one_cm",
    "leave_game",
    "play_time",
];

fn repo(path: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../mako-difftest/traces")
        .join(path)
}

fn read(path: &str) -> Value {
    serde_json::from_slice(&std::fs::read(repo(path)).unwrap()).unwrap()
}

fn named(names: &[&str]) -> Vec<String> {
    names.iter().map(|n| format!("minecraft:{n}")).collect()
}

struct Game {
    blocks: Arc<BlockRegistry>,
    items: Arc<ItemRegistry>,
    recipes: Arc<RecipeBook>,
    data: Arc<GameData>,
    /// The names of the blocks and items by their numbers.
    block_names: Vec<String>,
    item_names: Vec<String>,
}

static GAME: LazyLock<Game> = LazyLock::new(Game::new);

impl Game {
    fn new() -> Self {
        let list = std::fs::read_to_string(repo("1.21.11-block-place-probe/blocks.txt")).unwrap();
        let mut report = Map::new();
        let mut block_names = Vec::new();
        for line in list.lines() {
            let fields: Vec<&str> = line.split('|').collect();
            block_names.push(format!("minecraft:{}", fields[0]));
            report.insert(block_names.last().unwrap().clone(), states(&fields));
        }
        let report = Value::Object(report).to_string();
        let blocks = Arc::new(BlockRegistry::from_blocks_report(report.as_bytes()).unwrap());

        let item_names: Vec<String> = read("1.21.11-crafting/items.json")
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["name"].as_str().unwrap().to_owned())
            .collect();
        let sizes = read("1.21.11-crafting/items.json");
        let listing = item_names.iter().zip(sizes.as_array().unwrap());
        let listing = listing.map(|(name, item)| {
            let size = i32::try_from(item["max"].as_i64().unwrap()).unwrap();
            let mut components = components(name);
            if block_names.contains(name) {
                let key = name.replace("minecraft:", "block.minecraft.");
                components.insert("minecraft:item_name".into(), json!({ "translate": key }));
            }
            (name.clone(), size, components)
        });
        let items = Arc::new(ItemRegistry::from_listing(listing));
        let recipes = Arc::new(recipes(&items));
        let data = Arc::new(game_data(&block_names, &item_names));
        Self {
            blocks,
            items,
            recipes,
            data,
            block_names,
            item_names,
        }
    }
}

fn states(fields: &[&str]) -> Value {
    let properties: Vec<(&str, Vec<&str>)> = fields[1]
        .split(';')
        .filter_map(|p| p.split_once(':'))
        .map(|(key, values)| (key, values.split(',').collect()))
        .collect();
    let first: u32 = fields[2].parse().unwrap();
    let default: u32 = fields[3].parse().unwrap();
    let count: usize = properties.iter().map(|(_, values)| values.len()).product();
    let states = (0..count).map(|index| {
        let mut rest = index;
        let mut given = Map::new();
        for (key, values) in properties.iter().rev() {
            given.insert((*key).into(), values[rest % values.len()].into());
            rest /= values.len();
        }
        let id = first + u32::try_from(index).unwrap();
        json!({"id": id, "default": id == default, "properties": given})
    });
    json!({ "states": states.collect::<Vec<_>>() })
}

/// What the scenes need of the item components in the player's jar. The numbers of the pickaxe and
/// the apple are in the Minecraft Wiki, pages "Pickaxe" and "Apple".
fn components(name: &str) -> Map<String, Value> {
    let components = match name {
        "minecraft:diamond_pickaxe" => json!({"minecraft:tool": {"rules": [
            {"blocks": "#minecraft:mineable/pickaxe", "speed": 8.0, "correct_for_drops": true}
        ]}}),
        "minecraft:wooden_sword" => json!({"minecraft:tool": {"rules": []}}),
        "minecraft:iron_helmet" => json!({"minecraft:equippable": {"slot": "head"}}),
        "minecraft:apple" => json!({
            "minecraft:consumable": {},
            "minecraft:food": {"nutrition": 4, "saturation": 2.4}
        }),
        _ => json!({}),
    };
    components.as_object().unwrap().clone()
}

fn recipes(items: &ItemRegistry) -> RecipeBook {
    let trace = read("1.21.11-crafting/c01_axe_and_mirror.json");
    let resources = trace["resources"].as_object().unwrap();
    let files: Vec<Vec<u8>> = resources
        .iter()
        .filter(|(path, text)| path.contains("/recipe/") && text.is_string())
        .map(|(_, text)| text.as_str().unwrap().as_bytes().to_vec())
        .collect();
    RecipeBook::load(items, &files, &mut |tag| {
        let path = format!(
            "data/minecraft/tags/item/{}.json",
            tag.strip_prefix("minecraft:")?
        );
        Some(resources.get(&path)?.as_str()?.as_bytes().to_vec())
    })
}

fn game_data(blocks: &[String], items: &[String]) -> GameData {
    let sent = [
        "chat_type",
        "trim_pattern",
        "trim_material",
        "wolf_variant",
        "wolf_sound_variant",
        "pig_variant",
        "frog_variant",
        "cat_variant",
        "cow_variant",
        "chicken_variant",
        "zombie_nautilus_variant",
        "painting_variant",
        "dimension_type",
        "damage_type",
        "banner_pattern",
        "enchantment",
        "jukebox_song",
        "instrument",
        "test_environment",
        "test_instance",
        "dialog",
        "timeline",
    ];
    let files: Vec<String> = sent
        .iter()
        .map(|registry| format!("{DATA_DIR}{registry}/one.json"))
        .collect();
    let built_in: Vec<Vec<String>> = BUILT_IN
        .iter()
        .map(|registry| match *registry {
            "minecraft:block" => blocks.to_vec(),
            "minecraft:item" => items.to_vec(),
            "minecraft:stat_type" => named(&KINDS),
            "minecraft:custom_stat" => named(&CUSTOM),
            "minecraft:entity_type" => entity_names(),
            _ => named(&["one"]),
        })
        .collect();
    GameData::read(&files, &HashMap::new(), &built_in).unwrap()
}

/// In the order of the numbers that a world without the game's data gives them.
fn entity_names() -> Vec<String> {
    let ids = EntityIds::default();
    let mut names = BTreeMap::from([
        (ids.player, "minecraft:player"),
        (ids.item, "minecraft:item"),
        (ids.experience_orb, "minecraft:experience_orb"),
        (ids.arrow, "minecraft:arrow"),
        (ids.lightning_bolt, "minecraft:lightning_bolt"),
        (ids.falling_block, "minecraft:falling_block"),
    ]);
    names.extend(MobKind::ALL.map(|kind| (ids.mob(kind), kind.name())));
    names.into_values().map(str::to_owned).collect()
}

type Counts = BTreeMap<String, i64>;

struct Player {
    connection: LocalConnection,
    entity: i32,
    position: [f64; 3],
    window: i32,
    state_id: i32,
    sequence: i32,
    answer: Option<Counts>,
    answers: usize,
    /// The age of the world, once a second.
    age: Option<i64>,
    said: Vec<Nbt>,
    counted: Counts,
    next: Instant,
}

impl Player {
    fn join(server: &LocalServer) -> Self {
        let mut player = Self {
            connection: server.connect().unwrap(),
            entity: 0,
            position: [0.0; 3],
            window: 0,
            state_id: 0,
            sequence: 0,
            answer: None,
            answers: 0,
            age: None,
            said: Vec::new(),
            counted: Counts::new(),
            next: Instant::now(),
        };
        player.send(&Handshake {
            protocol_version: PROTOCOL,
            server_address: "localhost".into(),
            server_port: 25565,
            next_state: NextState::Login,
        });
        player.send(&LoginStart {
            name: "Counter".into(),
            uuid: UUID,
        });
        LoginSuccess::decode(&player.receive()).unwrap();
        player.send(&LoginAcknowledged);
        loop {
            match packet_id(&player.receive()).unwrap() {
                cfg_cb::KnownPacks::ID => {
                    player.send(&cfg_sb::ClientInformation::default());
                    player.send(&cfg_sb::KnownPacks { packs: Vec::new() });
                }
                cfg_cb::FinishConfiguration::ID => break,
                _ => {}
            }
        }
        player.send(&cfg_sb::AcknowledgeFinishConfiguration);
        loop {
            let payload = player.receive();
            player.heard(&payload);
            if packet_id(&payload).unwrap() == play_cb::SyncPosition::ID {
                break;
            }
        }
        player.send(&play_sb::PlayerLoaded);
        player.next = Instant::now();
        player.tick(5);
        player
    }

    fn send(&self, packet: &impl Packet) {
        self.connection.send(packet.encode().unwrap()).unwrap();
    }

    fn receive(&self) -> Vec<u8> {
        self.connection.recv_timeout(WAIT).unwrap()
    }

    fn heard(&mut self, payload: &[u8]) {
        match packet_id(payload).unwrap() {
            play_cb::Login::ID => {
                self.entity = play_cb::Login::decode(payload).unwrap().entity_id;
            }
            play_cb::SyncPosition::ID => {
                let sync = play_cb::SyncPosition::decode(payload).unwrap();
                for axis in 0..3 {
                    let from = if sync.relative & 1 << axis == 0 {
                        0.0
                    } else {
                        self.position[axis]
                    };
                    self.position[axis] = from + sync.position[axis];
                }
                self.send(&play_sb::ConfirmTeleport {
                    teleport_id: sync.teleport_id,
                });
                let [x, y, z] = self.position;
                self.send(&play_sb::MovePlayerPosRot {
                    x,
                    y,
                    z,
                    yaw: sync.yaw,
                    pitch: sync.pitch,
                    flags: 0,
                });
            }
            OpenScreen::ID => {
                self.window = OpenScreen::decode(payload).unwrap().container_id;
            }
            ContainerSetContent::ID => {
                let content = ContainerSetContent::decode(payload).unwrap();
                if content.container_id == self.window {
                    self.state_id = content.state_id;
                }
            }
            ContainerSetSlot::ID => {
                let set = ContainerSetSlot::decode(payload).unwrap();
                if set.container_id == self.window {
                    self.state_id = set.state_id;
                }
            }
            play_cb::SystemChat::ID => {
                let line = play_cb::SystemChat::decode(payload).unwrap();
                self.said.push(line.content);
            }
            play_cb::UpdateTime::ID => {
                self.age = Some(play_cb::UpdateTime::decode(payload).unwrap().world_age);
            }
            Statistics::ID => {
                let answer = Statistics::decode(payload).unwrap();
                self.answer = Some(self.read_answer(&answer));
                self.answers += 1;
            }
            _ => {}
        }
    }

    fn read_answer(&self, answer: &Statistics) -> Counts {
        let mut counts = Counts::new();
        for entry in &answer.entries {
            let at = |id: i32| usize::try_from(id).unwrap();
            let kind = KINDS[at(entry.category_id)];
            let what = match kind {
                "custom" => named(&CUSTOM)[at(entry.statistic_id)].clone(),
                "mined" => GAME.block_names[at(entry.statistic_id)].clone(),
                "killed" | "killed_by" => entity_names()[at(entry.statistic_id)].clone(),
                _ => GAME.item_names[at(entry.statistic_id)].clone(),
            };
            let name = format!("minecraft:{kind}:{what}");
            let twice = counts.insert(name.clone(), i64::from(entry.value));
            assert_eq!(twice, None, "{name} is in the answer twice");
        }
        counts
    }

    fn until(&mut self, end: Instant) {
        loop {
            let left = end.saturating_duration_since(Instant::now());
            match self.connection.recv_timeout(left) {
                Ok(payload) => self.heard(&payload),
                Err(_) => return,
            }
        }
    }

    fn tick(&mut self, count: u64) {
        for _ in 0..count {
            self.send(&play_sb::ClientTickEnd);
            self.next = (self.next + TICK).max(Instant::now());
            self.until(self.next);
        }
    }

    /// What the server answers to a request.
    fn answer(&mut self) -> Option<Counts> {
        self.answer = None;
        self.send(&play_sb::ClientCommand {
            action: ASK_STATISTICS,
        });
        let end = Instant::now() + Duration::from_secs(3);
        while self.answer.is_none() && Instant::now() < end {
            self.until(Instant::now() + Duration::from_millis(5));
        }
        self.answer.take()
    }

    /// How much everything in the next answer has grown.
    fn counted_since(&mut self) -> Option<Counts> {
        let answer = self.answer()?;
        let grown = answer.into_iter().map(|(name, value)| {
            let before = self.counted.insert(name.clone(), value).unwrap_or(0);
            (name, value - before)
        });
        Some(grown.filter(|(_, value)| *value != 0).collect())
    }

    fn count(&mut self, item: &str) -> i64 {
        self.said.clear();
        let command = format!("clear @s minecraft:{item} 0");
        self.step(&json!(["cmd", command]));
        let end = Instant::now() + WAIT;
        loop {
            for line in &self.said {
                let key = line.get("translate").and_then(Nbt::as_str).unwrap_or("");
                if key.starts_with("commands.clear.test") {
                    let Some(Nbt::List(with)) = line.get("with") else {
                        panic!("{line:?}");
                    };
                    let count = with[0].get("").unwrap_or(&with[0]);
                    let Nbt::Int(count) = count else {
                        panic!("{line:?}");
                    };
                    return i64::from(*count);
                }
                if format!("{line:?}").contains("clear.failed") {
                    return 0;
                }
            }
            assert!(Instant::now() < end, "no answer to a command");
            self.tick(1);
        }
    }

    /// An answer, and the age of the world at that time.
    fn answer_with_age(&mut self) -> (Counts, i64) {
        self.age = None;
        let end = Instant::now() + WAIT;
        while self.age.is_none() && Instant::now() < end {
            self.until(Instant::now() + Duration::from_millis(2));
        }
        let age = self.age.expect("the time of the world");
        (self.answer().expect("an answer to the request"), age)
    }

    fn step(&mut self, step: &Value) {
        let word = step[0].as_str().unwrap();
        let int = |index: usize| i32::try_from(step[index].as_i64().unwrap()).unwrap();
        let float = |index: usize| step[index].as_f64().unwrap() as f32;
        let cell = |index: usize| {
            let at = |axis: usize| i32::try_from(step[index][axis].as_i64().unwrap()).unwrap();
            BlockPos {
                x: at(0),
                y: at(1),
                z: at(2),
            }
        };
        let flag = |index: usize| match &step[index] {
            Value::Bool(value) => *value,
            value => value.as_i64() == Some(1),
        };
        match word {
            "cmd" => {
                let command = step[1].as_str().unwrap().into();
                self.send(&play_sb::ChatCommand { command });
                self.tick(2);
            }
            "tick" => self.tick(step[1].as_u64().unwrap()),
            "move" => {
                self.position = [0, 1, 2].map(|axis| step[1][axis].as_f64().unwrap());
                let [x, y, z] = self.position;
                self.send(&play_sb::MovePlayerPos {
                    x,
                    y,
                    z,
                    flags: u8::from(flag(2)),
                });
                self.tick(1);
            }
            "turn" => {
                self.position = [0, 1, 2].map(|axis| step[1][axis].as_f64().unwrap());
                let [x, y, z] = self.position;
                self.send(&play_sb::MovePlayerPosRot {
                    x,
                    y,
                    z,
                    yaw: float(2),
                    pitch: 0.0,
                    flags: u8::from(flag(3)),
                });
                self.tick(1);
            }
            "look" => {
                self.send(&play_sb::MovePlayerRot {
                    yaw: float(1),
                    pitch: float(2),
                    flags: 1,
                });
                self.tick(1);
            }
            "ground" => {
                self.send(&play_sb::MovePlayerStatusOnly {
                    flags: u8::from(flag(1)),
                });
                self.tick(1);
            }
            "input" => {
                self.send(&play_sb::PlayerInput {
                    inputs: u8::try_from(int(1)).unwrap(),
                });
                self.tick(1);
            }
            "command" => {
                self.send(&PlayerCommand {
                    entity_id: self.entity,
                    action: int(1),
                    jump_boost: 0,
                });
                self.tick(1);
            }
            "fly" => {
                self.send(&play_sb::PlayerAbilities {
                    flags: if flag(1) { 2 } else { 0 },
                });
                self.tick(1);
            }
            "action" => {
                self.sequence += 1;
                self.send(&PlayerAction {
                    status: int(1),
                    location: cell(2),
                    face: 1,
                    sequence: self.sequence,
                });
                self.tick(1);
            }
            "use_on" => {
                self.sequence += 1;
                let direction = int(2);
                let cursor = [
                    [0.5, 0.0, 0.5],
                    [0.5, 1.0, 0.5],
                    [0.5, 0.5, 0.0],
                    [0.5, 0.5, 1.0],
                    [0.0, 0.5, 0.5],
                    [1.0, 0.5, 0.5],
                ][usize::try_from(direction).unwrap()];
                self.send(&UseItemOn {
                    hand: 0,
                    location: cell(1),
                    direction,
                    cursor,
                    inside_block: false,
                    world_border_hit: false,
                    sequence: self.sequence,
                });
                self.tick(2);
            }
            "use" => {
                self.sequence += 1;
                self.send(&UseItem {
                    hand: 0,
                    sequence: self.sequence,
                    yaw: float(1),
                    pitch: float(2),
                });
                self.tick(1);
            }
            "hold" => {
                self.send(&play_sb::SetHeldSlot {
                    slot: i16::try_from(int(1)).unwrap(),
                });
                self.tick(1);
            }
            "click" => {
                self.send(&ContainerClick {
                    container_id: self.window,
                    state_id: self.state_id,
                    slot: i16::try_from(int(1)).unwrap(),
                    button: i8::try_from(int(2)).unwrap(),
                    mode: int(3),
                    changed_slots: Vec::new(),
                    cursor: None,
                });
                self.tick(2);
            }
            "creative" => {
                let name = step[2].as_str().unwrap();
                self.send(&SetCreativeModeSlot {
                    slot: i16::try_from(int(1)).unwrap(),
                    item: Slot {
                        count: int(3),
                        item_id: i32::from(GAME.items.index(name).unwrap()),
                        ..Slot::empty()
                    },
                });
                self.tick(1);
            }
            "close" => {
                self.send(&CloseContainer {
                    container_id: self.window,
                });
                self.window = 0;
                self.tick(2);
            }
            "respawn" => {
                self.send(&play_sb::ClientCommand { action: RESPAWN });
                self.tick(10);
                self.send(&play_sb::PlayerLoaded);
                self.tick(5);
            }
            _ => panic!("no step {word}"),
        }
    }
}

struct World {
    dir: tempfile::TempDir,
    folder: String,
}

impl World {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let saves = SavesV774::new(Some(dir.path().to_path_buf()));
        let (folder, _) = saves
            .create(
                "Counted",
                0,
                GameMode::Survival,
                WorldTypeV774::Flat,
                now_ms(),
            )
            .unwrap();
        saves.set_commands(&folder, true).unwrap();
        Self { dir, folder }
    }

    fn open(&self) -> LocalServer {
        self.open_with(Arc::default())
    }

    fn open_with(&self, pause: Arc<Pause>) -> LocalServer {
        let (blocks, items) = (GAME.blocks.clone(), GAME.items.clone());
        let saves = SavesV774::new(Some(self.dir.path().to_path_buf()));
        let target = saves
            .open_locked(&self.folder, blocks.clone(), items)
            .unwrap();
        let config = ServerConfig {
            recipes: GAME.recipes.clone(),
            data: Some(GAME.data.clone()),
            one_player: true,
            pause,
            ..ServerConfig::default()
        };
        LocalServer::spawn_saved(config, FlatBlocks::from_registry(&blocks), target).unwrap()
    }
}

/// The general statistics this test compares. What a player walks and fights comes later.
const COMPARED: [&str; 4] = ["jump", "drop", "deaths", "leave_game"];
const CLOCKS: [&str; 5] = [
    "play_time",
    "total_world_time",
    "time_since_death",
    "time_since_rest",
    "sneak_time",
];

fn general(name: &str) -> String {
    format!("minecraft:custom:minecraft:{name}")
}

fn compared(name: &str) -> bool {
    !name.starts_with("minecraft:custom:") || COMPARED.iter().any(|one| name == general(one))
}

fn recorded(scene: &str) -> Vec<Value> {
    let recording = read("1.21.11-statistics/statistics.json");
    let scenes = recording["scenes"].as_array().unwrap();
    let scene = scenes.iter().find(|s| s["name"] == scene).unwrap();
    scene["steps"].as_array().unwrap().clone()
}

/// A `/setblock` that names only some properties of a block. Our command wants all of them.
fn set_state(server: &LocalServer, command: &str) {
    let words: Vec<&str> = command.split(' ').collect();
    let (name, properties) = words[4].trim_end_matches(']').split_once('[').unwrap();
    let mut state = GAME.blocks.default_state(name).unwrap();
    for property in properties.split(',') {
        let (key, value) = property.split_once('=').unwrap();
        state = GAME.blocks.with_property(state, key, value).unwrap();
    }
    let [x, y, z] = [1, 2, 3].map(|axis| words[axis].parse().unwrap());
    server.set_block(BlockPos { x, y, z }, state).unwrap();
    assert_eq!(server.block(x, y, z).unwrap(), Some(state), "{command}");
}

/// Plays a scene in a new world. What differs from the recording comes back, a line for each.
fn play(scene: &str) -> Vec<String> {
    let world = World::new();
    let server = world.open();
    let mut player = Player::join(&server);
    for command in ["tp @s 0.5 -60 0.5", "time set 1000"] {
        player.step(&json!(["cmd", command]));
    }
    player.step(&json!(["ground", 1]));
    let mut wrong = Vec::new();
    let mut asked = 0;
    for step in recorded(scene) {
        match step[0].as_str().unwrap() {
            "stats" => {
                player.tick(3);
                let Some(mut ours) = player.counted_since() else {
                    wrong.push(format!("{scene}: no answer to the request"));
                    continue;
                };
                ours.retain(|name, _| compared(name));
                let real: Counts = step[1]
                    .as_object()
                    .unwrap()
                    .iter()
                    .filter(|(name, _)| compared(name))
                    .map(|(name, value)| (name.clone(), value.as_i64().unwrap()))
                    .collect();
                // The first answer holds what came before the scene.
                if asked > 0 && ours != real {
                    wrong.push(format!("{scene}, answer {asked}: {ours:?}, real {real:?}"));
                }
                asked += 1;
            }
            "is" => {
                let at = |axis: usize| i32::try_from(step[1][axis].as_i64().unwrap()).unwrap();
                let state = server.block(at(0), at(1), at(2)).unwrap();
                let name = GAME.blocks.short_name(state.unwrap());
                let there = name == step[2].as_str();
                assert_eq!(
                    Some(there),
                    step[3].as_bool(),
                    "{scene}: {step} is {name:?}"
                );
            }
            "have" => {
                // Ours counts neither the cursor nor the grid right, so everything goes back first.
                player.step(&json!(["close"]));
                let has = player.count(step[1].as_str().unwrap());
                assert_eq!(Some(has), step[2].as_i64(), "{scene}: {step}");
            }
            "cmd" if step[1].as_str().unwrap().contains('[') => {
                set_state(&server, step[1].as_str().unwrap());
                player.tick(2);
            }
            _ => player.step(&step),
        }
    }
    server.shutdown().unwrap();
    wrong
}

fn play_all(scenes: &[&str]) {
    let wrong: Vec<String> = std::thread::scope(|scope| {
        let playing: Vec<_> = scenes
            .iter()
            .map(|scene| scope.spawn(move || play(scene)))
            .collect();
        playing
            .into_iter()
            .flat_map(|scene| scene.join().unwrap())
            .collect()
    });
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

fn jump(player: &mut Player) {
    player.step(&json!(["move", [0.5, -59.58, 0.5], false]));
    player.step(&json!(["move", [0.5, -60.0, 0.5], true]));
}

fn joined(world: &World) -> (LocalServer, Player) {
    let server = world.open();
    let mut player = Player::join(&server);
    player.step(&json!(["cmd", "tp @s 0.5 -60 0.5"]));
    player.step(&json!(["ground", 1]));
    (server, player)
}

/// The real server tells everything once after the player came in, and after that only what has
/// changed since the last answer, always with the whole number.
#[test]
fn an_answer_holds_what_changed_since_the_last_one() {
    let world = World::new();
    let (server, mut player) = joined(&world);
    jump(&mut player);
    let first = player.answer().expect("an answer to the request");
    assert_eq!(first.get(&general("jump")), Some(&1), "{first:?}");
    assert!(first.values().all(|&value| value > 0), "{first:?}");
    player.tick(3);
    let second = player.answer().unwrap();
    let clocks = [
        "play_time",
        "total_world_time",
        "time_since_death",
        "time_since_rest",
    ];
    let mut clocks = clocks.map(general);
    clocks.sort();
    assert_eq!(second.keys().cloned().collect::<Vec<_>>(), clocks);
    jump(&mut player);
    let third = player.answer().unwrap();
    assert_eq!(third.get(&general("jump")), Some(&2), "{third:?}");
    // Every request gets its answer, also when there is nothing to tell.
    player.answers = 0;
    for _ in 0..6 {
        player.send(&play_sb::ClientCommand {
            action: ASK_STATISTICS,
        });
    }
    player.tick(5);
    assert_eq!(player.answers, 6);
    server.shutdown().unwrap();
}

/// How late an answer may be, in ticks, when the computer is busy.
const LATE: i64 = 5;

fn close(left: i64, right: i64) -> bool {
    (left - right).abs() <= LATE
}

#[test]
fn the_clocks_count_every_tick_in_every_mode() {
    let world = World::new();
    let (server, mut player) = joined(&world);
    let mut sneaked_before = 0;
    for mode in ["survival", "creative", "spectator"] {
        player.step(&json!(["cmd", format!("gamemode {mode} @s")]));
        let (before, began) = player.answer_with_age();
        player.step(&json!(["input", 0x20]));
        player.tick(60);
        player.step(&json!(["input", 0]));
        let (after, ended) = player.answer_with_age();
        for clock in &CLOCKS[..4] {
            let clock = general(clock);
            let passed = after[&clock] - before[&clock];
            assert!(close(passed, ended - began), "{mode}: {clock} {passed}");
        }
        let sneaked = after[&general("sneak_time")] - sneaked_before;
        assert!(close(sneaked, 61), "{mode}: sneaked for {sneaked}");
        sneaked_before += sneaked;
    }
    server.shutdown().unwrap();
}

/// The pause menu holds every clock but one (the real client, run 53174429120): the time played
/// stayed at 3.35 s while the time with the world open went from 4.0 s to 0.61 min.
#[test]
fn only_the_time_with_the_world_open_goes_on_in_the_pause() {
    let world = World::new();
    let pause = Arc::new(Pause::default());
    let server = world.open_with(pause.clone());
    let mut player = Player::join(&server);
    player.tick(5);
    pause.want(true);
    player.tick(5);
    assert!(pause.stands());
    let before = player.answer().expect("an answer in the pause");
    player.tick(60);
    let after = player.answer().unwrap();
    let open = general("total_world_time");
    assert_eq!(after.keys().collect::<Vec<_>>(), [&open], "{after:?}");
    assert!(close(after[&open] - before[&open], 60), "{after:?}");
    server.shutdown().unwrap();
}

#[test]
fn a_death_starts_two_clocks_again_and_one_of_them_waits_for_the_respawn() {
    let world = World::new();
    let (server, mut player) = joined(&world);
    player.tick(40);
    let before = player.answer().expect("an answer to the request");
    assert!(before[&general("time_since_death")] > 40);
    player.step(&json!(["cmd", "kill @s"]));
    let (_, died) = player.answer_with_age();
    player.tick(40);
    let (dead, now) = player.answer_with_age();
    assert!(!dead.contains_key(&general("time_since_death")), "{dead:?}");
    let rested = dead[&general("time_since_rest")];
    assert!((now - died..now - died + 30).contains(&rested), "{rested}");
    player.step(&json!(["respawn"]));
    let (alive, later) = player.answer_with_age();
    let rested = alive[&general("time_since_rest")];
    let lived = alive[&general("time_since_death")];
    assert!(lived < rested && lived <= later - now + LATE, "{alive:?}");
    assert!(
        alive[&general("play_time")] > dead[&general("play_time")],
        "{alive:?}"
    );
    server.shutdown().unwrap();
}

/// The numbers go on when the world is opened again, and leaving it is counted.
#[test]
fn the_statistics_are_kept_with_the_world() {
    let world = World::new();
    let (server, mut player) = joined(&world);
    jump(&mut player);
    let before = player.answer().expect("an answer to the request");
    drop(player);
    server.shutdown().unwrap();
    for left in 1..=2 {
        let (server, mut player) = joined(&world);
        let after = player.answer().unwrap();
        assert_eq!(after.get(&general("jump")), Some(&1), "{after:?}");
        assert_eq!(after.get(&general("leave_game")), Some(&left), "{after:?}");
        for clock in &CLOCKS[..4] {
            let clock = general(clock);
            assert!(after[&clock] > before[&clock], "{clock}: {after:?}");
        }
        drop(player);
        server.shutdown().unwrap();
    }
}

fn player_with_a_stone() -> PlayerDataV774 {
    let mut data = PlayerDataV774::new();
    data.experience = 7;
    data.inventory.push(SavedSlotV774 {
        slot: 3,
        stack: SavedItemV774 {
            item: "minecraft:stone".into(),
            count: 5,
            patch: ItemPatch::default(),
        },
    });
    data
}

#[test]
fn a_world_from_before_the_statistics_starts_them_at_zero() {
    let world = World::new();
    let dir = world.dir.path().join(&world.folder);
    write_player(&dir, UUID, &player_with_a_stone()).unwrap();
    let (server, mut player) = joined(&world);
    let first = player.answer().expect("an answer to the request");
    assert!(first[&general("play_time")] < 200, "{first:?}");
    assert!(first.keys().all(|name| !compared(name)), "{first:?}");
    drop(player);
    server.shutdown().unwrap();
    let kept = read_player(&dir, UUID).unwrap().unwrap();
    let before = player_with_a_stone();
    assert_eq!(
        (kept.inventory, kept.experience),
        (before.inventory, before.experience)
    );
}

/// A damaged file costs the numbers, never the world or the player.
#[test]
fn a_damaged_statistics_file_is_kept_aside() {
    let world = World::new();
    let dir = world.dir.path().join(&world.folder);
    write_player(&dir, UUID, &player_with_a_stone()).unwrap();
    let file = dir.join("stats").join(format!("{UUID:032x}.json"));
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, b"{\"stats\": [").unwrap();
    let (server, mut player) = joined(&world);
    let first = player.answer().expect("an answer to the request");
    assert!(first[&general("play_time")] < 200, "{first:?}");
    drop(player);
    server.shutdown().unwrap();
    let aside = std::fs::read(file.with_extension("json.damaged")).unwrap();
    assert_eq!(aside, b"{\"stats\": [");
    let kept = read_player(&dir, UUID).unwrap().unwrap();
    assert_eq!(kept.inventory, player_with_a_stone().inventory);
}

#[test]
fn jumps() {
    play_all(&[
        "jump",
        "jump_low",
        "jump_on_ground",
        "jump_still",
        "jump_key",
        "jump_air",
        "jump_sprint",
        "jump_with_look",
        "jump_creative",
        "jump_spectator",
    ]);
}

/// Only what the player gets something for, or could, and never in Creative.
#[test]
fn blocks_that_are_mined() {
    play_all(&[
        "mined",
        "mined_plant",
        "mined_early",
        "mined_tool",
        "mined_wrong_tool",
        "mined_with_block",
        "mined_for_nothing",
        "mined_creative",
        "mined_adventure",
        "mined_door",
        "mined_under",
    ]);
}

#[test]
fn items_that_are_used() {
    play_all(&[
        "used_block",
        "used_block_in_the_way",
        "used_block_creative",
        "used_block_adventure",
        "used_torch",
        "used_door",
        "used_sign",
        "used_bed",
        "used_on_nothing",
        "used_last_one",
        "used_at_window",
        "used_sneaking",
        "used_lever",
        "used_slab_twice",
        "used_food_creative",
        "used_armour",
    ]);
}

#[test]
fn items_that_are_crafted() {
    play_all(&[
        "crafted",
        "crafted_all",
        "crafted_key",
        "crafted_throw",
        "crafted_twice",
        "crafted_table",
        "crafted_creative",
        "crafted_full",
        "crafted_little_room",
    ]);
}

#[test]
fn items_that_are_dropped_and_picked_up() {
    play_all(&[
        "dropped_key",
        "dropped_empty",
        "dropped_window",
        "dropped_slot",
        "dropped_close",
        "dropped_close_full",
        "dropped_creative",
        "dropped_different",
        "given",
    ]);
}

#[test]
fn deaths() {
    play_all(&["death_kill", "death_creative", "death_fall"]);
}
