//! What blocks and falls do to a player, tick by tick against the real server. The real client
//! played every scene in its own world (`tools/server-probe/hurt.py`); here its packets go to our
//! server, at the same tick and with the same blocks.

use std::collections::{BTreeMap, BTreeSet};

use mako_protocol::v774::entities::serverbound::PlayerCommand;
use mako_protocol::v774::hud::clientbound::{DamageEvent, PlayerCombatKill};
use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::play::serverbound as play_sb;
use mako_world_v774::{BlockRegistry, ItemRegistry};
use serde::Deserialize;
use serde_json::{Value, json};

use super::hostile_tests::{OWNER, Server, config};
use super::*;

mod blocks;
mod ceilings;
mod deaths;
mod falling;
mod hunger;
mod landings;
mod snow;
mod stalagmites;
mod two;

const NOON: i64 = 6000;
/// The real client and server tick side by side, so a step can arrive some ticks later or earlier.
/// The hits of a scene are ten ticks apart.
const JITTER: usize = 2;
const CLOSE: f64 = 1.0e-3;

const IN_FIRE: i32 = 21;
const ON_FIRE: i32 = 31;

#[derive(Deserialize)]
struct Scene {
    start: Start,
    blocks: Vec<(i32, i32, i32, i32, i32, i32, String)>,
    /// From the feet up.
    #[serde(default)]
    worn: BTreeMap<String, String>,
    ticks: Vec<Tick>,
}

#[derive(Deserialize)]
struct Start {
    health: f32,
    food: i32,
    saturation: f32,
    exhaustion: f32,
    food_timer: i64,
    fire: i32,
    air: i32,
    fall: f64,
    ground: bool,
    at: [f64; 3],
    #[serde(default)]
    sneaks: bool,
    #[serde(default)]
    sprints: bool,
}

/// What happened in one tick of the server, and how the player was after it.
#[derive(Deserialize)]
struct Tick {
    #[serde(default)]
    set: Vec<(i32, i32, i32, String)>,
    #[serde(default)]
    got: Vec<String>,
    /// What `/damage` took in the scene.
    wound: Option<f32>,
    #[serde(default)]
    hurt: Vec<i32>,
    #[serde(default)]
    died: Option<Value>,
    state: State5,
}

/// Health, exhaustion, fire, air and fall distance.
type State5 = (f32, f32, i32, i32, f64);

/// The same, as our server did it.
struct Ours {
    hurt: Vec<i32>,
    died: Option<String>,
    state: State5,
}

/// A scene on our server, and how the world is after it.
struct Played {
    ticks: Vec<Ours>,
    server: Server,
}

fn scenes(json: &str) -> BTreeMap<String, Scene> {
    serde_json::from_str(json).unwrap()
}

fn bytes(hex: &str) -> impl Iterator<Item = u8> + '_ {
    let byte = |two: &[u8]| u8::from_str_radix(std::str::from_utf8(two).unwrap(), 16).unwrap();
    hex.as_bytes().chunks(2).map(byte)
}

fn payload(packet: &str) -> Vec<u8> {
    let (name, wire) = packet.split_once(':').unwrap();
    let id = match name {
        "move_player_pos" => play_sb::MovePlayerPos::ID,
        "move_player_pos_rot" => play_sb::MovePlayerPosRot::ID,
        "move_player_rot" => play_sb::MovePlayerRot::ID,
        "move_player_status_only" => play_sb::MovePlayerStatusOnly::ID,
        "player_command" => PlayerCommand::ID,
        "player_input" => play_sb::PlayerInput::ID,
        _ => panic!("{name}"),
    };
    let mut payload = vec![u8::try_from(id).unwrap()];
    payload.extend(bytes(wire));
    payload
}

/// A registry with the states the scenes name, and where they are in it.
fn registry(scenes: &[&Scene]) -> (BlockRegistry, BTreeMap<String, u32>) {
    let states: BTreeSet<&str> = scenes
        .iter()
        .flat_map(|scene| {
            let set = scene.ticks.iter().flat_map(|tick| &tick.set);
            let set = set.map(|block| block.3.as_str());
            scene.blocks.iter().map(|block| block.6.as_str()).chain(set)
        })
        .collect();
    let mut report = json!({
        "minecraft:air": {"states": [{"id": 0, "default": true}]},
        "minecraft:grass_block": {"states": [{"id": 9, "default": true}]},
        "minecraft:dirt": {"states": [{"id": 10, "default": true}]},
        "minecraft:bedrock": {"states": [{"id": 85, "default": true}]},
    });
    let mut ids = BTreeMap::from([
        ("minecraft:air".to_string(), 0),
        ("minecraft:grass_block".to_string(), 9),
    ]);
    for (id, state) in (200..).zip(states) {
        if ids.contains_key(state) {
            continue;
        }
        ids.insert(state.to_string(), id);
        let (name, properties) = state.split_once('[').unwrap_or((state, ""));
        let pairs = properties.trim_end_matches(']').split(',');
        let properties: BTreeMap<&str, &str> =
            pairs.filter_map(|pair| pair.split_once('=')).collect();
        let block = &mut report[name];
        if block.is_null() {
            *block = json!({"states": []});
        }
        let known = block["states"].as_array_mut().unwrap();
        let first = known.is_empty();
        known.push(json!({"id": id, "default": first, "properties": properties}));
    }
    let report = serde_json::to_vec(&report).unwrap();
    (BlockRegistry::from_blocks_report(&report).unwrap(), ids)
}

fn items() -> ItemRegistry {
    let piece = |slot: &str| {
        json!({"components": {
            "minecraft:max_stack_size": 1,
            "minecraft:max_damage": 165,
            "minecraft:equippable": {"slot": slot},
        }})
    };
    let report = json!({
        "minecraft:air": {},
        "minecraft:stone": {"components": {"minecraft:max_stack_size": 64}},
        "minecraft:iron_boots": piece("feet"),
        "minecraft:iron_leggings": piece("legs"),
        "minecraft:iron_chestplate": piece("chest"),
        "minecraft:iron_helmet": piece("head"),
    });
    ItemRegistry::from_items_report(&serde_json::to_vec(&report).unwrap()).unwrap()
}

/// The key of a death message.
fn message_key(message: &Nbt) -> String {
    let Nbt::Compound(fields) = message else {
        panic!("{message:?}");
    };
    let key = fields.iter().find(|(name, _)| name == "translate");
    let Some((_, Nbt::String(key))) = key else {
        panic!("{message:?}");
    };
    key.clone()
}

impl Scene {
    /// Lets our server play the scene.
    fn play(&self) -> Played {
        self.play_with(|_| {})
    }

    fn play_with(&self, prepare: impl FnOnce(&mut Session)) -> Played {
        let (blocks, ids) = registry(&[self]);
        let mut server = Server::new(ServerConfig {
            blocks: Arc::new(blocks),
            items: Arc::new(items()),
            ..config()
        });
        server.state.time_of_day = NOON;
        for &(x0, y0, z0, x1, y1, z1, ref state) in &self.blocks {
            for (x, y, z) in (x0..=x1)
                .flat_map(|x| (y0..=y1).flat_map(move |y| (z0..=z1).map(move |z| (x, y, z))))
            {
                assert!(server.state.world.set_block(x, y, z, ids[state]));
            }
        }
        let start = &self.start;
        let state = &mut server.state;
        let session = &mut state.peers.get_mut(&OWNER).unwrap().session;
        session.hold_recorded(start.sneaks, start.sprints);
        session.start_recorded(start.at, start.ground, |vitals| {
            vitals.health = start.health;
            vitals.food = start.food;
            vitals.saturation = start.saturation;
            vitals.exhaustion = start.exhaustion;
            vitals.food_timer = start.food_timer;
            vitals.fire = start.fire;
            vitals.air = start.air;
            vitals.fall_distance = start.fall;
        });
        for (piece, item) in &self.worn {
            session.wear_recorded(piece.parse().unwrap(), item);
        }
        // The pose follows one tick later, and the player has stood there for a while.
        session.tick_body(&mut state.world, &state.physics);
        prepare(session);
        server.owner.try_iter().for_each(drop);
        let mut ours: Vec<Ours> = Vec::new();
        for tick in &self.ticks {
            for &(x, y, z, ref state) in &tick.set {
                assert!(server.state.world.set_block(x, y, z, ids[state]));
            }
            if let Some(wound) = tick.wound {
                let session = &mut server.state.peers.get_mut(&OWNER).unwrap().session;
                session.wound_recorded(wound);
            }
            for packet in &tick.got {
                server.give(OWNER, payload(packet));
            }
            server.state.tick();
            let said: Vec<Vec<u8>> = server.owner.try_iter().collect();
            let hurt = said.iter().filter_map(|p| DamageEvent::decode(p).ok());
            let mut died = said.iter().filter_map(|p| PlayerCombatKill::decode(p).ok());
            let session = &mut server.state.peers.get_mut(&OWNER).unwrap().session;
            let now = session.recorded_vitals();
            ours.push(Ours {
                hurt: hurt.map(|hurt| hurt.source_type_id).collect(),
                died: died.next().map(|kill| message_key(&kill.message)),
                state: (
                    now.health,
                    now.exhaustion,
                    now.fire,
                    now.air,
                    now.fall_distance,
                ),
            });
        }
        Played {
            ticks: ours,
            server,
        }
    }

    /// Every hit as (tick, damage type).
    fn hits(&self) -> Vec<(usize, i32)> {
        listed(self.ticks.iter().map(|tick| &tick.hurt))
    }

    fn death(&self) -> Option<&str> {
        let said = self.ticks.iter().find_map(|tick| tick.died.as_ref())?;
        said[0].as_str()
    }

    /// What differs: another hit, another tick, another amount, another death.
    fn differences(&self, played: &Played) -> Option<String> {
        let ours = &played.ticks;
        let (want, got) = (self.hits(), listed(ours.iter().map(|tick| &tick.hurt)));
        let same = want.len() == got.len()
            && want
                .iter()
                .zip(&got)
                .all(|(a, b)| a.1 == b.1 && a.0.abs_diff(b.0) <= JITTER);
        if !same {
            return Some(format!("hits {got:?}, the real server {want:?}"));
        }
        for (a, b) in want.iter().zip(&got) {
            let (want, got) = (self.ticks[a.0].state.0, ours[b.0].state.0);
            if f64::from((want - got).abs()) > CLOSE {
                return Some(format!(
                    "tick {}: health {got}, the real server {want}",
                    a.0
                ));
            }
        }
        let last = ours.iter().find_map(|tick| tick.died.as_deref());
        (last != self.death())
            .then(|| format!("death {last:?}, the real server {:?}", self.death()))
    }
}

fn listed<'a>(ticks: impl Iterator<Item = &'a Vec<i32>>) -> Vec<(usize, i32)> {
    let each = ticks.enumerate();
    each.flat_map(|(at, hurt)| hurt.iter().map(move |kind| (at, *kind)))
        .collect()
}

/// Plays all scenes and names every one that goes another way than in the real game.
fn all_like_the_real_server(scenes: &BTreeMap<String, Scene>) {
    nothing_else(scenes, |scene| scene.differences(&scene.play()));
}

fn nothing_else(scenes: &BTreeMap<String, Scene>, differs: impl Fn(&Scene) -> Option<String>) {
    assert!(!scenes.is_empty());
    let wrong: Vec<String> = scenes
        .iter()
        .filter_map(|(name, scene)| Some(format!("{name}: {}", differs(scene)?)))
        .collect();
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

#[test]
fn fire_hurts_and_burns_on_like_on_the_real_server() {
    let scenes = scenes(include_str!(
        "../../../../mako-difftest/traces/1.21.11-hazards/known.json"
    ));
    all_like_the_real_server(&scenes);
    let scene = &scenes["fire_stand"];
    let kinds: BTreeSet<i32> = scene.hits().iter().map(|hit| hit.1).collect();
    assert_eq!(kinds, BTreeSet::from([IN_FIRE, ON_FIRE]));
    // The scene really ran: its fire came and went.
    let mut played = scene.play();
    assert_eq!(played.server.state.world.block(0, 4, 0), Some(0));
    assert_eq!(played.ticks.len(), scene.ticks.len());
}
