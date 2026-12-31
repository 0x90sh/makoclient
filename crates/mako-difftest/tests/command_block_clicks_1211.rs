//! Who opens the screen of a command block: every click of `1.21.11-screens-command-block`
//! (`12_rights` and `17_minecart`, oracle run 52960607910) made by our player, who must send the
//! same packets and open the screen for the same clicks.

use std::error::Error;
use std::fs;
use std::path::Path;

use mako_client_v774::v774_command_block::CommandTarget;
use mako_client_v774::v774_player::{Key, LocalPlayer, Outgoing};
use mako_physics_v774::{BlockPhysicsTable, Input, InteractionPacket, WorldCollider};
use mako_protocol::Packet;
use mako_protocol::v774::configuration::{Registry, RegistryEntry};
use mako_protocol::v774::entities::LpVec3;
use mako_protocol::v774::entities::clientbound::{EntityAttribute, SpawnEntity, UpdateAttributes};
use mako_protocol::v774::play::BlockPos;
use mako_protocol::v774::play::clientbound::SyncPosition;
use mako_protocol::v774::session::PlayEvent;
use mako_protocol::v774::slot::Slot;
use mako_world_v774::{
    AIR, BiomeSection, BlockRegistry, Column, Dimension, ItemRegistry, LightSection,
    RegistryLookups, ReportNames, Section, World,
};
use serde_json::Value;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const BLOCKS: &[u8] = br#"{
    "minecraft:air": {"states": [{"id": 0, "default": true}]},
    "minecraft:stone": {"states": [{"id": 1, "default": true}]},
    "minecraft:command_block": {"states": [{"id": 2, "default": true, "properties": {"conditional": "false", "facing": "north"}}]}
}"#;
/// An item whose name is a block's places that block.
const ITEM_REPORT: &[u8] = br#"{
    "minecraft:air": {},
    "minecraft:stone": {"components": {"minecraft:item_name": {"translate": "block.minecraft.stone"}}},
    "minecraft:stick": {}
}"#;
const ITEMS: [&str; 3] = ["minecraft:air", "minecraft:stone", "minecraft:stick"];
const ATTRIBUTES: [&str; 2] = [
    "minecraft:block_interaction_range",
    "minecraft:entity_interaction_range",
];
const CREATIVE_RANGE: f64 = 5.0;
const PLAYER: i32 = 1;
const CART: i32 = 3;
const HOTBAR_MENU_FIRST: usize = 36;
/// The lowest permission level that may change command blocks.
const OPERATOR_LEVEL: i64 = 2;
const TICK: f32 = 0.05;

fn registry(id: &str, names: &[&str]) -> Registry {
    let entry = |name: &&str| RegistryEntry {
        id: (*name).to_owned(),
        data: None,
    };
    Registry {
        id: id.to_owned(),
        entries: names.iter().map(entry).collect(),
    }
}

/// The body of a packet as the recording writes it.
fn hex(packet: &impl Packet) -> Result<String> {
    let body = packet.encode()?.split_off(1);
    Ok(body.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// The packets of a click without their sequence numbers, which are one byte here. The
/// recording's numbers go on from scene to scene.
fn sent(out: &[Outgoing]) -> Result<Vec<String>> {
    let mut list = Vec::new();
    for packet in out {
        let Outgoing::Interact(packet) = packet else {
            continue;
        };
        list.push(match packet {
            InteractionPacket::UseItemOn(p) => {
                let body = hex(p)?;
                format!("use_item {}", &body[..body.len() - 2])
            }
            InteractionPacket::UseItem(p) => {
                let body = hex(p)?;
                format!("use {}{}", &body[..2], &body[4..])
            }
            InteractionPacket::Attack(p) => format!("use_entity {}", hex(p)?),
            InteractionPacket::Swing(p) if p.hand == 0 => "swing MAIN_HAND".into(),
            InteractionPacket::HeldSlot(_) => continue,
            other => format!("{other:?}"),
        });
    }
    Ok(list)
}

fn world(cart: bool, blocks: &BlockRegistry, held: &str) -> Result<World> {
    let mut world = World::new(Dimension::OVERWORLD);
    world.registries = RegistryLookups::from_registries(
        &[
            registry("minecraft:item", &ITEMS),
            registry(
                "minecraft:entity_type",
                &["minecraft:command_block_minecart"],
            ),
        ],
        &[],
    )?;
    for x in -1..=1 {
        for z in -1..=1 {
            world.insert_column(x, z, air_column());
        }
    }
    let stone = blocks.default_state("minecraft:stone").ok_or("stone")?;
    for x in -8..=8 {
        for z in -8..=8 {
            world.set_block(x, 3, z, stone);
        }
    }
    if cart {
        world.set_block(0, 4, 2, stone);
        world.entities.spawn(&SpawnEntity {
            entity_id: CART,
            uuid: 7,
            kind: 0,
            position: [0.5, 5.0, 2.5],
            velocity: LpVec3::default(),
            pitch: 0,
            yaw: 0,
            head_yaw: 0,
            data: 0,
        });
    } else {
        let block = blocks.default_state("minecraft:command_block");
        world.set_block(0, 5, 2, block.ok_or("command block")?);
    }
    if let Some(item) = ITEMS.iter().position(|name| *name == held) {
        world.inventory.player_slots[HOTBAR_MENU_FIRST] = Slot {
            count: 1,
            item_id: i32::try_from(item)?,
            ..Slot::empty()
        };
    }
    Ok(world)
}

fn air_column() -> Column {
    let dimension = Dimension::OVERWORLD;
    Column {
        sections: vec![Section::Uniform(AIR); dimension.sections()],
        biomes: vec![BiomeSection::Uniform(0); dimension.sections()],
        sky_light: vec![LightSection::Uniform(0); dimension.light_sections()],
        block_light: vec![LightSection::Uniform(0); dimension.light_sections()],
        block_entities: Default::default(),
    }
}

#[test]
fn the_same_clicks_open_the_screen_as_in_the_real_client() -> Result {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("traces/1.21.11-screens-command-block/clicks.json");
    let cases: Vec<Value> = serde_json::from_slice(&fs::read(path)?)?;
    let blocks = BlockRegistry::from_blocks_report(BLOCKS)?;
    let table = BlockPhysicsTable::new(&blocks);
    let report = ItemRegistry::from_items_report(ITEM_REPORT)?;
    let mut failures = Vec::new();
    let mut opened = 0;
    for case in &cases {
        let cart = case["on"] == "cart";
        let held = case["held"].as_str().ok_or("held")?;
        let mut world = world(cart, &blocks, held)?;
        let mut out = Vec::new();
        let mut local = LocalPlayer::new();
        local.set_report_data(
            &report,
            ReportNames::from_names(ATTRIBUTES),
            ReportNames::from_names([]),
        );
        let (mode, abilities) = match case["mode"].as_str().ok_or("mode")? {
            "survival" => (0, 0),
            "creative" => (1, 0b1000),
            "adventure" => (2, 0),
            "spectator" => (3, 0b0111),
            other => return Err(other.into()),
        };
        local.join(PLAYER, mode, false);
        local.apply_abilities(abilities, 0.05, 0.1);
        local.set_operator(case["level"].as_i64().ok_or("level")? >= OPERATOR_LEVEL);
        if mode == 1 {
            let ranges = [0, 1].map(|id| EntityAttribute {
                id,
                base: CREATIVE_RANGE,
                modifiers: Vec::new(),
            });
            let ranges = UpdateAttributes {
                entity_id: PLAYER,
                attributes: ranges.into(),
            };
            local.apply_event(&PlayEvent::Attributes(ranges), &mut out);
        }
        let place = SyncPosition {
            teleport_id: 1,
            position: [0.5, 4.0, 0.5],
            motion: [0.0; 3],
            yaw: 0.0,
            pitch: 0.0,
            relative: 0,
        };
        local.apply_event(&PlayEvent::Position(place), &mut out);
        let input = Input {
            shift: case["sneak"] == true,
            ..Input::default()
        };
        // The hands come up and a sneaking player goes down.
        for tick in 0..=10 {
            if tick == 10 {
                out.clear();
                local.press(Key::Use);
            }
            local.gather_pushers(&world, "MakoOracle");
            let collider = WorldCollider::new(&world, &blocks).with_table(&table);
            local.advance(TICK, input, &collider, &mut out);
            local.commit_predicted_placements(&mut world);
        }
        let target = match (case["opens"] == true, cart) {
            (false, _) => None,
            (true, true) => Some(CommandTarget::Minecart(CART)),
            (true, false) => Some(CommandTarget::Block(BlockPos { x: 0, y: 5, z: 2 })),
        };
        opened += usize::from(target.is_some());
        let sends = case["sends"].as_array().ok_or("sends")?;
        let sends: Vec<&str> = sends.iter().filter_map(Value::as_str).collect();
        let ours = (sent(&out)?, local.take_command_target());
        if ours.0 != sends || ours.1 != target {
            failures.push(format!("{case}\n    ours {ours:?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!((cases.len(), opened), (32, 13));
    Ok(())
}
