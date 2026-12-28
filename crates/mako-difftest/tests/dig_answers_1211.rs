//! Digging while the server's answers come late, together with other blocks or not at all, against
//! the real 1.21.11 client (`traces/1.21.11-dig-answers`). The attack key stays down on a wall; the
//! recorded block updates, section updates and acknowledgements go through the client in the tick
//! the real client handled them, and every dig and swing packet must be the same.
//!
//! In `1.21.11-dig-wet` the player stands in a pool, breaks a plant, a waterlogged block or a dry one
//! next to it and stays or walks on. There the place must be the same too: an air cell in the water
//! would pull the player until the server's answer comes.

use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};

use mako_client_v774::v774_player::{Key, LocalPlayer, Outgoing};
use mako_physics_v774::{Input, InteractionPacket, Interactor, Player, WorldCollider};
use mako_protocol::Packet;
use mako_protocol::v774::entities::clientbound::AcknowledgeBlockChange;
use mako_protocol::v774::hud::clientbound::PlayerRotation;
use mako_protocol::v774::play::clientbound::{BlockUpdate, SectionBlocksUpdate};
use mako_world_v774::{
    AIR, BiomeSection, BlockRegistry, BlockState, Column, Dimension, LightSection, Section, World,
};
use serde_json::{Value, json};

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const TICK: f32 = 0.05;
/// Numbers of the real game as the recorded updates give them: still water, and kelp of any age.
const WATER: i32 = 86;
const KELP: std::ops::Range<i32> = 14859..14886;

fn dir(kind: &str, set: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(kind).join(set)
}

fn int(v: &Value) -> Result<i32> {
    Ok(i32::try_from(v.as_i64().ok_or("expected integer")?)?)
}

fn f64_at(v: &Value, key: &str) -> Result<f64> {
    let hex = v[key].as_str().ok_or("expected hex")?;
    Ok(f64::from_bits(u64::from_str_radix(hex, 16)?))
}

fn body<P: Packet>(packet: &Value) -> Result<P> {
    let wire = packet["wire"].as_str().ok_or("wire")?;
    let bytes = (0..wire.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&wire[i..i + 2], 16))
        .collect::<std::result::Result<Vec<u8>, _>>()?;
    Ok(P::decode_body(&mut bytes.as_slice())?)
}

fn build_world(scenario: &Value, blocks: &BlockRegistry) -> Result<World> {
    let dimension = Dimension::OVERWORLD;
    let mut world = World::new(dimension);
    for x in -2..=2 {
        for z in -2..=2 {
            world.insert_column(
                x,
                z,
                Column {
                    sections: vec![Section::Uniform(AIR); dimension.sections()],
                    biomes: vec![BiomeSection::Uniform(0); dimension.sections()],
                    sky_light: vec![LightSection::Uniform(0); dimension.light_sections()],
                    block_light: vec![LightSection::Uniform(0); dimension.light_sections()],
                    block_entities: Default::default(),
                },
            );
        }
    }
    for b in scenario["blocks"].as_array().ok_or("blocks")? {
        let corner = |key: &str| -> Result<Vec<i32>> {
            b[key].as_array().ok_or("corner")?.iter().map(int).collect()
        };
        let (from, to) = (corner("from")?, corner("to")?);
        let name = b["state"].as_str().ok_or("state")?;
        let state = match name.split_once("[half=") {
            Some((name, half)) => blocks.default_state(name).map(|lower| {
                // The upper half is the number before the lower one.
                lower - BlockState::from(half.starts_with("upper"))
            }),
            None => blocks.default_state(name.split_once('[').map_or(name, |(name, _)| name)),
        }
        .ok_or("no such test block")?;
        for x in from[0]..=to[0] {
            for y in from[1]..=to[1] {
                for z in from[2]..=to[2] {
                    world.set_block(x, y, z, state);
                }
            }
        }
    }
    Ok(world)
}

fn receive(world: &mut World, local: &mut LocalPlayer, packet: &Value) -> Result {
    match packet["type"].as_str().unwrap_or("") {
        "recv_block_update" => {
            let update: BlockUpdate = body(packet)?;
            let at = [update.location.x, update.location.y, update.location.z];
            if !local.hold_block_update(at, update.block_state as BlockState) {
                world.apply_block_update(&update)?;
            }
        }
        "recv_section_blocks_update" => {
            let update: SectionBlocksUpdate = body(packet)?;
            local.apply_section_update(world, &update);
        }
        "recv_block_changed_ack" => {
            let ack: AcknowledgeBlockChange = body(packet)?;
            local.acknowledge_block_changes(world, ack.sequence);
        }
        _ => {}
    }
    Ok(())
}

fn ours(out: &[Outgoing]) -> Result<Vec<String>> {
    let mut list = Vec::new();
    for packet in out {
        match packet {
            Outgoing::Interact(InteractionPacket::Action(action)) => {
                let mut wire = Vec::new();
                action.encode_body(&mut wire)?;
                let hex: String = wire.iter().map(|b| format!("{b:02x}")).collect();
                list.push(format!("dig {hex}"));
            }
            Outgoing::Interact(InteractionPacket::Swing(_)) => list.push("swing".into()),
            _ => {}
        }
    }
    Ok(list)
}

fn theirs(want: &Value) -> Result<Vec<String>> {
    let mut list = Vec::new();
    for packet in want["packets"].as_array().ok_or("packets")? {
        match packet["type"].as_str().unwrap_or("") {
            "dig" => list.push(format!("dig {}", packet["wire"].as_str().ok_or("wire")?)),
            "swing" => list.push("swing".into()),
            _ => {}
        }
    }
    Ok(list)
}

/// The states a scene names or a recorded update holds, with the numbers of the real game for the
/// latter (`WATER` and `KELP`) and free ones for the rest.
fn blocks() -> Result<BlockRegistry> {
    let waterlogged =
        |id: i32| json!([{"id": id, "default": true, "properties": {"waterlogged": "true"}}]);
    let water: Vec<Value> = (0..16)
        .map(|level| {
            json!({"id": WATER + level, "default": level == 0,
                "properties": {"level": level.to_string()}})
        })
        .collect();
    let kelp: Vec<Value> = KELP
        .map(|id| json!({"id": id, "default": id == KELP.start}))
        .collect();
    Ok(BlockRegistry::from_blocks_report(
        json!({
            "minecraft:air": {"states": [{"id": 0, "default": true}]},
            "minecraft:stone": {"states": [{"id": 1, "default": true}]},
            "minecraft:dirt": {"states": [{"id": 10, "default": true}]},
            "minecraft:water": {"states": water},
            "minecraft:seagrass": {"states": [{"id": 1000, "default": true}]},
            "minecraft:tall_seagrass": {"states": [
                {"id": 1001, "properties": {"half": "upper"}},
                {"id": 1002, "default": true, "properties": {"half": "lower"}},
            ]},
            "minecraft:kelp": {"states": kelp},
            "minecraft:kelp_plant": {"states": [{"id": 1004, "default": true}]},
            "minecraft:tube_coral": {"states": waterlogged(1005)},
            "minecraft:sea_pickle": {"states": waterlogged(1006)},
            "minecraft:slime_block": {"states": [{"id": 1007, "default": true}]},
        })
        .to_string()
        .as_bytes(),
    )?)
}

fn replay(scenario: &Value, trace: &Value, places: bool) -> Result<Option<String>> {
    let blocks = blocks()?;
    let mut world = build_world(scenario, &blocks)?;
    let (initial, ticks) = trace["ticks"]
        .as_array()
        .and_then(|ticks| ticks.split_first())
        .ok_or("ticks")?;
    let mut local = LocalPlayer::new();
    local.join(int(&initial["entity_id"])?, 0, false);
    let mut player = Player::new(
        f64_at(initial, "x")?,
        f64_at(initial, "y")?,
        f64_at(initial, "z")?,
        0.0,
        0.0,
    );
    player.on_ground = initial["on_ground"] == true;
    player.velocity = [
        f64_at(initial, "motion_x")?,
        f64_at(initial, "motion_y")?,
        f64_at(initial, "motion_z")?,
    ];
    local.replace_physics(player);
    local.replace_interactor(Interactor::with_sequence(int(
        &initial["interaction_sequence"],
    )?));

    let mut script = Vec::new();
    for step in scenario["steps"].as_array().ok_or("steps")? {
        script.extend((0..int(&step["ticks"])?).map(|at| (step, at == 0)));
    }
    if script.len() != ticks.len() {
        return Err(format!("{} ticks for {} steps", ticks.len(), script.len()).into());
    }
    let start = |key: &str| scenario["start"][key].as_f64().ok_or("start");
    let (mut yaw, mut pitch) = (start("yaw")?, start("pitch")?);
    let mut out = Vec::new();
    for (tick, ((step, first), want)) in script.into_iter().zip(ticks).enumerate() {
        out.clear();
        for packet in want["packets"].as_array().ok_or("packets")? {
            receive(&mut world, &mut local, packet)?;
        }
        yaw = step["yaw"].as_f64().unwrap_or(yaw);
        pitch = step["pitch"].as_f64().unwrap_or(pitch);
        local.apply_rotation(&PlayerRotation {
            yaw: yaw as f32,
            relative_yaw: false,
            pitch: pitch as f32,
            relative_pitch: false,
        });
        let collider = WorldCollider::new(&world, &blocks);
        let keys = step["keys"].as_str().unwrap_or("");
        if keys.contains('C') {
            local.press(Key::Attack);
            local.release_attack();
        } else if !keys.contains('L') {
            local.release_attack();
        } else if first && step["still_held"] != true {
            local.press(Key::Attack);
        }
        let input = Input {
            forward: keys.contains('W'),
            jump: keys.contains('J'),
            ..Input::default()
        };
        local.advance(TICK, input, &collider, &mut out);
        local.commit_predicted_placements(&mut world);
        let (ours, theirs) = (ours(&out)?, theirs(want)?);
        if ours != theirs {
            return Ok(Some(format!("tick {tick}: ours {ours:?} vs {theirs:?}")));
        }
        let place = local.position();
        for (axis, ours) in ["x", "y", "z"].into_iter().zip(place) {
            let theirs = f64_at(want, axis)?;
            if places && ours.to_bits() != theirs.to_bits() {
                return Ok(Some(format!("tick {tick}: {axis} ours {ours} vs {theirs}")));
            }
        }
    }
    Ok(None)
}

fn check(set: &str, places: bool) -> Result {
    let mut paths = Vec::new();
    for entry in fs::read_dir(dir("scenarios", set))? {
        paths.push(entry?.path());
    }
    paths.sort();
    let mut failures = Vec::new();
    let mut count = 0;
    for path in paths {
        let scenario: Value = serde_json::from_slice(&fs::read(&path)?)?;
        let name = scenario["name"].as_str().ok_or("name")?;
        if name == "warmup" {
            continue;
        }
        count += 1;
        let trace = fs::read(dir("traces", set).join(format!("{name}.json")))?;
        if let Some(failure) = replay(&scenario, &serde_json::from_slice(&trace)?, places)? {
            failures.push(format!("{name} {failure}"));
        }
    }
    assert!(count > 0);
    assert!(
        failures.is_empty(),
        "{} of {count}, first mismatch each:\n{}",
        failures.len(),
        failures.join("\n")
    );
    Ok(())
}

#[test]
fn digs_match_the_real_client_whatever_the_server_answers() -> Result {
    check("1.21.11-dig-answers", false)
}

#[test]
fn a_block_broken_in_water_leaves_what_the_real_client_leaves() -> Result {
    check("1.21.11-dig-wet", true)
}
