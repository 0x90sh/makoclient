//! Game rules of an own world against the real 1.21.11 server (`tools/server-probe/rules.py`,
//! recordings in `mako-difftest/traces/1.21.11-game-rules`).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use mako_integrated_server::v774::{
    EntityIds, FlatBlocks, ItemPatch, LocalConnection, LocalServer, MobKind, SavedContainerV774,
    SavedItemV774, SavedSlotV774, SavesV774, ServerConfig, WorldTypeV774, write_containers,
};
use mako_integrated_server::{GameMode, now_ms};
use mako_protocol::packet::{Handshake, NextState, Packet, packet_id};
use mako_protocol::v774::PROTOCOL;
use mako_protocol::v774::configuration::clientbound as cfg_cb;
use mako_protocol::v774::configuration::serverbound as cfg_sb;
use mako_protocol::v774::entities::clientbound::{EntityEvent, SpawnEntity, UpdateAttributes};
use mako_protocol::v774::entities::serverbound::UseItemOn;
use mako_protocol::v774::hud::clientbound::{DamageEvent, PlayerCombatKill, PongResponse};
use mako_protocol::v774::hud::serverbound::PingRequest;
use mako_protocol::v774::login::{LoginAcknowledged, LoginStart, LoginSuccess};
use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::play::BlockPos;
use mako_protocol::v774::play::clientbound as play_cb;
use mako_protocol::v774::play::serverbound as play_sb;
use mako_protocol::v774::slot::clientbound::ContainerSetContent;
use mako_world_v774::{BlockRegistry, ItemRegistry};
use serde_json::Value;

const WAIT: Duration = Duration::from_secs(10);
const NAME: &str = "Typer";
const UUID: u128 = 7;
/// Where a player stands on the flat land, and the middle of the block they start in.
const FLOOR: i32 = -60;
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
struct World {
    dir: tempfile::TempDir,
    folder: String,
}

impl World {
    fn new(mode: GameMode) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let (folder, _) = saves(dir.path())
            .create("Test", 0, mode, WorldTypeV774::Flat, now_ms())
            .unwrap();
        saves(dir.path()).set_commands(&folder, true).unwrap();
        Self { dir, folder }
    }

    fn open(&self) -> LocalServer {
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

    fn meta(&self) -> std::path::PathBuf {
        let dir = saves(self.dir.path()).dir(&self.folder).unwrap();
        dir.join(META)
    }

    fn read_meta(&self) -> Value {
        serde_json::from_slice(&std::fs::read(self.meta()).unwrap()).unwrap()
    }
}

fn saves(dir: &Path) -> SavesV774 {
    SavesV774::new(Some(dir.join("saves")))
}

/// Opens a new survival world, types the rules and plays in it.
fn with_rules<T>(rules: &[&str], play: impl FnOnce(&LocalServer, &Client) -> T) -> T {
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

struct Client {
    connection: LocalConnection,
    /// What came until the player was in the world.
    joined: Vec<Vec<u8>>,
}

impl Client {
    fn send(&self, packet: &impl Packet) {
        self.connection.send(packet.encode().unwrap()).unwrap();
    }

    fn join(server: &LocalServer, name: &str, uuid: u128) -> Self {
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

    /// Everything that comes before the answer to a ping.
    fn answers(&self) -> Vec<Vec<u8>> {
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

    fn run(&self, typed: &str) -> Vec<Vec<u8>> {
        self.send(&play_sb::ChatCommand {
            command: typed.into(),
        });
        self.answers()
    }

    /// Everything that comes within this time.
    fn wait(&self, seconds: f32) -> Vec<Vec<u8>> {
        let end = Instant::now() + Duration::from_secs_f32(seconds);
        let mut came = Vec::new();
        while let Some(left) = end.checked_duration_since(Instant::now()) {
            came.extend(self.connection.recv_timeout(left).ok());
        }
        came
    }

    fn stand(&self, x: f64, y: f64, z: f64, ground: bool) {
        self.send(&play_sb::MovePlayerPos {
            x,
            y,
            z,
            flags: u8::from(ground),
        });
    }

    /// Falls down this far and lands on the floor.
    fn fall(&self, height: i32) -> Vec<Vec<u8>> {
        self.run(&format!("tp 0.5 {} 0.5", FLOOR + height));
        for down in 1..=height {
            let y = f64::from(FLOOR + height - down);
            self.stand(0.5, y, 0.5, down == height);
        }
        self.answers()
    }
}

fn all<P: Packet>(came: &[Vec<u8>]) -> Vec<P> {
    came.iter()
        .filter(|payload| packet_id(payload).unwrap() == P::ID)
        .map(|payload| P::decode(payload).unwrap())
        .collect()
}

fn chat(came: &[Vec<u8>]) -> Vec<String> {
    all::<play_cb::SystemChat>(came)
        .iter()
        .map(|line| plain(&line.content))
        .collect()
}

/// A text without the ways to write the same one: a part in a mixed list is wrapped in a compound
/// with an empty name, and a plain text can be a string.
fn plain(nbt: &Nbt) -> String {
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

fn recorded() -> Value {
    let traces = concat!(env!("CARGO_MANIFEST_DIR"), "/../mako-difftest/traces");
    let path = Path::new(traces).join("1.21.11-game-rules/commands.json");
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

/// Every rule asked, changed, asked again and put back, and every refusal.
#[test]
fn gamerule_answers_like_the_real_server() {
    let recorded = recorded();
    let wrong = with_rules(&[], |_, client| {
        let rows = recorded["answers"].as_array().unwrap();
        assert!(rows.len() > 250);
        rows.iter()
            .filter_map(|row| {
                let typed = row["typed"].as_str().unwrap();
                let real: Vec<String> = row["lines"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|line| plain(&content(line.as_str().unwrap())))
                    .collect();
                let ours = chat(&client.run(typed));
                (ours != real).then(|| format!("/{typed}\n  ours {ours:?}\n  real {real:?}"))
            })
            .collect::<Vec<_>>()
    });
    let shown = &wrong[..wrong.len().min(5)];
    assert!(
        wrong.is_empty(),
        "{} wrong answers, the first:\n{}",
        wrong.len(),
        shown.join("\n")
    );
}

/// The content of a recorded System Chat packet.
fn content(hex: &str) -> Nbt {
    let mut payload = vec![u8::try_from(play_cb::SystemChat::ID).unwrap()];
    payload.extend(
        (0..hex.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap()),
    );
    play_cb::SystemChat::decode(&payload).unwrap().content
}

/// The rules in the command tree, with and without `minecraft:`, as the command report has them.
#[test]
fn the_command_tree_has_every_rule() {
    with_rules(&[], |_, client| {
        let tree = all::<play_cb::Commands>(&client.joined).pop().unwrap();
        let node = |index: i32| &tree.nodes[usize::try_from(index).unwrap()];
        let children = |index: i32| node(index).children.iter().copied();
        let gamerule = children(tree.root)
            .find(|index| node(*index).name.as_deref() == Some("gamerule"))
            .expect("no gamerule in the tree");
        let mut names: Vec<&str> = children(gamerule)
            .map(|index| node(index).name.as_deref().unwrap())
            .collect();
        names.sort_unstable();
        let recorded = recorded();
        let rules = recorded["rules"].as_object().unwrap();
        let mut real: Vec<String> = rules
            .keys()
            .flat_map(|name| [name.clone(), format!("minecraft:{name}")])
            .collect();
        real.sort_unstable();
        assert_eq!(names, real);
    });
}

#[test]
fn rules_are_kept_with_the_world() {
    let world = World::new(GameMode::Survival);
    let server = world.open();
    let client = Client::join(&server, NAME, UUID);
    client.run("gamerule keep_inventory true");
    client.run("gamerule random_tick_speed 7");
    // Put back: as in a new world.
    client.run("gamerule pvp false");
    client.run("gamerule pvp true");
    drop(client);
    server.shutdown().unwrap();

    let server = world.open();
    let client = Client::join(&server, NAME, UUID);
    for (rule, value) in [
        ("keep_inventory", "true"),
        ("random_tick_speed", "7"),
        ("pvp", "true"),
        ("immediate_respawn", "false"),
    ] {
        let said = chat(&client.run(&format!("gamerule {rule}")));
        assert!(
            said.len() == 1 && said[0].contains("gamerule.query") && said[0].contains(value),
            "{rule}: {said:?}"
        );
    }
    server.shutdown().unwrap();
    let rules = serde_json::json!({"keep_inventory": true, "random_tick_speed": 7});
    assert_eq!(world.read_meta()["rules"], rules);
}

/// A world file somebody edited or a newer Mako wrote: what makes no sense counts as not written,
/// what is unknown stays in the file.
#[test]
fn odd_rules_in_the_file_harm_nothing() {
    let world = World::new(GameMode::Survival);
    let mut meta = world.read_meta();
    meta["rules"] = serde_json::json!({
        "keep_inventory": "yes",
        "pvp": 1,
        "random_tick_speed": -4,
        "max_snow_accumulation_height": 9,
        "respawn_radius": 99_999_999_999_i64,
        "mob_griefing": false,
        "rule_of_tomorrow": {"a": [1]},
    });
    std::fs::write(world.meta(), serde_json::to_vec(&meta).unwrap()).unwrap();
    let server = world.open();
    let client = Client::join(&server, NAME, UUID);
    for (rule, value) in [
        ("keep_inventory", "false"),
        ("pvp", "true"),
        ("random_tick_speed", "3"),
        ("max_snow_accumulation_height", "1"),
        ("respawn_radius", "10"),
        ("mob_griefing", "false"),
    ] {
        let said = chat(&client.run(&format!("gamerule {rule}")));
        assert!(
            said.len() == 1 && said[0].contains("gamerule.query") && said[0].contains(value),
            "{rule}: {said:?}"
        );
    }
    server.shutdown().unwrap();
    let rules = serde_json::json!({"mob_griefing": false, "rule_of_tomorrow": {"a": [1]}});
    assert_eq!(world.read_meta()["rules"], rules);
}

/// A world of today's release has no rules in its file; it plays by those of a new world and its
/// file gets none until somebody changes one.
#[test]
fn a_world_from_before_the_rules_opens_as_it_was() {
    let world = World::new(GameMode::Survival);
    let mut meta = world.read_meta();
    meta.as_object_mut().unwrap().remove("rules");
    meta["time_of_day"] = 30_000.into();
    std::fs::write(world.meta(), serde_json::to_vec(&meta).unwrap()).unwrap();
    let server = world.open();
    let client = Client::join(&server, NAME, UUID);
    client.run("seed");
    server.shutdown().unwrap();
    let after = world.read_meta();
    assert!(after.get("rules").is_none());
    assert_eq!(after["format"], meta["format"]);
    assert!(after["time_of_day"].as_i64().unwrap() >= 30_000);
}

const DEATH: &str = "death.attack.genericKill";

fn respawn(client: &Client) -> Vec<Vec<u8>> {
    client.send(&play_sb::ClientCommand { action: 0 });
    client.answers()
}

fn came_in(came: &[Vec<u8>], kind: i32) -> usize {
    let spawned = all::<SpawnEntity>(came);
    spawned.iter().filter(|entity| entity.kind == kind).count()
}

/// What the player holds in the last inventory that came.
fn carried(came: &[Vec<u8>]) -> i32 {
    let contents = all::<ContainerSetContent>(came);
    let last = contents.last().expect("no inventory came");
    last.items.iter().map(|slot| slot.count).sum()
}

#[test]
fn keep_inventory_keeps_items_and_experience_through_a_death() {
    for (rule, kept) in [
        ("keep_inventory false", false),
        ("keep_inventory true", true),
    ] {
        with_rules(&[rule], |_, client| {
            client.run("give @s stone 64");
            client.run("give @s diamond 3");
            client.run("xp set @s 12 levels");
            // So far away that nobody gets the orbs after the respawn.
            client.run("tp 40.5 -60 40.5");
            let mut came = client.run("kill @s");
            came.extend(client.wait(0.3));
            let ids = EntityIds::default();
            let fallen = (
                came_in(&came, ids.item),
                came_in(&came, ids.experience_orb) > 0,
            );
            let came = respawn(client);
            let level = all::<play_cb::SetExperience>(&came).last().unwrap().level;
            let now = (fallen, carried(&came), level);
            // Recorded: nothing at all lies around, and the twelve levels are still there.
            let real = if kept {
                ((0, false), 67, 12)
            } else {
                ((2, true), 0, 0)
            };
            assert_eq!(now, real, "{rule}");
        });
    }
}

#[test]
fn death_messages_can_be_silenced() {
    for (rule, shown) in [
        ("show_death_messages true", true),
        ("show_death_messages false", false),
    ] {
        with_rules(&[rule], |_, client| {
            let came = client.run("kill @s");
            let said = chat(&came).iter().any(|line| line.contains(DEATH));
            let screen = all::<PlayerCombatKill>(&came).pop().expect("no death");
            let screen = plain(&screen.message);
            assert_eq!((said, screen.contains(DEATH)), (shown, shown), "{rule}");
            // Recorded: an empty text.
            assert!(
                shown || screen == plain(&Nbt::String(String::new())),
                "{screen}"
            );
        });
    }
}

fn time_of_day(client: &Client) -> i64 {
    let said = all::<play_cb::SystemChat>(&client.run("time query daytime"));
    let Some(Nbt::List(with)) = said[0].content.get("with") else {
        panic!("no time: {said:?}");
    };
    plain(&with[0])
        .trim_matches(|c: char| !c.is_ascii_digit())
        .parse()
        .unwrap()
}

#[test]
fn time_stands_still_without_advance_time() {
    with_rules(&["advance_time false"], |_, client| {
        client.run("time set 5000");
        let came = client.wait(2.5);
        assert_eq!(time_of_day(client), 5000);
        let told = all::<play_cb::UpdateTime>(&came);
        assert!(!told.is_empty(), "the world's age still goes out");
        for time in &told {
            assert_eq!((time.time_of_day, time.tick_day_time), (5000, false));
        }
        assert!(
            told.windows(2)
                .all(|two| two[0].world_age < two[1].world_age)
        );
        client.run("gamerule advance_time true");
        let came = client.wait(1.5);
        assert!(time_of_day(client) > 5000);
        assert!(
            all::<play_cb::UpdateTime>(&came)
                .last()
                .unwrap()
                .tick_day_time
        );
    });
}

/// Rain for two seconds goes on for ever when the weather stands still.
#[test]
fn weather_stays_without_advance_weather() {
    const END_RAIN: u8 = 2;
    for (rule, ends) in [
        ("advance_weather true", true),
        ("advance_weather false", false),
    ] {
        with_rules(&[rule], |_, client| {
            client.run("weather rain 2s");
            let came = client.wait(4.0);
            let ended = all::<play_cb::GameEvent>(&came)
                .iter()
                .any(|event| event.reason == END_RAIN);
            assert_eq!(ended, ends, "{rule}");
        });
    }
}

fn health(came: &[Vec<u8>]) -> Option<f32> {
    all::<play_cb::SetHealth>(came).last().map(|now| now.health)
}

#[test]
fn nobody_heals_without_natural_health_regeneration() {
    for (rule, heals) in [
        ("natural_health_regeneration true", true),
        ("natural_health_regeneration false", false),
    ] {
        // Recorded in both: what Peaceful gives by itself goes by this rule too.
        for difficulty in ["easy", "peaceful"] {
            with_rules(&[rule], |_, client| {
                client.run(&format!("difficulty {difficulty}"));
                let hurt = health(&client.fall(10)).expect("the fall hurt nobody");
                assert!(hurt < 20.0);
                let later = health(&client.wait(3.0)).unwrap_or(hurt);
                assert_eq!(later > hurt, heals, "{rule} {difficulty}: {hurt} {later}");
            });
        }
    }
}

/// Recorded for all four: no damage and no Damage Event.
#[test]
fn falls_hurt_only_with_fall_damage() {
    for (rule, hurts) in [("fall_damage true", true), ("fall_damage false", false)] {
        with_rules(&[rule], |_, client| {
            let came = client.fall(10);
            assert_eq!(harmed(&came), hurts, "{rule}");
        });
    }
}

fn harmed(came: &[Vec<u8>]) -> bool {
    !all::<DamageEvent>(came).is_empty() || health(came).is_some_and(|health| health < 20.0)
}

/// Stands in a block for some time.
fn stand_in(rule: &str, block: &str, seconds: f32) -> Vec<Vec<u8>> {
    with_rules(&[rule], |_, client| {
        client.run(&format!("fill 0 {FLOOR} 0 0 {} 0 {block}", FLOOR + 2));
        client.run(&format!("tp 0.5 {FLOOR} 0.5"));
        client.wait(seconds)
    })
}

#[test]
fn fire_hurts_only_with_fire_damage() {
    for (rule, hurts) in [("fire_damage true", true), ("fire_damage false", false)] {
        assert_eq!(harmed(&stand_in(rule, "fire", 3.0)), hurts, "{rule}");
    }
}

#[test]
fn cold_hurts_only_with_freeze_damage() {
    for (rule, hurts) in [("freeze_damage true", true), ("freeze_damage false", false)] {
        let came = stand_in(rule, "powder_snow", 10.0);
        assert_eq!(harmed(&came), hurts, "{rule}");
        // Recorded: without the rule nobody even begins to freeze, so nobody gets slower.
        let slowed = !all::<UpdateAttributes>(&came).is_empty();
        assert_eq!(slowed, hurts, "{rule}");
    }
}

#[test]
fn water_hurts_only_with_drowning_damage() {
    for (rule, hurts) in [
        ("drowning_damage true", true),
        ("drowning_damage false", false),
    ] {
        let came = stand_in(rule, "water", 18.0);
        assert_eq!(harmed(&came), hurts, "{rule}");
    }
}

/// How many stacks come to lie around when these commands run.
fn dropped(rule: &str, commands: &[&str]) -> usize {
    with_rules(&[rule], |_, client| {
        let mut came = Vec::new();
        for command in commands {
            came.extend(client.run(command));
        }
        came.extend(client.wait(1.5));
        came_in(&came, EntityIds::default().item)
    })
}

#[test]
fn broken_blocks_drop_only_with_block_drops() {
    let stone = ["setblock 3 -60 3 stone", "setblock 3 -60 3 air destroy"];
    assert_eq!(dropped("block_drops true", &stone), 1);
    assert_eq!(dropped("block_drops false", &stone), 0);
    let filled = [
        "fill 3 -60 3 4 -60 3 stone",
        "fill 3 -60 3 4 -60 3 air destroy",
    ];
    assert_eq!(dropped("block_drops true", &filled), 2);
    assert_eq!(dropped("block_drops false", &filled), 0);
}

/// Recorded: the chest itself is a block's drop, the diamonds in it are not.
#[test]
fn what_a_chest_holds_drops_without_block_drops() {
    for (rule, stacks) in [("block_drops true", 2), ("block_drops false", 1)] {
        let world = World::new(GameMode::Survival);
        let dir = world.meta().parent().unwrap().to_owned();
        let server = world.open();
        Client::join(&server, NAME, UUID).run("setblock 3 -60 3 chest");
        server.shutdown().unwrap();
        let diamonds = SavedSlotV774 {
            slot: 0,
            stack: SavedItemV774 {
                item: "minecraft:diamond".into(),
                count: 5,
                patch: ItemPatch::default(),
            },
        };
        let chest = SavedContainerV774 {
            position: [3, FLOOR, 3],
            items: vec![diamonds],
            furnace: None,
        };
        write_containers(&dir, &[chest]).unwrap();
        let server = world.open();
        let client = Client::join(&server, NAME, UUID);
        client.run(&format!("gamerule {rule}"));
        let mut came = client.run("setblock 3 -60 3 air destroy");
        came.extend(client.wait(0.3));
        assert_eq!(came_in(&came, EntityIds::default().item), stacks, "{rule}");
        server.shutdown().unwrap();
    }
}

/// Recorded: sand that cannot stay on a torch is what an entity drops, not a block.
#[test]
fn sand_on_a_torch_drops_with_entity_drops() {
    let sand = ["setblock 3 -60 3 torch", "setblock 3 -56 3 sand"];
    assert_eq!(dropped("entity_drops true", &sand), 1);
    assert_eq!(dropped("block_drops false", &sand), 1);
    assert_eq!(dropped("entity_drops false", &sand), 0);
}

#[test]
fn killed_mobs_drop_only_with_mob_drops() {
    let cow = ["summon cow 3 -60 3", "kill @e[type=cow]"];
    assert!(dropped("mob_drops true", &cow) > 0);
    assert_eq!(dropped("mob_drops false", &cow), 0);
}

#[test]
fn one_command_changes_as_many_blocks_as_the_rule_allows() {
    with_rules(&["max_block_modifications 8"], |_, client| {
        let nine = chat(&client.run("fill 3 -60 3 5 -60 5 stone"));
        assert!(nine[0].contains("commands.fill.toobig"), "{nine:?}");
        assert!(nine[0].contains('8') && nine[0].contains('9'), "{nine:?}");
        let eight = chat(&client.run("fill 3 -60 3 4 -59 4 stone"));
        assert!(eight[0].contains("commands.fill.success"), "{eight:?}");
        // No limit for one block.
        client.run("gamerule max_block_modifications 1");
        let one = chat(&client.run("setblock 6 -60 6 stone"));
        assert!(one[0].contains("commands.setblock.success"), "{one:?}");
    });
}

fn lie_down(client: &Client, x: i32) {
    client.run(&format!(
        "setblock {x} {FLOOR} 1 red_bed[facing=south,part=foot]"
    ));
    client.run(&format!(
        "setblock {x} {FLOOR} 2 red_bed[facing=south,part=head]"
    ));
    client.run(&format!("tp {x}.5 {FLOOR} -0.5"));
    client.send(&UseItemOn {
        hand: 0,
        location: BlockPos { x, y: FLOOR, z: 1 },
        direction: 1,
        cursor: [0.5, 0.5, 0.5],
        inside_block: false,
        world_border_hit: false,
        sequence: 1,
    });
}

/// One of two players sleeps for seven seconds in a thunderstorm at 14000: the time afterwards, the
/// lines above the hotbar of the other one and whether the rain ends.
fn one_of_two_sleeps(rules: &[&str]) -> (i64, Vec<String>, bool) {
    const END_RAIN: u8 = 2;
    with_rules(rules, |server, client| {
        let other = Client::join(server, "Other", 8);
        client.run("difficulty peaceful");
        client.run("weather thunder 10000s");
        client.run("time set 14000");
        // The thunder needs five seconds to come up.
        other.wait(5.5);
        lie_down(client, 3);
        let came = other.wait(9.0);
        let bar = all::<play_cb::SystemChat>(&came)
            .iter()
            .filter(|line| line.action_bar)
            .map(|line| plain(&line.content))
            .collect();
        let ends = all::<play_cb::GameEvent>(&came)
            .iter()
            .any(|event| event.reason == END_RAIN);
        (time_of_day(client), bar, ends)
    })
}

/// Recorded with three players and 14 shares: as many as the share, rounded up, and at least one.
#[test]
fn a_share_of_the_players_ends_the_night() {
    for (share, over, says) in [
        (100, false, "sleep.players_sleeping"),
        (51, false, "sleep.players_sleeping"),
        (50, true, "sleep.skipping_night"),
        (0, true, "sleep.skipping_night"),
        (101, false, "sleep.not_possible"),
    ] {
        let rule = format!("players_sleeping_percentage {share}");
        let (time, bar, clear) = one_of_two_sleeps(&[&rule]);
        assert_eq!(time < 12_000, over, "{share}: {time}");
        assert_eq!(clear, over, "{share}: the weather");
        assert!(bar.len() == 1 && bar[0].contains(says), "{share}: {bar:?}");
    }
}

/// Recorded: who slept long enough gets up, but only what may move on moves on.
#[test]
fn a_night_ends_only_as_far_as_time_and_weather_may() {
    let half = "players_sleeping_percentage 50";
    let (time, _, clear) = one_of_two_sleeps(&[half, "advance_time false"]);
    assert_eq!((time, clear), (14_000, true));
    let (time, _, clear) = one_of_two_sleeps(&[half, "advance_weather false"]);
    assert!(time < 12_000 && !clear, "{time} {clear}");
}

/// A creeper blows up between dirt and the player: how many blocks are gone, how many stacks lie
/// around, and whether the player was hurt.
fn blown_up(rule: &str) -> (usize, usize, bool) {
    with_rules(&[rule], |_, client| {
        client.run("fill 2 -61 -2 6 -61 2 dirt");
        client.run("tp 0.5 -60 0.5");
        client.run("summon creeper 2.5 -60 0.5");
        let mut came = Vec::new();
        for _ in 0..40 {
            came.extend(client.wait(0.25));
            if !all::<play_cb::Explosion>(&came).is_empty() {
                break;
            }
        }
        came.extend(client.wait(0.3));
        assert!(!all::<play_cb::Explosion>(&came).is_empty(), "no blast");
        let sections = all::<play_cb::SectionBlocksUpdate>(&came);
        let gone = all::<play_cb::BlockUpdate>(&came).len()
            + sections.iter().map(|s| s.records.len()).sum::<usize>();
        let stacks = came_in(&came, EntityIds::default().item);
        (gone, stacks, harmed(&came))
    })
}

#[test]
fn a_creeper_breaks_blocks_only_with_mob_griefing() {
    let (gone, _, hurt) = blown_up("mob_griefing true");
    assert!(gone > 0 && hurt);
    assert_eq!(blown_up("mob_griefing false"), (0, 0, true));
}

/// Recorded over 12 blasts each: a third of the broken blocks drops, or every one of them.
#[test]
fn a_blast_drops_everything_without_drop_decay() {
    let (gone, stacks, _) = blown_up("mob_explosion_drop_decay true");
    assert!(
        gone > 40 && stacks * 10 < gone * 6,
        "{stacks} of {gone} with decay"
    );
    let (gone, stacks, _) = blown_up("mob_explosion_drop_decay false");
    assert!(
        gone > 40 && stacks * 10 > gone * 9,
        "{stacks} of {gone} without decay"
    );
    assert_eq!(blown_up("block_drops false").1, 0);
}

const IMMEDIATE_RESPAWN: u8 = 11;
const LIMITED_CRAFTING: u8 = 12;
const REDUCED_DEBUG: i8 = 22;
const FULL_DEBUG: i8 = 23;

/// Everybody is told at once, and who comes later with the first packet.
#[test]
fn clients_hear_about_the_rules_they_need() {
    with_rules(&[], |server, client| {
        let other = Client::join(server, "Other", 8);
        let events = |came: &[Vec<u8>]| -> Vec<(u8, f32)> {
            let events = all::<play_cb::GameEvent>(came);
            events.iter().map(|e| (e.reason, e.value)).collect()
        };
        for (rule, reason) in [
            ("immediate_respawn", IMMEDIATE_RESPAWN),
            ("limited_crafting", LIMITED_CRAFTING),
        ] {
            for (value, sent) in [("true", 1.0), ("false", 0.0)] {
                let mine = client.run(&format!("gamerule {rule} {value}"));
                assert_eq!(events(&mine), [(reason, sent)], "{rule} {value}");
                assert_eq!(events(&other.answers()), [(reason, sent)], "{rule} {value}");
                // Recorded: also when nothing changes.
                let again = client.run(&format!("gamerule {rule} {value}"));
                assert_eq!(events(&again), [(reason, sent)], "{rule} {value}");
                other.answers();
            }
        }
        for (value, status) in [("true", REDUCED_DEBUG), ("false", FULL_DEBUG)] {
            let mine = client.run(&format!("gamerule reduced_debug_info {value}"));
            for (came, who) in [(mine, client), (other.answers(), &other)] {
                let own = all::<play_cb::Login>(&who.joined)[0].entity_id;
                let told: Vec<(i32, i8)> = all::<EntityEvent>(&came)
                    .iter()
                    .map(|event| (event.entity_id, event.status))
                    .collect();
                assert_eq!(told, [(own, status)], "{value}");
            }
        }
        let login = |client: &Client| {
            let login = all::<play_cb::Login>(&client.joined).remove(0);
            (
                login.respawn_screen,
                login.reduced_debug_info,
                login.limited_crafting,
            )
        };
        assert_eq!(login(&other), (true, false, false));
        for rule in [
            "immediate_respawn",
            "reduced_debug_info",
            "limited_crafting",
        ] {
            client.run(&format!("gamerule {rule} true"));
        }
        let late = Client::join(server, "Late", 9);
        assert_eq!(login(&late), (false, true, true));
    });
}

#[test]
fn without_feedback_only_refusals_are_answered() {
    with_rules(&["send_command_feedback false"], |_, client| {
        assert!(chat(&client.run("time query gametime")).is_empty());
        assert!(chat(&client.run("gamerule pvp")).is_empty());
        assert_eq!(chat(&client.run("gamerule nothing")).len(), 2);
    });
}

/// How many mobs come into a dark flat world within fifteen seconds, monsters and animals.
fn spawned(rules: &[&str]) -> (usize, usize) {
    with_rules(rules, |_, client| {
        client.run("gamemode creative");
        client.run("time set 14000");
        // Away from the animals that were there before the rules were typed.
        client.run("tp 2000 -60 2000");
        client.answers();
        let came = client.wait(15.0);
        let ids = EntityIds::default();
        let count = |monsters: bool| {
            let kinds = MobKind::ALL
                .into_iter()
                .filter(|kind| kind.hostile() == monsters)
                .map(|kind| ids.mob(kind));
            kinds.map(|kind| came_in(&came, kind)).sum::<usize>()
        };
        (count(true), count(false))
    })
}

/// Recorded in 6000 ticks of night: 72 monsters and 12 animals; only 12 animals; nothing at all.
#[test]
fn mobs_come_only_as_far_as_the_rules_let_them() {
    let (monsters, _) = spawned(&[]);
    assert!(monsters > 0);
    assert_eq!(spawned(&["spawn_mobs false"]), (0, 0));
    assert_eq!(spawned(&["spawn_monsters false"]).0, 0);
}

/// The one who typed gets the plain answer; others who may use commands get it grey and italic
/// with the name in front, and only when something was changed (29 commands in run 53175092314).
#[test]
fn others_with_commands_hear_what_was_changed() {
    with_rules(&[], |server, client| {
        let other = Client::join(server, "Other", 8);
        for (typed, heard) in [
            ("gamerule pvp false", true),
            ("gamerule pvp", false),
            ("weather clear", true),
            ("time set 1000", true),
            ("time query gametime", false),
            ("give @s stone", true),
            ("gamemode survival", false),
            ("gamemode creative", true),
            ("difficulty", false),
            ("difficulty hard", true),
            ("difficulty hard", false),
            ("setblock 3 -60 3 stone", true),
            ("setblock 3 -60 3 stone", false),
            ("seed", false),
            ("gamerule nothing", false),
        ] {
            client.run(typed);
            let lines = chat(&other.answers());
            assert_eq!(lines.len(), usize::from(heard), "/{typed}: {lines:?}");
            for line in lines {
                let parts = ["chat.type.admin", "gray", "italic", NAME];
                assert!(parts.iter().all(|part| line.contains(part)), "{line}");
            }
        }
        client.run("gamerule send_command_feedback false");
        client.run("gamerule pvp true");
        assert!(chat(&other.answers()).is_empty());
    });
}
