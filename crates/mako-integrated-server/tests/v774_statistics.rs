//! Plays what `tools/server-probe/stats.py` played to the real 1.21.11 server in a world of ours and
//! asks for the statistics at the same places. The names and numbers of the statistics are ones of
//! this test, in an order that is not the game's.
#![allow(clippy::unwrap_used)]

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use mako_integrated_server::v774::{
    BUILT_IN, DATA_DIR, EntityIds, FlatBlocks, GameData, LocalConnection, LocalServer, MobKind,
    RecipeBook, SavesV774, ServerConfig, WorldTypeV774,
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
use mako_protocol::v774::play::BlockPos;
use mako_protocol::v774::play::clientbound as play_cb;
use mako_protocol::v774::play::serverbound as play_sb;
use mako_protocol::v774::slot::clientbound::{ContainerSetContent, ContainerSetSlot};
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
            (name.clone(), size, components(name))
        });
        let items = Arc::new(ItemRegistry::from_listing(listing.collect()));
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

/// A pickaxe that digs stone in the time the scene gives it.
fn components(name: &str) -> Map<String, Value> {
    let components = match name {
        "minecraft:diamond_pickaxe" => json!({"minecraft:tool": {"rules": [
            {"blocks": "#minecraft:mineable/pickaxe", "speed": 8.0, "correct_for_drops": true}
        ]}}),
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

struct Player<'a> {
    game: &'a Game,
    connection: LocalConnection,
    entity: i32,
    position: [f64; 3],
    window: i32,
    state_id: i32,
    sequence: i32,
    answer: Option<Counts>,
    counted: Counts,
    next: Instant,
}

impl<'a> Player<'a> {
    fn join(game: &'a Game, server: &LocalServer) -> Self {
        let mut player = Self {
            game,
            connection: server.connect().unwrap(),
            entity: 0,
            position: [0.0; 3],
            window: 0,
            state_id: 0,
            sequence: 0,
            answer: None,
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
            Statistics::ID => {
                let answer = Statistics::decode(payload).unwrap();
                self.answer = Some(self.read_answer(&answer));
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
                "mined" => self.game.block_names[at(entry.statistic_id)].clone(),
                "killed" | "killed_by" => entity_names()[at(entry.statistic_id)].clone(),
                _ => self.game.item_names[at(entry.statistic_id)].clone(),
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

    /// Every statistic the server has for the player.
    fn statistics(&mut self) -> Counts {
        self.answer = None;
        self.send(&play_sb::ClientCommand {
            action: ASK_STATISTICS,
        });
        let end = Instant::now() + Duration::from_secs(3);
        while self.answer.is_none() && Instant::now() < end {
            self.until(Instant::now() + Duration::from_millis(5));
        }
        self.answer
            .take()
            .expect("the server does not answer a request for the statistics")
    }

    /// What was counted since the last time.
    fn counted_since(&mut self) -> Counts {
        let now = self.statistics();
        let before = std::mem::replace(&mut self.counted, now.clone());
        now.into_iter()
            .map(|(name, value)| {
                let value = value - before.get(&name).unwrap_or(&0);
                (name, value)
            })
            .filter(|(_, value)| *value != 0)
            .collect()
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
    game: Game,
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
        Self {
            game: Game::new(),
            dir,
            folder,
        }
    }

    fn open(&self) -> LocalServer {
        let (blocks, items) = (self.game.blocks.clone(), self.game.items.clone());
        let saves = SavesV774::new(Some(self.dir.path().to_path_buf()));
        let target = saves
            .open_locked(&self.folder, blocks.clone(), items)
            .unwrap();
        let config = ServerConfig {
            recipes: self.game.recipes.clone(),
            data: Some(self.game.data.clone()),
            one_player: true,
            ..ServerConfig::default()
        };
        LocalServer::spawn_saved(config, FlatBlocks::from_registry(&blocks), target).unwrap()
    }
}
