use std::fmt::Write as _;
use std::sync::Arc;

use mako_protocol::packet::{Packet, packet_id};
use mako_protocol::v774::play::clientbound::Commands;
use mako_world_v774::{BlockRegistry, ItemRegistry};
use serde_json::{Map, Value, json};

use super::super::guests::Guest as Known;
use super::super::registries::item_blocks;
use super::super::session::{PlayerMode, ServerConfig};
use super::hostile_tests::{OWNER, Server, command, config};

type Property = (&'static str, &'static [&'static str], &'static str);
const FACING: Property = ("facing", &["north", "south", "west", "east"], "north");
const HALF: Property = ("half", &["top", "bottom"], "bottom");
const WATER: Property = ("waterlogged", &["true", "false"], "false");
const TYPE: Property = ("type", &["single", "left", "right"], "single");

fn blocks() -> BlockRegistry {
    let list: &[(&str, &[Property], u32)] = &[
        ("air", &[], 0),
        ("stone", &[], 1),
        ("grass_block", &[], 9),
        ("dirt", &[], 10),
        ("bedrock", &[], 85),
        ("gold_block", &[], 86),
        ("crafting_table", &[], 88),
        ("barrel", &[], 89),
        ("oak_sign", &[], 93),
        ("oak_wall_sign", &[], 95),
        ("red_bed", &[], 100),
        ("red_wool", &[], 101),
        ("chest", &[FACING, TYPE, WATER], 200),
        ("trapped_chest", &[FACING, TYPE, WATER], 300),
        (
            "oak_stairs",
            &[
                FACING,
                HALF,
                (
                    "shape",
                    &["straight", "inner_left", "inner_right", "outer_left", "outer_right"],
                    "straight",
                ),
                WATER,
            ],
            400,
        ),
        (
            "oak_trapdoor",
            &[
                FACING,
                HALF,
                ("open", &["true", "false"], "false"),
                ("powered", &["true", "false"], "false"),
                WATER,
            ],
            600,
        ),
        ("oak_log", &[("axis", &["x", "y", "z"], "y")], 800),
        ("snow", &[("layers", &["1", "2", "3", "4", "5", "6", "7", "8"], "1")], 820),
    ];
    let mut report = Map::new();
    for (name, properties, first) in list {
        let mut states = vec![Map::new()];
        for (key, values, _) in *properties {
            states = states
                .iter()
                .flat_map(|state: &Map<String, Value>| {
                    values.iter().map(move |value| {
                        let mut state = state.clone();
                        state.insert((*key).into(), json!(value));
                        state
                    })
                })
                .collect();
        }
        let states: Vec<Value> = (*first..)
            .zip(states)
            .map(|(id, state)| {
                let default = properties.iter().all(|(key, _, v)| state[*key] == *v);
                json!({"id": id, "default": default, "properties": state})
            })
            .collect();
        report.insert(format!("minecraft:{name}"), json!({ "states": states }));
    }
    BlockRegistry::from_blocks_report(&serde_json::to_vec(&report).unwrap()).unwrap()
}

fn items() -> ItemRegistry {
    let mut report = Map::new();
    for (name, key) in [
        ("stone", "block.minecraft.stone"),
        ("diamond", "item.minecraft.diamond"),
        ("chest", "block.minecraft.chest"),
        ("apple", "item.minecraft.apple"),
    ] {
        let components =
            json!({"minecraft:item_name": {"translate": key}, "minecraft:max_stack_size": 64});
        report.insert(format!("minecraft:{name}"), json!({ "components": components }));
    }
    ItemRegistry::from_items_report(&serde_json::to_vec(&report).unwrap()).unwrap()
}

fn with_rights(commands: bool) -> ServerConfig {
    let (blocks, items) = (blocks(), items());
    ServerConfig {
        commands,
        item_blocks: item_blocks(&items, &blocks),
        items: Arc::new(items),
        blocks: Arc::new(blocks),
        ..config()
    }
}

const MORE: &[&str] = &[
    "list", "list x", "seed", "seed x", "say hello there", "say", "say ", "me waves", "me", "me ",
    "msg Guest hi you", "tell Owner hi", "w @a hello", "msg Nobody hi", "msg @e hi", "msg", "msg Guest",
    "teammsg hi", "tm hi", "tm", "teammsg ", "", " ", "  list", "nothing", "nothing at all",
    "gamemode creative Guest", "gamemode creative @a", "gamemode survival @a", "gamemode x", "gamemode",
    "gamemode spectator @e", "gamemode survival Nobody", "gamemode survival @s x",
    "defaultgamemode creative", "defaultgamemode survival", "defaultgamemode adventure x",
    "difficulty", "difficulty hard", "difficulty hard", "difficulty x", "difficulty normal x",
    "time set 5", "time set 5d", "time set 99999999999", "time set -1", "time set noon", "time set midnight",
    "time add 100", "time add 2s", "time add x", "time query day", "time query daytime", "time query gametime",
    "time query x", "time", "time x", "time set 1x", "time set 1.5d", "time set noon x",
    "weather rain", "weather thunder 100", "weather clear 0", "weather x", "weather clear 5 x",
    "give @s stone", "give @a stone 65", "give Guest diamond 6400", "give @s stone 6401", "give @s nothing",
    "give @s stone 0", "give @s stone x", "give @e stone", "give @s", "give @s stone 1 x", "give Nobody stone",
    "clear @s stone 0", "clear @a stone 3", "clear @s *", "clear @s * 2", "clear", "clear @a", "clear Guest apple",
    "xp add @s 5", "xp add @a 5 levels", "xp set @s 3 points", "xp set @s 9999 points", "xp set @a 2 levels",
    "xp query @s levels", "xp query @s points", "xp query @a levels", "xp query Guest x", "xp add @s -3 points",
    "experience add Guest 7 points", "xp", "xp x", "xp set @s -1", "xp add @e 1",
    "tp 5 ~ 5", "tp @s 1 2 3", "tp @s 1.5 ~ ~-3 90 10", "tp @a ~ ~ ~", "tp Guest", "tp Guest Owner", "tp @e @s",
    "tp @s @e", "tp @e[type=cow] ~ ~1 ~ ~ ~", "tp @s 1 2", "tp", "tp x y z", "tp 99999999 0 0", "tp @s ~ ~ ~ 5",
    "teleport @e[type=sheep] Owner", "teleport @s @e[type=cow]",
    "summon cow", "summon minecraft:pig 1 2 3", "summon x", "summon", "summon zombie ~ ~ ~", "summon pig ~ ~",
    "difficulty peaceful", "summon zombie", "difficulty easy", "summon zombie ~1 ~ ~1", "summon cow ~ ~ ~ x",
    "kill @e[type=cow]", "kill @e[type=pig]", "kill @e[type=dragon]", "kill @x", "kill @e[foo=1]", "kill @",
    "kill Nobody", "kill Guest", "kill @e[type=sheep", "kill @e[type=!sheep]", "kill a!", "kill @s x",
    "setblock ~ ~ ~2 chest", "setblock ~ ~ ~2 chest destroy", "setblock ~ ~ ~2 air keep", "setblock ~ 999 ~ stone",
    "setblock 1.5 2 3 stone", "setblock ~1.5 ~ ~ stone strict", "setblock ~ ~ ~", "setblock 1 2",
    "fill ~ ~ ~ ~2 ~2 ~2 stone hollow", "fill ~ ~ ~ ~2 ~2 ~2 dirt outline", "fill ~ ~ ~ ~99 ~99 ~99 stone",
    "fill ~ ~ ~ ~9999 ~ ~ stone", "fill ~ ~ ~ ~2 ~2 ~2 air destroy", "fill ~ ~ ~ ~2 999 ~2 air",
    "fill ~ ~ ~ ~2 ~2 ~2 stone replace air outline", "fill ~ ~ ~ ~2 ~2 ~2 stone replace stone",
    "fill ~ ~ ~ ~2 ~2 ~2 stone replace", "fill ~ ~ ~ ~2 ~2 ~2 stone keep", "fill 1 2 3 4 5",
    "kill @a", "kill", "kill @e",
];

fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    })
}

/// A node with everything below it, its children in their order.
fn subtree(tree: &Commands, at: i32) -> String {
    let mut node = tree.nodes[at as usize].clone();
    let children: Vec<String> =
        std::mem::take(&mut node.children).iter().map(|at| subtree(tree, *at)).collect();
    format!("{node:?}({})", children.join(" "))
}

fn digest(bytes: &[u8]) -> u64 {
    bytes
        .iter()
        .fold(0xcbf2_9ce4_8422_2325, |hash, b| (hash ^ u64::from(*b)).wrapping_mul(0x100_0000_01b3))
}

#[test]
fn snapshot() {
    let dir = std::path::PathBuf::from(std::env::var("K0_OUT").unwrap());
    std::fs::create_dir_all(&dir).unwrap();
    let mut out = String::new();
    let mut count = 0;
    let traces = concat!(env!("CARGO_MANIFEST_DIR"), "/../mako-difftest/traces/");
    let mut scenes: Vec<(String, Vec<String>)> = Vec::new();
    for file in [
        "1.21.11-own-commands/answers.json",
        "1.21.11-own-worlds/fill.json",
        "1.21.11-command-states/answers.json",
    ] {
        let all: Value = serde_json::from_slice(&std::fs::read(format!("{traces}{file}")).unwrap()).unwrap();
        for (scene, rows) in all.as_object().unwrap() {
            let Some(rows) = rows.as_array() else { continue };
            let typed = rows.iter().filter_map(|row| row["typed"].as_str()).map(str::to_string);
            scenes.push((format!("{file} {scene}"), typed.collect()));
        }
    }
    scenes.push(("more".into(), MORE.iter().map(|s| (*s).to_string()).collect()));
    for rights in [true, false] {
        for cut in [false, true] {
            for (scene, lines) in &scenes {
                let mut server = Server::new(with_rights(rights));
                let guest = server.guest_known(Known::new("Guest".into(), None), 2, PlayerMode::Survival, false);
                for payload in server.owner.try_iter() {
                    if packet_id(&payload).unwrap() == Commands::ID && scene == "more" && !cut {
                        std::fs::write(dir.join(format!("tree-{rights}.bin")), &payload).unwrap();
                        let tree = Commands::decode(&payload).unwrap();
                        let root = &tree.nodes[tree.root as usize];
                        let mut words: Vec<String> =
                            root.children.iter().map(|at| subtree(&tree, *at)).collect();
                        words.sort();
                        let text = format!("{} {} nodes\n{}", words.len(), tree.nodes.len(), words.join("\n"));
                        std::fs::write(dir.join(format!("tree-{rights}.txt")), text).unwrap();
                    }
                }
                guest.rx.try_iter().for_each(drop);
                let _ = writeln!(out, "## {scene} rights {rights} cut {cut}");
                for line in lines {
                    let mut all: Vec<&str> = Vec::new();
                    if cut {
                        all.extend(line.char_indices().map(|(at, _)| &line[..at]));
                    }
                    all.push(line);
                    for typed in all {
                        server.send(OWNER, &command(typed));
                        count += 1;
                        let _ = write!(out, "/{typed}\n");
                        for (who, rx) in [("o", &server.owner), ("g", &guest.rx)] {
                            for payload in rx.try_iter() {
                                if payload.len() > 2000 {
                                    let _ = writeln!(out, " {who} {} bytes {:x}", payload.len(), digest(&payload));
                                } else {
                                    let _ = writeln!(out, " {who} {}", hex(&payload));
                                }
                            }
                        }
                        if !server.playing(OWNER) {
                            let _ = writeln!(out, " gone");
                        }
                    }
                }
            }
        }
    }
    std::fs::write(dir.join("answers.txt"), out).unwrap();
    eprintln!("{count} commands");
}
