//! Set Camera on a server of its own (`tools/net-fixture-server.py`, scenes `camera*.json` in
//! `scenarios/1.21.11-network`, oracle runs 52137609721, 52139662573, 52141860299,
//! 52141803730 and 52156201595): the real client looks through an entity in every game mode, in the same tick
//! clicks from the entity's eyes, slides and falls on without the keys and reports no movement.
//! Our player gets the recorded packets and keys, and every tick it must stand where the real one
//! stood, to the last bit, and send what the real one sent.
//!
//! The scenes called `*_spectator` are left out: the fixture never lists the player with a game
//! mode, so the real client did not act as a spectator there. `spectator_camera_1211` has one.

use std::collections::HashMap;
use std::error::Error;
use std::fs;
use std::path::Path;

use mako_client_v774::v774_player::{Key, LocalPlayer, Outgoing};
use mako_client_v774::v774_spectator_view::Watched;
use mako_physics_v774::{Input, InteractionPacket, MovePacket, WorldCollider};
use mako_protocol::Packet;
use mako_protocol::v774::configuration::{Registry, RegistryEntry};
use mako_protocol::v774::entities::clientbound::{
    ACTION_UPDATE_GAME_MODE, MoveEntityRot, PlayerInfoEntry, PlayerInfoUpdate, RemoveEntities,
    SetPassengers, SpawnEntity,
};
use mako_protocol::v774::hud::clientbound::SetCamera;
use mako_protocol::v774::play::clientbound::{PlayerAbilities, SyncPosition};
use mako_protocol::v774::session::PlayEvent;
use mako_world_v774::{
    AIR, BiomeSection, BlockRegistry, Column, Dimension, LightSection, Motions, RegistryLookups,
    Section, World,
};
use serde_json::{Value, json};

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const FILES: [&str; 5] = [
    "camera",
    "camera_aim",
    "camera_keys",
    "camera_more",
    "camera_moving",
];
const SET: &str = "1.21.11-network";
const OWN_ID: i32 = 1;
const TICK: f32 = 0.05;
const ENTITY_TYPES: usize = 157;

/// Serverbound packet ids of the play state (Minecraft Wiki, protocol 774).
const TICK_END: i64 = 0x0c;
const TELEPORT_ANSWER: i64 = 0x00;
const PLAYER_LOADED: i64 = 0x2b;
const COMPARED: [i64; 17] = [
    0x00, 0x19, 0x1d, 0x1e, 0x1f, 0x20, 0x21, 0x22, 0x23, 0x24, 0x27, 0x28, 0x29, 0x2a, 0x34, 0x3c,
    0x3f,
];

fn read(kind: &str, name: &str) -> Result<Value> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(kind)
        .join(SET)
        .join(format!("{name}.json"));
    let text = fs::read_to_string(&path).map_err(|e| format!("{} ({e})", path.display()))?;
    Ok(serde_json::from_str(&text)?)
}

fn unhex(text: &str) -> Result<Vec<u8>> {
    (0..text.len())
        .step_by(2)
        .map(|at| Ok(u8::from_str_radix(&text[at..at + 2], 16)?))
        .collect()
}

fn list(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

fn int(value: &Value) -> Result<i64> {
    Ok(value.as_i64().ok_or("number")?)
}

/// The body of the first packet with this id in the frames the server sent.
fn sent_by_server<P: Packet>(event: &Value) -> Result<P> {
    let mut rest = unhex(event["frames"].as_str().ok_or("frames")?)?;
    while !rest.is_empty() {
        let digits = 1 + rest.iter().position(|b| b & 0x80 == 0).ok_or("length")?;
        let length = rest[..digits]
            .iter()
            .rev()
            .fold(0, |sum, byte| sum << 7 | usize::from(byte & 0x7f));
        let frame: Vec<u8> = rest.drain(..digits + length).skip(digits).collect();
        if i32::from(frame[0]) == P::ID {
            return Ok(P::decode_body(&mut &frame[1..])?);
        }
    }
    Err("no such packet".into())
}

fn wire(packet: &Outgoing) -> Result<(i64, String)> {
    fn of<P: Packet>(packet: &P) -> Result<(i64, String)> {
        let mut out = Vec::new();
        packet.encode_body(&mut out)?;
        let text = out.iter().map(|byte| format!("{byte:02x}")).collect();
        Ok((i64::from(P::ID), text))
    }
    match packet {
        Outgoing::ConfirmTeleport(p) => of(p),
        Outgoing::Move(MovePacket::Pos(p)) => of(p),
        Outgoing::Move(MovePacket::PosRot(p)) => of(p),
        Outgoing::Move(MovePacket::Rot(p)) => of(p),
        Outgoing::Move(MovePacket::StatusOnly(p)) => of(p),
        Outgoing::Input(p) => of(p),
        Outgoing::PlayerCommand(p) => of(p),
        Outgoing::Abilities(p) => of(p),
        Outgoing::SteerBoat(p) => of(p),
        Outgoing::MoveVehicle(p) => of(p),
        Outgoing::PlayerLoaded(p) => of(p),
        Outgoing::TickEnd(p) => of(p),
        Outgoing::PickBlock(p) => of(p),
        Outgoing::PickEntity(p) => of(p),
        Outgoing::Interact(InteractionPacket::Attack(p)) => of(p),
        Outgoing::Interact(InteractionPacket::Swing(p)) => of(p),
        Outgoing::Interact(InteractionPacket::Action(p)) => of(p),
        Outgoing::Interact(InteractionPacket::UseItemOn(p)) => of(p),
        Outgoing::Interact(InteractionPacket::UseItem(p)) => of(p),
        Outgoing::Interact(InteractionPacket::HeldSlot(p)) => of(p),
        _ => Ok((-1, String::new())),
    }
}

/// The player's own tab list entry, which the scene does not hold.
fn tab_list(local: &mut LocalPlayer, mode: i32) {
    let update = PlayerInfoUpdate {
        actions: ACTION_UPDATE_GAME_MODE,
        entries: vec![PlayerInfoEntry {
            game_mode: Some(mode),
            ..PlayerInfoEntry::default()
        }],
    };
    local.apply_event(&PlayEvent::PlayerInfoUpdate(update), &mut Vec::new());
}

/// The entity types the scenes use, by number.
fn entity_names() -> Vec<String> {
    let mut names: Vec<String> = (0..ENTITY_TYPES).map(|id| format!("mako:{id}")).collect();
    for (id, name) in [
        (5, "armor_stand"),
        (30, "cow"),
        (89, "oak_boat"),
        (100, "pig"),
        (150, "zombie"),
    ] {
        names[id] = format!("minecraft:{name}");
    }
    names
}

/// The chunks of a scene: stone in the four layers above height 0.
fn world(scene: &Value, blocks: &BlockRegistry) -> Result<World> {
    let types = Registry {
        id: "minecraft:entity_type".into(),
        entries: entity_names()
            .into_iter()
            .map(|id| RegistryEntry { id, data: None })
            .collect(),
    };
    let dimension = Dimension::OVERWORLD;
    let mut world = World::new(dimension);
    world.registries = RegistryLookups::from_registries(&[types], &[])?;
    let stone = blocks.default_state("minecraft:stone").ok_or("stone")?;
    for chunk in list(&scene["chunks"]) {
        let (cx, cz) = (int(&chunk[0])? as i32, int(&chunk[1])? as i32);
        let column = Column {
            sections: vec![Section::Uniform(AIR); dimension.sections()],
            biomes: vec![BiomeSection::Uniform(0); dimension.sections()],
            sky_light: vec![LightSection::Uniform(0); dimension.light_sections()],
            block_light: vec![LightSection::Uniform(0); dimension.light_sections()],
            block_entities: Default::default(),
        };
        world.insert_column(cx, cz, column);
        for x in 0..16 {
            for y in 0..4 {
                for z in 0..16 {
                    world.set_block(cx * 16 + x, y, cz * 16 + z, stone);
                }
            }
        }
    }
    Ok(world)
}

/// What happened between two Client Tick Ends of the recording.
#[derive(Default)]
struct Step<'a> {
    server: Vec<&'a Value>,
    sent: Vec<(i64, String)>,
}

fn steps(events: &Value) -> Result<Vec<Step<'_>>> {
    let mut steps = vec![Step::default()];
    for event in list(events).filter(|event| event["state"] == "play") {
        let step = steps.last_mut().ok_or("step")?;
        if event["dir"] == "out" {
            step.server.push(event);
            continue;
        }
        let id = int(&event["id"])?;
        if COMPARED.contains(&id) || id == PLAYER_LOADED {
            step.sent
                .push((id, event["hex"].as_str().ok_or("hex")?.to_owned()));
        } else if id == TICK_END {
            steps.push(Step::default());
        }
    }
    Ok(steps)
}

fn replay(scene: &Value, events: &Value, track: &Value) -> Result<(usize, usize)> {
    let blocks = BlockRegistry::from_blocks_report(
        json!({
            "minecraft:air": {"states": [{"id": 0, "default": true}]},
            "minecraft:stone": {"states": [{"id": 1, "default": true}]},
        })
        .to_string()
        .as_bytes(),
    )?;
    let mut world = world(scene, &blocks)?;
    let tracked: HashMap<i64, &Value> = list(track)
        .filter_map(|tick| Some((tick["tick"].as_i64()?, tick)))
        .collect();
    let mut keys_at: HashMap<i64, &Value> = HashMap::new();
    for entry in list(&scene["input"]) {
        keys_at.insert(int(&entry["tick"])?, entry);
    }
    let mut local = LocalPlayer::new();
    let mode = int(&scene["game_mode"]).unwrap_or(0) as i8;
    local.join(OWN_ID, mode, false);
    tab_list(&mut local, mode.into());
    local.begin_loading();
    local.set_entity_names(entity_names());
    let mut watched: Option<Watched> = None;
    let mut motions = Motions::default();
    let mut waiting: Vec<&Value> = Vec::new();
    let mut input = Input::default();
    let (mut packets, mut ticks) = (0, 0);
    let all = steps(events)?;
    // The last step has no tick end.
    for (tick, step) in all[..all.len() - 1].iter().enumerate() {
        let level_tick = i64::try_from(tick)? + 1;
        let mut out = Vec::new();
        let answers = step.sent.iter().filter(|(id, _)| *id == TELEPORT_ANSWER);
        let mut answers = answers.count();
        waiting.extend(&step.server);
        // The server writes a packet down when it sends it. A teleport counts when the client
        // answers it, a Set Camera when the recorded camera moves.
        let camera = tracked
            .get(&level_tick)
            .and_then(|tick| tick["camera"].as_i64());
        let riding = tracked
            .get(&level_tick)
            .and_then(|tick| tick["vehicle"].as_i64());
        let mut later = Vec::new();
        for event in std::mem::take(&mut waiting) {
            let kind = event["kind"].as_str().ok_or("kind")?;
            match kind {
                "teleport" | "respawn" if answers == 0 => later.push(event),
                "passengers" if riding != event["vehicle"].as_i64() => later.push(event),
                "camera" if event["id"].as_i64() != camera && world_has(&world, event) => {
                    later.push(event);
                }
                "teleport" => {
                    answers -= 1;
                    local.apply_position(&sent_by_server::<SyncPosition>(event)?, &mut out);
                }
                "respawn" => {
                    answers -= 1;
                    local.respawn(OWN_ID, int(&scene["game_mode"])? as i8, false, 0);
                    local.begin_loading();
                    watched = None;
                    local.apply_position(&sent_by_server::<SyncPosition>(event)?, &mut out);
                    // The screen of the respawn lets go of the held keys.
                    input = Input::default();
                }
                "camera" => {
                    let camera: SetCamera = sent_by_server(event)?;
                    watched = Watched::after(watched.take(), camera.camera_id, OWN_ID, &world);
                }
                "passengers" => {
                    let set: SetPassengers = sent_by_server(event)?;
                    local.passengers_changed(set.entity_id, &set.passengers);
                    world.entities.set_passengers(&set);
                }
                "spawn" => world.entities.spawn(&sent_by_server::<SpawnEntity>(event)?),
                "rotate_entity" => {
                    let turn: MoveEntityRot = sent_by_server(event)?;
                    world.entities.rotate(&turn);
                }
                "remove" => {
                    let remove: RemoveEntities = sent_by_server(event)?;
                    if let Some(watched) = &mut watched {
                        watched.removed(&remove.entity_ids);
                    }
                    world.entities.remove(&remove);
                }
                "abilities" => {
                    let set: PlayerAbilities = sent_by_server(event)?;
                    local.apply_abilities(set.flags, set.flying_speed, set.walking_speed);
                }
                _ => {}
            }
        }
        waiting = later;
        if step.sent.iter().any(|(id, _)| *id == PLAYER_LOADED) {
            local.finish_loading(&mut out);
        }
        if let Some(real) = tracked.get(&level_tick) {
            let bits = |key: &str| -> Result<u64> {
                Ok(u64::from_str_radix(real[key].as_str().ok_or("bits")?, 16)?)
            };
            let real = [bits("x")?, bits("y")?, bits("z")?];
            let ours = local.position().map(f64::to_bits);
            if tick > 0 && ours != real {
                let show = |place: [u64; 3]| place.map(f64::from_bits);
                let text = format!("tick {tick}: at {:?}, real {:?}", show(ours), show(real));
                return Err(text.into());
            }
        }
        if let Some(entry) = keys_at.get(&level_tick) {
            let keys = entry["keys"].as_str().unwrap_or("");
            let down = |key: char| keys.contains(key);
            input = Input {
                forward: down('W'),
                backward: down('S'),
                left: down('A'),
                right: down('D'),
                jump: down('J'),
                shift: down('N'),
                sprint: down('R'),
                ..Input::default()
            };
            local.hold(down('L'), down('U'));
            for key in keys.chars() {
                match key {
                    'C' => local.press(Key::Attack),
                    'V' => local.press(Key::Use),
                    'M' => local.press(Key::Pick { data: false }),
                    'F' => local.press(Key::SwapHands),
                    _ => {}
                }
            }
            local.hold(down('L'), down('U'));
            if let Some(slot) = entry["slot"].as_i64() {
                local.press(Key::Hotbar(slot as i16 - 1));
            }
            if let Some(turn) = entry["turn"].as_array() {
                // The recorder turns the view in steps of the mouse.
                let degrees = |at: usize| {
                    const STEP: f64 = 0.15;
                    (turn[at].as_f64().unwrap_or(0.0) / STEP) as f32 * STEP as f32
                };
                local.turn(degrees(0), degrees(1));
            }
        }
        motions.track(&world.entities);
        if let Some(watched) = &mut watched {
            watched.follow(&world, &motions);
            // How an entity glides from one place to the next is tested elsewhere (`interp_1211`).
            if let Some(place) = tracked.get(&level_tick).map(|tick| &tick["watched"])
                && place.is_array()
            {
                for (axis, bits) in watched.feet.iter_mut().zip(list(place)) {
                    let bits = bits.as_str().ok_or("bits")?;
                    *axis = f64::from_bits(u64::from_str_radix(bits, 16)?);
                }
            }
        }
        local.set_watched(watched.clone());
        local.gather_pushers(&world, "MakoOracle");
        {
            let collider = WorldCollider::new(&world, &blocks);
            local.advance(TICK, input, &collider, &mut out);
        }
        local.commit_predicted_placements(&mut world);
        if let Some((id, position, yaw)) = local.controlled_vehicle() {
            world.entities.place(id, position, yaw);
        }
        motions.advance(TICK, &world.entities);
        let ours = out.iter().map(wire).collect::<Result<Vec<_>>>()?;
        let ours: Vec<_> = ours.into_iter().filter(|(id, _)| *id != TICK_END).collect();
        if ours != step.sent {
            return Err(format!("tick {tick}: sends {ours:x?}, real {:x?}", step.sent).into());
        }
        packets += ours.len();
        ticks += 1;
    }
    Ok((packets, ticks))
}

fn world_has(world: &World, event: &Value) -> bool {
    event["id"]
        .as_i64()
        .is_some_and(|id| id == i64::from(OWN_ID) || world.entities.get(id as i32).is_some())
}

#[test]
fn a_camera_in_an_entity_stops_the_reports_and_aims_the_clicks() -> Result {
    let mut failures = Vec::new();
    let (mut scenes, mut packets, mut ticks) = (0, 0, 0);
    for file in FILES {
        let scenarios = read("scenarios", file)?;
        let trace = read("traces", file)?;
        let tracks = read("traces", &format!("{file}-tracks"))?;
        for scene in list(&scenarios) {
            let name = scene["name"].as_str().ok_or("name")?;
            if name.ends_with("_spectator") || scene["steps"].is_array() {
                continue;
            }
            let named = |list_: &Value, key: &str| -> Option<Value> {
                list(list_).find(|entry| entry[key] == name).cloned()
            };
            let recorded = named(&trace["scenarios"], "name").ok_or("no recording")?;
            let track = list(&tracks)
                .find(|entry| entry["scenario"] == name && entry["label"] == "track")
                .ok_or("no track")?;
            match replay(
                scene,
                &recorded["connections"][0]["events"],
                &track["ticks"],
            ) {
                Ok((sent, ran)) => {
                    scenes += 1;
                    packets += sent;
                    ticks += ran;
                }
                Err(error) => failures.push(format!("{file} {name}: {error}")),
            }
        }
    }
    println!("{scenes} scenes, {ticks} ticks, {packets} packets");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(scenes, 46);
    Ok(())
}
