//! Plays the recorded clicks on command blocks (`1.21.11-screens-command-block`, run 52960607910) and
//! compares what is in the blocks. The scenes are the ones in which none of them ran.

use std::collections::BTreeMap;
use std::fmt::Write;
use std::sync::Arc;

use mako_protocol::packet::{Packet, packet_id};
use mako_protocol::v774::entities::serverbound::UseItemOn;
use mako_protocol::v774::nbt::{Nbt, read_network_nbt};
use mako_protocol::v774::play::BlockPos;
use mako_protocol::v774::play::clientbound::{BlockEntityData, SystemChat};
use mako_protocol::v774::screens::serverbound::{CommandBlockMode, ProgramCommandBlock};
use mako_protocol::v774::slot::Slot;
use mako_world_v774::{BlockRegistry, Dimension, ItemRegistry};
use serde_json::Value;

use super::super::world::{FlatBlocks, ServerWorld};
use super::{HOTBAR_MENU_FIRST, Output, Phase, PlayerMode, ServerConfig, Session};
use crate::save::GameMode;

const AT: BlockPos = BlockPos { x: 0, y: 5, z: 2 };
const KEY: (i32, i32, i32) = (0, 5, 2);

fn blocks() -> BlockRegistry {
    let mut report = String::from(
        r#"{"minecraft:air": {"states": [{"id": 0, "default": true}]},
            "minecraft:stone": {"states": [{"id": 1, "default": true}]}"#,
    );
    let mut id = 1;
    for name in [
        "command_block",
        "repeating_command_block",
        "chain_command_block",
    ] {
        let mut states = Vec::new();
        for conditional in [true, false] {
            for facing in ["north", "east", "south", "west", "up", "down"] {
                id += 1;
                let default = !conditional && facing == "north";
                states.push(format!(
                    r#"{{"id": {id}, "default": {default}, "properties": {{"conditional": "{conditional}", "facing": "{facing}"}}}}"#
                ));
            }
        }
        write!(
            report,
            r#", "minecraft:{name}": {{"states": [{}]}}"#,
            states.join(",")
        )
        .unwrap();
    }
    report.push('}');
    BlockRegistry::from_blocks_report(report.as_bytes()).unwrap()
}

struct Scene {
    session: Session,
    world: ServerWorld,
    blocks: Arc<BlockRegistry>,
}

fn scene(game_mode: GameMode, commands: bool) -> Scene {
    let blocks = Arc::new(blocks());
    let items = br#"{"minecraft:air": {}, "minecraft:stone": {}}"#;
    let items = Arc::new(ItemRegistry::from_items_report(items).unwrap());
    let stone = i32::from(items.index("minecraft:stone").unwrap());
    let mut session = Session::new(ServerConfig {
        game_mode,
        commands,
        item_blocks: [(stone, 1)].into_iter().collect(),
        items,
        blocks: blocks.clone(),
        ..Default::default()
    });
    let mut world = ServerWorld::flat(Dimension::OVERWORLD, FlatBlocks::default());
    world.set_registry(blocks.clone());
    session.position = [0.5, 4.0, 0.5];
    session.phase = Phase::Play;
    Scene {
        session,
        world,
        blocks,
    }
}

impl Scene {
    fn feed(&mut self, packet: &impl Packet) -> Output {
        let mut out = Output::default();
        let payload = packet.encode().unwrap();
        self.session
            .handle(&payload, &mut self.world, None, &mut out)
            .unwrap();
        out
    }

    fn put(&mut self, state: &str) {
        let name = format!("minecraft:{state}");
        let state = (0..100).find(|&id| self.blocks.state_name(id).as_ref() == Some(&name));
        assert!(self.world.set_block(AT.x, AT.y, AT.z, state.expect(&name)));
    }

    fn state(&mut self) -> String {
        let state = self.world.block(AT.x, AT.y, AT.z).unwrap();
        let name = self.blocks.state_name(state).unwrap();
        name.trim_start_matches("minecraft:").to_owned()
    }

    fn click(&mut self) -> Output {
        self.feed(&UseItemOn {
            hand: 0,
            location: AT,
            direction: 2,
            cursor: [0.5, 0.12, 0.0],
            inside_block: false,
            world_border_hit: false,
            sequence: 1,
        })
    }
}

fn program(command: &str) -> ProgramCommandBlock {
    ProgramCommandBlock {
        pos: AT,
        command: command.into(),
        mode: CommandBlockMode::Impulse,
        track_output: true,
        conditional: false,
        always_active: false,
    }
}

fn found<P: Packet>(out: &Output) -> Option<P> {
    let payloads = out.own.iter().chain(&out.broadcast);
    let mut payloads = payloads.filter(|payload| packet_id(payload).unwrap() == P::ID);
    payloads.next().map(|payload| P::decode(payload).unwrap())
}

fn sorted(nbt: &Nbt) -> BTreeMap<String, Nbt> {
    let Nbt::Compound(entries) = nbt else {
        panic!("{nbt:?}");
    };
    entries.iter().cloned().collect()
}

fn hex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&text[at..at + 2], 16).unwrap())
        .collect()
}

fn nbt(text: &str) -> Nbt {
    read_network_nbt(&mut hex(text).as_slice()).unwrap()
}

#[test]
fn a_command_block_keeps_what_the_real_one_keeps() {
    let file = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../mako-difftest/traces/1.21.11-screens-command-block/answers.json"
    );
    let scenes: BTreeMap<String, Vec<Value>> =
        serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
    let (mut clicks, mut programmed) = (0, 0);
    for (name, steps) in &scenes {
        let mut scene = scene(GameMode::Creative, true);
        for (index, step) in steps.iter().enumerate() {
            let place = format!("{name}, step {index}");
            if let Some(state) = step["put"].as_str() {
                scene.put("stone");
                scene.put(state);
                if let Some(data) = step["data"].as_str() {
                    assert!(scene.world.set_block_data(KEY, nbt(data)).is_some());
                }
            } else if let Some(data) = step["click"].as_str() {
                let sent: BlockEntityData = found(&scene.click()).expect(&place);
                assert_eq!((sent.location, sent.kind), (AT, 23), "{place}");
                assert_eq!(sorted(&sent.data.unwrap()), sorted(&nbt(data)), "{place}");
                clicks += 1;
            } else {
                let mut payload = vec![ProgramCommandBlock::ID as u8];
                payload.extend(hex(step["done"].as_str().unwrap()));
                let packet = ProgramCommandBlock::decode(&payload).unwrap();
                let before = scene.state();
                let out = scene.feed(&packet);
                let state = step["state"].as_str().unwrap_or(&before);
                assert_eq!(scene.state(), state, "{place}");
                let answer: Option<SystemChat> = found(&out);
                assert_eq!(answer.is_some(), !packet.command.is_empty(), "{place}");
                programmed += 1;
            }
        }
    }
    assert_eq!((clicks, programmed), (20, 13));
}

/// Nothing runs a command block here, and the player is told so in the words the game has for it.
#[test]
fn the_answer_says_that_command_blocks_do_not_run() {
    let mut scene = scene(GameMode::Creative, true);
    scene.put("command_block[conditional=false,facing=north]");
    let answer: SystemChat = found(&scene.feed(&program("say hi"))).unwrap();
    assert!(!answer.action_bar);
    let Nbt::Compound(content) = answer.content else {
        panic!();
    };
    let text = |text: &str| Nbt::String(text.into());
    assert!(content.contains(&("translate".into(), text("advMode.setCommand.disabled"))));
    assert!(content.contains(&("with".into(), Nbt::List(vec![text("say hi")]))));
}

#[test]
fn only_a_creative_player_with_commands_programs_a_block_in_reach() {
    let command = |scene: &Scene| {
        let data = scene.world.block_data(KEY)?;
        data.get("Command").and_then(Nbt::as_str).map(str::to_owned)
    };
    let modes = [
        (GameMode::Creative, false),
        (GameMode::Survival, true),
        (GameMode::Survival, false),
    ];
    for (mode, commands) in modes {
        let mut scene = scene(mode, commands);
        scene.put("command_block[conditional=false,facing=north]");
        assert!(found::<BlockEntityData>(&scene.click()).is_none());
        scene.feed(&program("say hi"));
        assert_eq!(command(&scene), None, "{mode:?} {commands}");
    }
    let mut scene = scene(GameMode::Creative, true);
    scene.put("command_block[conditional=false,facing=north]");
    scene.session.position = [100.5, 4.0, 0.5];
    scene.feed(&program("too far"));
    scene.session.position = [0.5, 4.0, 0.5];
    scene.session.mode = PlayerMode::Spectator;
    scene.feed(&program("a spectator"));
    scene.session.mode = PlayerMode::Creative;
    assert_eq!(command(&scene), None);
    scene.feed(&program("mine"));
    assert_eq!(command(&scene).as_deref(), Some("mine"));
    scene.put("stone");
    scene.feed(&program("no block"));
    assert_eq!((command(&scene), scene.state()), (None, "stone".into()));
}

/// A stone in the hand is placed against the block only with sneak.
#[test]
fn a_click_with_an_item_opens_the_block_unless_the_player_sneaks() {
    let mut scene = scene(GameMode::Creative, true);
    scene.put("command_block[conditional=false,facing=north]");
    scene.session.inventory.player_slots[HOTBAR_MENU_FIRST] = Slot {
        count: 1,
        item_id: 1,
        ..Slot::empty()
    };
    assert!(found::<BlockEntityData>(&scene.click()).is_some());
    assert_eq!(scene.world.block(0, 5, 1), Some(0));
    scene.session.sneaking = true;
    assert!(found::<BlockEntityData>(&scene.click()).is_none());
    assert_eq!(scene.world.block(0, 5, 1), Some(1));
}

#[test]
fn a_saved_command_block_comes_back_and_its_chunk_does_not_show_the_command() {
    let dir = tempfile::tempdir().unwrap();
    let mut before = scene(GameMode::Creative, true);
    before.put("command_block[conditional=false,facing=up]");
    before.feed(&ProgramCommandBlock {
        mode: CommandBlockMode::Repeat,
        track_output: false,
        conditional: true,
        always_active: true,
        ..program("time set day")
    });
    let state = "repeating_command_block[conditional=true,facing=up]";
    assert_eq!(before.state(), state);
    before.world.save_block_data(dir.path()).unwrap();

    let mut after = scene(GameMode::Creative, true);
    after.put(state);
    after.world.load_block_data(dir.path());
    let sent: BlockEntityData = found(&after.click()).unwrap();
    let data = sorted(&sent.data.unwrap());
    let flag = |on| Some(Nbt::Byte(on));
    assert_eq!(data.get("auto").cloned(), flag(1));
    assert_eq!(data.get("TrackOutput").cloned(), flag(0));
    assert_eq!(
        data.get("Command"),
        Some(&Nbt::String("time set day".into()))
    );
    let chunk = after.world.chunk_packet(0, 0);
    let shown = chunk.block_entities.iter().filter(|e| e.data.is_some());
    assert_eq!(shown.count(), 0);
}
