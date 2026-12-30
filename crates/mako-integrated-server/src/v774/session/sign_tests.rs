//! Plays the recorded clicks and texts (`1.21.11-own-signs`) and compares what the server answers.

use std::collections::BTreeMap;
use std::fmt::Write;
use std::sync::Arc;

use mako_protocol::packet::{Packet, packet_id};
use mako_protocol::v774::chunk::{BlockEntity, ChunkData};
use mako_protocol::v774::entities::serverbound::UseItemOn;
use mako_protocol::v774::nbt::{Nbt, read_network_nbt};
use mako_protocol::v774::play::BlockPos;
use mako_protocol::v774::play::clientbound::BlockEntityData;
use mako_protocol::v774::play::serverbound::SignUpdate;
use mako_protocol::v774::screens::clientbound::OpenSignEditor;
use mako_protocol::v774::slot::Slot;
use mako_world_v774::{BlockRegistry, Dimension, ItemRegistry};
use serde_json::Value;

use super::super::world::{FlatBlocks, ServerWorld};
use super::{HOTBAR_MENU_FIRST, Output, Phase, ServerConfig, Session};
use crate::save::GameMode;

const ITEMS: [&str; 10] = [
    "air",
    "stone",
    "oak_sign",
    "oak_hanging_sign",
    "red_dye",
    "blue_dye",
    "black_dye",
    "glow_ink_sac",
    "ink_sac",
    "honeycomb",
];

/// The signs with all their directions, and what they stand on.
fn blocks() -> BlockRegistry {
    let mut report = String::from(
        r#"{"minecraft:air": {"states": [{"id": 0, "default": true}]},
            "minecraft:stone": {"states": [{"id": 1, "default": true}]}"#,
    );
    let turns = |extra: &str| -> Vec<String> {
        let state = |turn| format!(r#""rotation": "{turn}"{extra}"#);
        (0..16).map(state).collect()
    };
    let sides = ["north", "south", "west", "east"].map(|side| format!(r#""facing": "{side}""#));
    let hanging = [
        turns(r#", "attached": "false""#),
        turns(r#", "attached": "true""#),
    ];
    let mut id = 1;
    for (name, states) in [
        ("oak_sign", &turns("")[..]),
        ("oak_wall_sign", &sides),
        ("oak_hanging_sign", &hanging.concat()),
        ("oak_wall_hanging_sign", &sides),
    ] {
        write!(report, r#", "minecraft:{name}": {{"states": ["#).unwrap();
        for (index, properties) in states.iter().enumerate() {
            id += 1;
            let comma = if index == 0 { "" } else { "," };
            write!(
                report,
                r#"{comma}{{"id": {id}, "default": {}, "properties": {{"waterlogged": "false", {properties}}}}}"#,
                index == 0
            )
            .unwrap();
        }
        report.push_str("]}");
    }
    report.push('}');
    BlockRegistry::from_blocks_report(report.as_bytes()).unwrap()
}

fn items() -> ItemRegistry {
    let entries = ITEMS.map(|name| format!(r#""minecraft:{name}": {{}}"#));
    ItemRegistry::from_items_report(format!("{{{}}}", entries.join(",")).as_bytes()).unwrap()
}

struct Scene {
    session: Session,
    world: ServerWorld,
    blocks: Arc<BlockRegistry>,
}

fn scene(game_mode: GameMode) -> Scene {
    let blocks = Arc::new(blocks());
    let items = Arc::new(items());
    let item_blocks = ["stone", "oak_sign", "oak_hanging_sign"].map(|name| {
        let item = items.index(name).unwrap();
        let state = blocks.default_state(&format!("minecraft:{name}")).unwrap();
        (i32::from(item), state)
    });
    let item_blocks = item_blocks.into_iter().collect();
    let mut session = Session::new(ServerConfig {
        game_mode,
        item_blocks,
        items,
        blocks: blocks.clone(),
        ..Default::default()
    });
    let mut world = ServerWorld::flat(Dimension::OVERWORLD, FlatBlocks::default());
    world.set_registry(blocks.clone());
    for x in -8..=8 {
        for z in -8..=8 {
            assert!(world.set_block(x, 3, z, 1));
        }
    }
    session.position = [0.5, 4.0, 0.5];
    session.phase = Phase::Play;
    Scene {
        session,
        world,
        blocks,
    }
}

impl Scene {
    fn feed(&mut self, payload: &[u8]) -> Output {
        let mut out = Output::default();
        self.session
            .handle(payload, &mut self.world, None, &mut out)
            .unwrap();
        out
    }

    fn put(&mut self, [x, y, z]: [i32; 3], name: &str) {
        let full = format!("minecraft:{name}");
        let state = self.blocks.default_state(&full).unwrap_or_else(|| {
            let (block, wanted) = full.split_once('[').unwrap();
            let wanted: Vec<_> = wanted
                .trim_end_matches(']')
                .split(',')
                .map(|pair| pair.split_once('=').unwrap())
                .collect();
            (0..100)
                .find(|&state| {
                    self.blocks.block(state).is_some_and(|b| b.name == block)
                        && wanted
                            .iter()
                            .all(|&(key, value)| self.blocks.property(state, key) == Some(value))
                })
                .unwrap()
        });
        assert!(self.world.set_block(x, y, z, state));
    }

    fn hold(&mut self, name: &str, count: i32) {
        let item = self.session.config.items.index(name).unwrap();
        let empty = name == "minecraft:air";
        self.session.inventory.player_slots[HOTBAR_MENU_FIRST] = if empty {
            Slot::empty()
        } else {
            Slot {
                count,
                item_id: i32::from(item),
                ..Slot::empty()
            }
        };
    }
}

fn sorted(nbt: &Nbt) -> Nbt {
    match nbt {
        Nbt::Compound(entries) => {
            let entries: BTreeMap<_, _> = entries.iter().map(|(k, v)| (k, sorted(v))).collect();
            let entries = entries.into_iter().map(|(k, v)| (k.clone(), v));
            Nbt::Compound(entries.collect())
        }
        other => other.clone(),
    }
}

fn hex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&text[at..at + 2], 16).unwrap())
        .collect()
}

/// The body of a packet without its id, by the recorder's name.
fn answers(out: &Output) -> BTreeMap<&'static str, Vec<u8>> {
    let mut found = BTreeMap::new();
    for payload in out.own.iter().chain(&out.broadcast) {
        let id = packet_id(payload).unwrap();
        let (name, cut) = match id {
            BlockEntityData::ID => ("block_entity_data", 0),
            OpenSignEditor::ID => ("open_sign_editor", 0),
            // The seed is random.
            mako_protocol::v774::hud::clientbound::Sound::ID => ("sound", 8),
            mako_protocol::v774::hud::clientbound::LevelEvent::ID => ("level_event", 0),
            _ => continue,
        };
        let id_len = if id < 0x80 { 1 } else { 2 };
        let body = payload[id_len..payload.len() - cut].to_vec();
        assert!(found.insert(name, body).is_none(), "{name} came twice");
    }
    found
}

fn block_data(body: &[u8]) -> (Vec<u8>, Nbt) {
    let data = read_network_nbt(&mut &body[9..]).unwrap();
    (body[..9].to_vec(), sorted(&data))
}

fn numbers<const N: usize>(value: &Value) -> [f64; N] {
    std::array::from_fn(|at| value[at].as_f64().unwrap())
}

fn replay(name: &str, steps: &[Value]) -> usize {
    let creative = steps.iter().any(|step| step["creative"] == true);
    let mut scene = scene(if creative {
        GameMode::Creative
    } else {
        GameMode::Survival
    });
    let mut compared = 0;
    for (index, step) in steps.iter().enumerate() {
        let place = format!("{name}, step {index}");
        if let Some(state) = step["state"].as_str() {
            let at = numbers::<3>(&step["block"]).map(|v| v as i32);
            scene.put(at, state);
            if let Some(data) = step["data"].as_str() {
                let data = read_network_nbt(&mut hex(data).as_slice()).unwrap();
                let key = (at[0], at[1], at[2]);
                assert!(scene.world.set_block_data(key, data).is_some(), "{place}");
            }
        } else if let Some(item) = step["hold"].as_str() {
            scene.hold(item, step["count"].as_i64().unwrap() as i32);
        } else if step["at"].is_array() {
            scene.session.position = numbers(&step["at"]);
        } else if step["look"].is_array() {
            let [yaw, pitch] = numbers(&step["look"]);
            (scene.session.yaw, scene.session.pitch) = (yaw as f32, pitch as f32);
        } else if let Some(sneaking) = step["sneak"].as_bool() {
            scene.session.sneaking = sneaking;
        }
        let packet = [("use", UseItemOn::ID), ("write", SignUpdate::ID)]
            .into_iter()
            .find_map(|(key, id)| Some((step[key].as_str()?, id)));
        let Some((body, id)) = packet else {
            continue;
        };
        let mut payload = vec![id as u8];
        payload.extend(hex(body));
        let out = scene.feed(&payload);
        let ours = answers(&out);
        let theirs: BTreeMap<&str, Vec<u8>> = step["answers"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(name, body)| (name.as_str(), hex(body.as_str().unwrap())))
            .collect();
        assert_eq!(
            ours.keys().collect::<Vec<_>>(),
            theirs.keys().collect::<Vec<_>>(),
            "{place}"
        );
        for (packet, body) in &theirs {
            if *packet == "block_entity_data" {
                assert_eq!(block_data(&ours[packet]), block_data(body), "{place}");
            } else {
                assert_eq!(&ours[packet], body, "{place}: {packet}");
            }
        }
        if let Some(left) = step["left"].as_i64() {
            let held = &scene.session.inventory.player_slots[HOTBAR_MENU_FIRST];
            assert_eq!(i64::from(held.count), left, "{place}");
        }
        compared += 1;
    }
    compared
}

#[test]
fn signs_answer_like_the_real_server() {
    let file = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../mako-difftest/traces/1.21.11-own-signs/answers.json"
    );
    let trace: BTreeMap<String, Vec<Value>> =
        serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
    let compared: BTreeMap<&str, usize> = trace
        .iter()
        .map(|(name, steps)| (name.as_str(), replay(name, steps)))
        .collect();
    let all: usize = compared.values().sum();
    assert_eq!((compared.len(), all), (17, 210), "{compared:?}");
}

const AT: BlockPos = BlockPos { x: 0, y: 4, z: 2 };

fn text(line: &str) -> SignUpdate {
    SignUpdate {
        position: AT,
        front: true,
        lines: [line, "", "", ""].map(String::from),
    }
}

#[test]
fn only_an_open_editor_writes_and_only_once() {
    let mut scene = scene(GameMode::Survival);
    scene.put([0, 4, 2], "oak_sign[rotation=8]");
    let written = text("mine").encode().unwrap();
    assert!(answers(&scene.feed(&written)).is_empty(), "never opened");

    scene.session.sign = Some(AT);
    let strange = text("\u{a7}cred \u{a7}lbold\nb").encode().unwrap();
    let out = answers(&scene.feed(&strange));
    let (_, data) = block_data(&out["block_entity_data"]);
    let lines = data.get("front_text").and_then(|side| side.get("messages"));
    let Some(Nbt::List(lines)) = lines else {
        panic!("{data:?}");
    };
    assert_eq!(lines[0], Nbt::String("red bold\nb".into()));
    assert!(answers(&scene.feed(&written)).is_empty(), "closed again");

    // The sign was replaced while its editor was open.
    scene.session.sign = Some(AT);
    scene.put([0, 4, 2], "stone");
    assert!(answers(&scene.feed(&written)).is_empty());
    assert!(scene.world.block_data((0, 4, 2)).is_none());
}

#[test]
fn a_saved_sign_comes_back_with_its_chunk() {
    let dir = tempfile::tempdir().unwrap();
    let mut before = scene(GameMode::Survival);
    before.put([0, 4, 2], "oak_sign[rotation=8]");
    before.put([1, 4, 2], "oak_sign[rotation=8]");
    before.session.sign = Some(AT);
    before.feed(&text("kept").encode().unwrap());
    let data = before.world.block_data((0, 4, 2)).unwrap().clone();
    assert!(
        before
            .world
            .set_block_data((1, 4, 2), data.clone())
            .is_some()
    );
    before.world.save_block_data(dir.path()).unwrap();

    let mut after = scene(GameMode::Survival);
    after.put([0, 4, 2], "oak_sign[rotation=3]");
    // An older Mako put a stone there and left the file alone.
    after.put([1, 4, 2], "stone");
    after.world.load_block_data(dir.path());
    assert_eq!(after.world.block_data((0, 4, 2)), Some(&data));
    assert_eq!(after.world.block_data((1, 4, 2)), None);
    // Nobody is near: columns without edits are dropped, one with a sign never.
    let count = after.world.loaded_chunks();
    after.world.block(320, 4, 0);
    after.world.evict_far(&[(100, 100)], 4);
    assert_eq!(
        after.world.loaded_chunks(),
        count,
        "only the untouched one is gone"
    );
    assert!(after.world.take_unsaved().contains(&(0, 0)));
    let chunk = after.world.chunk_packet(0, 0);
    let sent = with_data(&chunk);
    assert_eq!(sent.len(), 1);
    assert_eq!((sent[0].x, sent[0].y, sent[0].z), (0, 4, 2));
    assert_eq!(sent[0].kind, 7);
    assert_eq!(sent[0].data.as_ref(), after.world.block_data((0, 4, 2)));
}

/// The block entities with a text. The ground of these worlds has numbers that are signs in the
/// small registry of the tests, so there are others.
fn with_data(chunk: &ChunkData) -> Vec<&BlockEntity> {
    let entities = chunk.block_entities.iter();
    entities.filter(|entity| entity.data.is_some()).collect()
}

/// The column of a sign counts as edited in both kinds of worlds, also after loading it.
#[test]
fn the_column_of_a_sign_is_never_dropped() {
    let registry = Arc::new(blocks());
    let sign = registry.default_state("minecraft:oak_sign").unwrap();
    let make: [fn(&BlockRegistry) -> ServerWorld; 2] = [
        |_| ServerWorld::flat(Dimension::OVERWORLD, FlatBlocks::default()),
        |registry| ServerWorld::generated_current(Dimension::OVERWORLD, registry, 7),
    ];
    for make in make {
        let dir = tempfile::tempdir().unwrap();
        let mut world = make(&registry);
        world.set_registry(registry.clone());
        let (x, y, z) = (330, 200, 5);
        assert!(world.set_block(x, y, z, sign));
        let data = Nbt::Compound(vec![("is_waxed".into(), Nbt::Byte(1))]);
        assert_eq!(world.set_block_data((x, y, z), data.clone()), Some(7));
        world.block(-330, 0, 5);
        world.evict_far(&[(0, 0)], 4);
        assert_eq!(world.chunk_positions(), [(20, 0)]);
        assert_eq!(world.block(x, y, z), Some(sign));
        world.save_block_data(dir.path()).unwrap();
        let sections = world.chunk_diff(20, 0).unwrap();

        let mut loaded = make(&registry);
        loaded.set_registry(registry.clone());
        assert!(loaded.apply_chunk(20, 0, &sections));
        loaded.load_block_data(dir.path());
        loaded.evict_far(&[(0, 0)], 4);
        assert_eq!(loaded.block(x, y, z), Some(sign));
        assert_eq!(loaded.block_data((x, y, z)), Some(&data));
        let chunk = loaded.chunk_packet(20, 0);
        let sent = with_data(&chunk);
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].data, Some(data));
    }
}
