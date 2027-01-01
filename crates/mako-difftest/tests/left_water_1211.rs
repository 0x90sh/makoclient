//! What a player who breaks ice, a block that holds water or a water plant leaves behind, as the real
//! 1.21.11 server was asked (run 53182524352).

use std::collections::BTreeMap;
use std::error::Error;
use std::sync::Arc;

use mako_integrated_server::GameMode;
use mako_integrated_server::v774::{FlatBlocks, Output, ServerConfig, ServerWorld, Session};
use mako_protocol::Packet;
use mako_protocol::packet::{Handshake, NextState};
use mako_protocol::v774::configuration::serverbound as cfg_sb;
use mako_protocol::v774::entities::serverbound::PlayerAction;
use mako_protocol::v774::login::{LoginAcknowledged, LoginStart};
use mako_protocol::v774::play::BlockPos;
use mako_protocol::v774::play::serverbound as play_sb;
use mako_protocol::v774::slot::serverbound::SetCreativeModeSlot;
use mako_protocol::v774::slot::{DataComponent, Slot};
use mako_world_v774::{AIR, BlockRegistry, BlockState, Dimension, ItemRegistry};
use serde_json::{Value, json};

#[allow(dead_code)]
mod game_blocks;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const RECORDED: &str = include_str!("../traces/1.21.11-left-water/dug.jsonl");
const AT: [i32; 3] = [0, 100, 2];
const PICKAXE: &str = "minecraft:netherite_pickaxe";
/// Its number in the enchantment registry a client gets.
const SILK_TOUCH: i32 = 34;
const MAIN_HAND: i16 = 36;
const START: i32 = 0;
const STOP: i32 = 2;
/// Long enough for an ender chest with the bare hand.
const DIGGING: u32 = 3000;

fn state(blocks: &BlockRegistry, text: &str) -> Result<BlockState> {
    let (name, given) = text.split_once('[').unwrap_or((text, ""));
    let mut state = blocks
        .default_state(&format!("minecraft:{name}"))
        .ok_or_else(|| text.to_string())?;
    for pair in given.trim_end_matches(']').split(',') {
        if let Some((key, value)) = pair.split_once('=') {
            state = blocks
                .with_property(state, key, value)
                .ok_or_else(|| text.to_string())?;
        }
    }
    Ok(state)
}

/// A cell counted from the block that is broken.
fn place(text: &str) -> Result<[i32; 3]> {
    let numbers: Vec<i32> = text
        .split(' ')
        .map(str::parse)
        .collect::<std::result::Result<_, _>>()?;
    Ok(numbers.try_into().map_err(|_| text)?)
}

/// Joins an empty world, breaks the block and says which cells are another way than on the real server.
fn dig(
    blocks: &Arc<BlockRegistry>,
    items: &Arc<ItemRegistry>,
    asked: &Value,
) -> Result<Vec<String>> {
    let text = |key: &str| asked[key].as_str().unwrap_or_default();
    let dimension = match text("world") {
        "the_nether" => Dimension::NETHER,
        _ => Dimension::OVERWORLD,
    };
    let air = FlatBlocks {
        bedrock: AIR,
        dirt: AIR,
        grass: AIR,
        stone: AIR,
    };
    let mut world = ServerWorld::flat(dimension, air);
    world.set_registry(blocks.clone());
    let survival = text("mode") == "survival";
    let mut session = Session::new(ServerConfig {
        game_mode: GameMode::Creative,
        view_distance: 2,
        items: items.clone(),
        blocks: blocks.clone(),
        ..Default::default()
    });
    let send = |session: &mut Session, world: &mut ServerWorld, payload: Vec<u8>| {
        session.handle(&payload, world, None, &mut Output::default())
    };
    let hello = Handshake {
        protocol_version: 774,
        server_address: "localhost".into(),
        server_port: 25565,
        next_state: NextState::Login,
    };
    let name = LoginStart {
        name: "Alice".into(),
        uuid: 1,
    };
    for payload in [
        hello.encode()?,
        name.encode()?,
        LoginAcknowledged.encode()?,
        cfg_sb::ClientInformation::default().encode()?,
        cfg_sb::KnownPacks { packs: Vec::new() }.encode()?,
        cfg_sb::AcknowledgeFinishConfiguration.encode()?,
    ] {
        send(&mut session, &mut world, payload)?;
    }
    let stand = play_sb::MovePlayerPosRot {
        x: 0.5,
        y: 100.0,
        z: -0.5,
        yaw: 0.0,
        pitch: 0.0,
        flags: 1,
    };
    send(&mut session, &mut world, stand.encode()?)?;
    if !text("tool").is_empty() {
        let silk = DataComponent::Enchantments(vec![(SILK_TOUCH, 1)]);
        let item = Slot {
            count: 1,
            item_id: items.index(PICKAXE).ok_or("pickaxe")?.into(),
            added: (text("tool") == "silk")
                .then_some(silk)
                .into_iter()
                .collect(),
            removed: Vec::new(),
        };
        let slot = MAIN_HAND;
        send(
            &mut session,
            &mut world,
            SetCreativeModeSlot { slot, item }.encode()?,
        )?;
    }
    if survival {
        let mode = mako_integrated_server::v774::PlayerMode::Survival;
        session.change_mode(mode, &mut Output::default())?;
    }
    for (cell, name) in asked["blocks"].as_object().ok_or("blocks")? {
        let [dx, dy, dz] = place(cell)?;
        let name = name.as_str().ok_or("state")?;
        world.set_block(AT[0] + dx, AT[1] + dy, AT[2] + dz, state(blocks, name)?);
    }
    let [x, y, z] = AT;
    let mut act = |session: &mut Session, status: i32| {
        let packet = PlayerAction {
            status,
            location: BlockPos { x, y, z },
            face: 1,
            sequence: 1,
        };
        send(session, &mut world, packet.encode()?)?;
        Result::Ok(())
    };
    act(&mut session, START)?;
    if survival {
        for _ in 0..DIGGING {
            session.tick(&mut Output::default())?;
        }
        act(&mut session, STOP)?;
    }
    let mut wrong = Vec::new();
    for (cell, name) in asked["left"].as_object().ok_or("left")? {
        let [dx, dy, dz] = place(cell)?;
        let left = world.block(x + dx, y + dy, z + dz).unwrap_or(AIR);
        if left != state(blocks, name.as_str().ok_or("state")?)? {
            let left = blocks.state_name(left).unwrap_or_default();
            wrong.push(format!("{left} instead of {name}"));
        }
    }
    Ok(wrong)
}

#[test]
fn what_is_dug_leaves_its_water() -> Result {
    let blocks = Arc::new(game_blocks::game()?.registry);
    let items = json!({ PICKAXE: {"components": {
        "minecraft:tool": {"rules": [{"blocks": "#minecraft:mineable/pickaxe", "speed": 9.0, "correct_for_drops": true}]}
    }}});
    let items = Arc::new(ItemRegistry::from_items_report(
        items.to_string().as_bytes(),
    )?);
    let mut wrong: BTreeMap<String, u32> = BTreeMap::new();
    let mut shown = Vec::new();
    let mut asked = 0;
    for line in RECORDED.lines() {
        let case: Value = serde_json::from_str(line)?;
        asked += 1;
        let found = dig(&blocks, &items, &case)?;
        if !found.is_empty() {
            shown.push(format!("{case}: {}", found.join(", ")));
        }
        for kind in found {
            *wrong.entry(kind).or_default() += 1;
        }
    }
    assert!(
        wrong.is_empty(),
        "{} of {asked} are left in another way: {wrong:#?}\n{}",
        shown.len(),
        shown[..shown.len().min(20)].join("\n")
    );
    Ok(())
}
