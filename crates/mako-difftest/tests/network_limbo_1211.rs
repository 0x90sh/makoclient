//! The player on servers that do unusual things to it: no chunks, teleports in the void, speeds
//! of 0, rides on dropped items, Teleport Entity for the player itself, respawns without a
//! position. Recorded with the real client against `tools/net-fixture-server.py` (Oracle traces
//! runs 52113181929, 52113185383, 52114080323, 52115459359, 52133057656, 52133703124 and 52134355769, scenes in
//! `scenarios/1.21.11-network`).
//!
//! Each packet of the recorded server is given to our player where the recording has it, one tick
//! runs per recorded Client Tick End, and everything our player sends has to be what the real
//! client sent, bytes and order included.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod network_fixture;

use std::collections::HashSet;
use std::time::Instant;

use mako_client_v774::v774_loading::{LoadingBackdrop, LoadingScreen};
use mako_client_v774::v774_player::{KEEP_METADATA, LocalPlayer, Outgoing};
use mako_client_v774::v774_world_change::opens_new_world;
use mako_physics_v774::{Aabb, BlockPhysics, CollisionWorld, Input, InteractionPacket, MovePacket};
use mako_protocol::packet::Packet;
use mako_protocol::v774::PlayEvent;
use mako_protocol::v774::entities::clientbound::{
    RemoveEntities, SetPassengers, SpawnEntity, SyncEntityPosition, TeleportEntity, UpdateMobEffect,
};
use mako_protocol::v774::metadata::clientbound::SetEntityData;
use mako_protocol::v774::play::clientbound::{
    Login, PlayerAbilities, Respawn, SetExperience, SetHealth, SyncPosition,
};
use mako_world_v774::{Column, Dimension, ItemRegistry, ReportNames, Section, World};
use network_fixture::{connections, hex, json, unhex};
use serde_json::Value;

const OWN_ID: i32 = 1;
const ITEM: usize = 71;
const ARMOR_STAND: usize = 5;

/// The fixture's chunks: empty, or with stone in the lowest four layers above height 0.
#[derive(Default)]
struct Chunks {
    sent: HashSet<(i32, i32)>,
    floor: HashSet<(i32, i32)>,
}

impl CollisionWorld for Chunks {
    fn block_physics(&self, x: i32, y: i32, z: i32) -> BlockPhysics {
        if (0..4).contains(&y) && self.floor.contains(&(x >> 4, z >> 4)) {
            BlockPhysics::SOLID
        } else {
            BlockPhysics::AIR
        }
    }

    fn block_boxes(&self, x: i32, y: i32, z: i32, out: &mut Vec<Aabb>) {
        if self.block_physics(x, y, z) == BlockPhysics::SOLID {
            let (x, y, z) = (f64::from(x), f64::from(y), f64::from(z));
            out.push(Aabb::new(x, y, z, x + 1.0, y + 1.0, z + 1.0));
        }
    }

    fn is_loaded(&self, chunk_x: i32, chunk_z: i32) -> bool {
        self.sent.contains(&(chunk_x, chunk_z))
    }
}

fn empty_column() -> Column {
    let sections = Dimension::OVERWORLD.height as usize / 16;
    Column {
        sections: vec![Section::from_states(&[mako_world_v774::AIR; 4096]); sections],
        biomes: Vec::new(),
        sky_light: Vec::new(),
        block_light: Vec::new(),
        block_entities: Default::default(),
    }
}

struct Client {
    local: LocalPlayer,
    world: World,
    chunks: Chunks,
    dimension: Option<String>,
    out: Vec<Outgoing>,
}

/// The Respawn the fixture server makes of an event; sent together with chunks it is too long for
/// the log.
fn respawn_wire(event: &Value) -> Vec<u8> {
    let mut wire = vec![0, 19];
    wire.extend(b"minecraft:overworld");
    wire.extend([0; 8]);
    wire.extend([0, 255, 0, 0, 0, 0, 63]);
    wire.push(event["keep"].as_u64().unwrap_or(0) as u8);
    if event["frames"].is_string() {
        assert_eq!(packets(event, 0x50), [wire.clone()]);
    }
    wire
}

/// The bodies of the recorded packets with this id.
fn packets(event: &Value, wanted: u8) -> Vec<Vec<u8>> {
    let mut rest = unhex(event["frames"].as_str().unwrap());
    let mut found = Vec::new();
    while !rest.is_empty() {
        let digits = 1 + rest.iter().position(|byte| byte & 0x80 == 0).unwrap();
        let length = rest[..digits]
            .iter()
            .rev()
            .fold(0, |sum, byte| sum << 7 | usize::from(byte & 0x7f));
        let packet: Vec<u8> = rest.drain(..digits + length).skip(digits).collect();
        if packet[0] == wanted {
            found.push(packet[1..].to_vec());
        }
    }
    found
}

fn triple(value: &Value) -> [f64; 3] {
    let Some(values) = value.as_array() else {
        return [0.0; 3];
    };
    [0, 1, 2].map(|i| values[i].as_f64().unwrap())
}

fn look(value: &Value) -> [f32; 2] {
    let Some(values) = value.as_array() else {
        return [0.0; 2];
    };
    [0, 1].map(|i| values[i].as_f64().unwrap() as f32)
}

fn int(value: &Value) -> i32 {
    i32::try_from(value.as_i64().unwrap()).unwrap()
}

fn ints(value: &Value) -> Vec<i32> {
    value.as_array().unwrap().iter().map(int).collect()
}

impl Client {
    fn new() -> Self {
        let mut local = LocalPlayer::new();
        let mut names = vec![String::new(); 160];
        names[ITEM] = "minecraft:item".into();
        names[ARMOR_STAND] = "minecraft:armor_stand".into();
        names[85] = "minecraft:minecart".into();
        names[89] = "minecraft:oak_boat".into();
        names[100] = "minecraft:pig".into();
        local.set_entity_names(names);
        let report =
            br#"{"minecraft:mob_effect":{"entries":{"minecraft:speed":{"protocol_id":0}}}}"#;
        let effects = ReportNames::from_registries_report(report, &["minecraft:mob_effect"]);
        let effects = effects.unwrap().remove(0);
        local.set_report_data(&ItemRegistry::empty(), ReportNames::default(), effects);
        Self {
            local,
            world: World::new(Dimension::OVERWORLD),
            chunks: Chunks::default(),
            dimension: None,
            out: Vec::new(),
        }
    }

    /// Empties the world when our client does.
    fn change_world(&mut self, event: &PlayEvent) {
        if opens_new_world(&mut self.dimension, event) {
            self.chunks = Chunks::default();
            self.world.reset(Dimension::OVERWORLD);
            self.local.world_emptied();
        }
    }

    fn join(&mut self, event: &Value) {
        let login = Login::decode_body(&mut packets(event, 0x30)[0].as_slice()).unwrap();
        self.local
            .log_in(login.entity_id, login.spawn.game_mode, login.hardcore);
        self.change_world(&PlayEvent::Joined(Box::new(login)));
        self.local.begin_loading();
    }

    fn take(&mut self, event: PlayEvent) {
        if self.local.apply_event(&event, &mut self.out) {
            return;
        }
        let entities = &mut self.world.entities;
        match event {
            PlayEvent::SpawnEntity(p) => entities.spawn(&p),
            PlayEvent::SetEntityData(p) => {
                entities.apply_metadata(&p);
            }
            PlayEvent::TeleportEntity(p) => {
                entities.teleport(&p);
            }
            PlayEvent::SyncEntityPosition(p) => {
                entities.sync_position(&p);
            }
            PlayEvent::Passengers(p) => {
                self.local.passengers_changed(p.entity_id, &p.passengers);
                entities.set_passengers(&p);
            }
            PlayEvent::RemoveEntities(p) => {
                self.local.entities_removed(&p.entity_ids);
                entities.remove(&p);
            }
            _ => {}
        }
    }

    fn respawn(&mut self, wire: &[u8]) {
        let respawn = Respawn::decode_body(&mut &wire[..]).unwrap();
        let kept = respawn.copy_metadata;
        let mode = respawn.spawn.game_mode;
        self.change_world(&PlayEvent::Respawn(Box::new(respawn)));
        self.local.respawn(OWN_ID, mode, false, kept);
        if kept & KEEP_METADATA == 0 {
            self.local.rise_from_blocks(&self.chunks, 320);
        }
        self.local.begin_loading();
    }

    fn teleport(&mut self, id: i32, position: [f64; 3], event: &Value) {
        let [yaw, pitch] = look(&event["look"]);
        self.take(PlayEvent::Position(SyncPosition {
            teleport_id: id,
            position,
            motion: triple(&event["motion"]),
            yaw,
            pitch,
            relative: event["relative"].as_u64().unwrap_or(0) as u32,
        }));
    }

    fn server(&mut self, event: &Value) {
        match event["kind"].as_str().unwrap() {
            "many" => {
                for inner in event["events"].as_array().unwrap() {
                    self.server(inner);
                }
            }
            "chunk" => {
                for at in event["chunks"].as_array().unwrap() {
                    let at = ints(at);
                    self.chunks.sent.insert((at[0], at[1]));
                    self.world.insert_column(at[0], at[1], empty_column());
                    if event["floor"] == true {
                        self.chunks.floor.insert((at[0], at[1]));
                        self.world.set_block(at[0] * 16, 3, at[1] * 16, 1);
                    }
                }
            }
            "one_chunk" => {
                assert_eq!(event["floor"], true);
                let at = (int(&event["x"]), int(&event["z"]));
                self.chunks.sent.insert(at);
                self.chunks.floor.insert(at);
            }
            "teleport" => self.teleport(int(&event["id"]), triple(&event["pos"]), event),
            "ping" => self.take(PlayEvent::Ping(int(&event["id"]))),
            "abilities" => self.take(PlayEvent::Abilities(PlayerAbilities {
                flags: int(&event["flags"]) as i8,
                flying_speed: event["fly"].as_f64().unwrap() as f32,
                walking_speed: event["walk"].as_f64().unwrap() as f32,
            })),
            "teleport_entity" => {
                let [yaw, pitch] = look(&event["look"]);
                self.take(PlayEvent::TeleportEntity(TeleportEntity {
                    entity_id: int(&event["id"]),
                    position: triple(&event["pos"]),
                    motion: triple(&event["motion"]),
                    yaw,
                    pitch,
                    relative: event["relative"].as_u64().unwrap_or(0) as u32,
                    on_ground: event["ground"] == true,
                }));
            }
            "sync_entity" => {
                let [yaw, pitch] = look(&event["look"]);
                self.take(PlayEvent::SyncEntityPosition(SyncEntityPosition {
                    entity_id: int(&event["id"]),
                    position: triple(&event["pos"]),
                    motion: triple(&event["motion"]),
                    yaw,
                    pitch,
                    on_ground: event["ground"] == true,
                }));
            }
            "spawn" => {
                let mut wire = vec![int(&event["id"]) as u8];
                wire.extend([0; 16]);
                wire.push(int(&event["type"]) as u8);
                for at in triple(&event["pos"]) {
                    wire.extend(at.to_be_bytes());
                }
                wire.extend([0; 5]);
                let spawn = SpawnEntity::decode_body(&mut wire.as_slice()).unwrap();
                self.take(PlayEvent::SpawnEntity(Box::new(spawn)));
            }
            "passengers" => self.take(PlayEvent::Passengers(SetPassengers {
                entity_id: int(&event["vehicle"]),
                passengers: ints(&event["riders"]),
            })),
            "remove" => self.take(PlayEvent::RemoveEntities(RemoveEntities {
                entity_ids: ints(&event["ids"]),
            })),
            "respawn" => {
                self.respawn(&respawn_wire(event));
                if event["no_position"] != true {
                    let y = event["y"].as_f64().unwrap_or(4.0);
                    self.teleport(1, [0.5, y, 0.5], &Value::Null);
                }
            }
            "join" => self.join(event),
            "raw" => match (
                event["id"].as_i64().unwrap(),
                event["hex"].as_str().unwrap(),
            ) {
                (0x50, wire) => self.respawn(&unhex(wire)),
                (0x61, wire) => {
                    let data = SetEntityData::decode_body(&mut unhex(wire).as_slice()).unwrap();
                    self.take(PlayEvent::SetEntityData(data));
                }
                (0x65, wire) => self.take(PlayEvent::Experience(
                    SetExperience::decode_body(&mut unhex(wire).as_slice()).unwrap(),
                )),
                (0x66, wire) => self.take(PlayEvent::Health(
                    SetHealth::decode_body(&mut unhex(wire).as_slice()).unwrap(),
                )),
                (0x67, wire) => self.take(PlayEvent::HeldSlot(match unhex(wire)[..] {
                    [one] => i32::from(one),
                    _ => -1,
                })),
                (0x82, wire) => self.take(PlayEvent::MobEffect(
                    UpdateMobEffect::decode_body(&mut unhex(wire).as_slice()).unwrap(),
                )),
                // The spawn point, and what is not the player's: the lists, the weather, the text.
                (0x5f, _) => {}
                (0x09 | 0x26 | 0x2a | 0x44 | 0x55 | 0x60 | 0x68 | 0x6a | 0x6c, _) => {}
                (0x6f..=0x71 | 0x77 | 0x78 | 0x7d, _) => {}
                (id, _) => panic!("raw packet {id:#x}"),
            },
            // The camera goes to nobody and back to the player: the player goes on as before.
            "camera" => {}
            "wait_event" | "chunk_centre" | "keep_alive" | "disconnect" | "player_chat" => {}
            // The player's own entity is not among the others: nothing moves.
            "move_entity" | "rotate_entity" => assert_eq!(int(&event["id"]), OWN_ID),
            other => panic!("event {other}"),
        }
    }

    fn tick(&mut self) {
        self.local.gather_pushers(&self.world, "MakoOracle");
        self.local
            .advance(0.05, Input::default(), &self.chunks, &mut self.out);
    }
}

fn wire(packet: &Outgoing) -> (i64, String) {
    fn body<P: Packet>(packet: &P) -> (i64, String) {
        let mut out = Vec::new();
        packet.encode_body(&mut out).unwrap();
        (i64::from(P::ID), hex(&out))
    }
    match packet {
        Outgoing::ConfirmTeleport(p) => body(p),
        Outgoing::Move(MovePacket::Pos(p)) => body(p),
        Outgoing::Move(MovePacket::PosRot(p)) => body(p),
        Outgoing::Move(MovePacket::Rot(p)) => body(p),
        Outgoing::Move(MovePacket::StatusOnly(p)) => body(p),
        Outgoing::TickEnd(p) => body(p),
        Outgoing::PlayerLoaded(p) => body(p),
        Outgoing::Pong(p) => body(p),
        Outgoing::Abilities(p) => body(p),
        Outgoing::Input(p) => body(p),
        Outgoing::Interact(InteractionPacket::HeldSlot(p)) => body(p),
        other => panic!("our player sent {other:?}"),
    }
}

const TICK_END: i64 = 0x0c;
const PLAYER_LOADED: i64 = 0x2b;
/// Not the player's: the count of seen chat messages (`network_chat_1211` checks it), chunk
/// batches, client information, keep alives, and the pongs, which the log has a tick early or late
/// (their order is checked in `tick_packet_order_matches_vanilla_1_21_11`).
const NOT_THE_PLAYERS: [i64; 5] = [0x05, 0x0a, 0x0d, 0x1b, PONG];
const PONG: i64 = 0x2c;

/// A tick in which our player did something else than the real one, and the server packets that
/// were given to it in this tick and the one before (a changed motion shows one tick later).
struct Mismatch {
    message: String,
    given: Vec<usize>,
}

/// Where the real player was before each tick of its world, as bits.
struct Track(Vec<[u64; 3]>);

impl Track {
    /// Compares where the player was before tick `next`, which is where the tick before left it.
    fn check(&self, next: usize, place: [f64; 3]) -> Option<String> {
        let real = self.0.get(next)?;
        (*real != place.map(f64::to_bits)).then(|| {
            let real = real.map(f64::from_bits);
            format!("is at {place:?}, the real client at {real:?}")
        })
    }
}

/// Replays a scene; `late` are the server packets (by their place in the log) that the real
/// client took one tick later than the log has them.
fn replay(
    events: &[Value],
    late: &HashSet<usize>,
    track: Option<&Track>,
) -> Result<(usize, LocalPlayer), Mismatch> {
    let mut client = Client::new();
    let mut expected: Vec<(i64, String)> = Vec::new();
    let mut given = Vec::new();
    let mut before = Vec::new();
    let mut waiting: Vec<&Value> = Vec::new();
    let mut left_at = None;
    let mut ticks = 0;
    for (place, event) in events.iter().enumerate() {
        if event["dir"] == "out" {
            if event["kind"] == "disconnect" {
                break;
            }
            if late.contains(&place) {
                waiting.push(event);
            } else {
                given.push(place);
                client.server(event);
                // Entity Position Sync moves the rider before the next tick already.
                if event["kind"] == "sync_entity" {
                    left_at = None;
                }
            }
            continue;
        }
        let id = event["id"].as_i64().unwrap();
        if NOT_THE_PLAYERS.contains(&id) {
            continue;
        }
        expected.push((id, event["hex"].as_str().unwrap().into()));
        if id == PLAYER_LOADED {
            client.local.finish_loading(&mut client.out);
        }
        if id == TICK_END {
            let strays = track
                .zip(left_at)
                .and_then(|(track, place)| track.check(ticks, place));
            client.tick();
            left_at = Some(client.local.position());
            let sent: Vec<_> = client
                .out
                .drain(..)
                .map(|p| wire(&p))
                .filter(|(id, _)| *id != PONG)
                .collect();
            let message = strays.or_else(|| {
                (sent != expected).then(|| format!("sent {sent:?}, the real client {expected:?}"))
            });
            if let Some(message) = message {
                return Err(Mismatch {
                    message: format!("tick {ticks}: {message}"),
                    given: before.into_iter().chain(given).collect(),
                });
            }
            expected.clear();
            before = std::mem::take(&mut given);
            ticks += 1;
            for event in waiting.drain(..) {
                client.server(event);
            }
        }
    }
    Ok((ticks, client.local))
}

/// How long before the end of a tick, in the server's log, a packet may still have missed it.
const MISSED_BY_MS: u64 = 50;

/// How long after the packet at `place` the next tick ended.
fn ahead_of_tick(events: &[Value], place: usize) -> u64 {
    let ends = events[place..]
        .iter()
        .find(|e| e["id"] == TICK_END && e["dir"] == "in");
    let at = |event: &Value| event["ms"].as_u64().unwrap();
    ends.map_or(u64::MAX, |end| at(end).saturating_sub(at(&events[place])))
}

/// The scenes in which server packets missed their tick, and how many. In all others none may.
const MISSED: [(&str, usize); 13] = [
    ("held_slot", 1),
    ("falling_no_event", 1),
    ("late_chunk_no_ping", 1),
    ("own_teleport_far", 1),
    ("own_teleport_threshold", 1),
    ("rejoin_same_world", 1),
    ("ride_in_limbo", 2),
    ("ride_item", 1),
    ("ride_item_moved", 1),
    ("slide_speeds", 1),
    ("slide_threshold", 1),
    ("speeds", 1),
    ("void_teleports", 1),
];

/// Our player has to do what the real one did. The log is written on the server's side, so a
/// packet sent just before the end of a tick may have reached the real client after it. Only such
/// a packet may move, by one tick, and only as many as [`MISSED`] says.
fn matches(scenario: &str, events: &[Value], track: Option<&Track>) -> LocalPlayer {
    let most = MISSED
        .iter()
        .find(|(name, _)| *name == scenario)
        .map_or(0, |(_, most)| *most);
    let mut late = HashSet::new();
    loop {
        match replay(events, &late, track) {
            Ok((ticks, player)) => {
                assert!(ticks > 30, "{scenario} has only {ticks} ticks");
                assert_eq!(late.len(), most, "{scenario}: packets that missed a tick");
                return player;
            }
            Err(mismatch) => {
                let last = mismatch
                    .given
                    .into_iter()
                    .rfind(|at| !late.contains(at) && ahead_of_tick(events, *at) <= MISSED_BY_MS);
                match last {
                    Some(last) if late.len() < most => late.insert(last),
                    _ => panic!("{scenario}, {}, late {late:?}", mismatch.message),
                };
            }
        }
    }
}

/// The play state of a recorded scene. The fixture server sleeps 0.1 s before it sends a second
/// Join Game and reads only afterwards what the client sent meanwhile: those packets have the
/// time of the join in the log and belong before it.
fn scene(file: &str, scenario: &str) -> Vec<Value> {
    let recorded = connections(file, scenario).remove(0);
    let mut events = recorded["events"].as_array().unwrap().clone();
    let start = events
        .iter()
        .position(|e| e["kind"] == "join")
        .unwrap_or_else(|| panic!("{scenario} never joined"));
    events.drain(..start);
    if let Some(again) = events.iter().skip(1).position(|e| e["kind"] == "join") {
        let rest = events.split_off(again + 1);
        let (early, rest): (Vec<_>, Vec<_>) = rest
            .into_iter()
            .partition(|e| e["dir"] == "in" && e["ms"] == 0);
        events.extend(early);
        events.extend(rest);
    }
    events
}

fn check(file: &str, scenario: &str) -> LocalPlayer {
    matches(scenario, &scene(file, scenario), None)
}

/// The same with the place of the player at every tick, which its packets do not tell while it
/// rides (`tracks.json`: what the recorder wrote down in the client itself).
fn check_places(file: &str, scenario: &str) {
    let tracks = json("traces/1.21.11-network/tracks.json");
    let places = tracks[scenario].as_array().unwrap().iter().map(|place| {
        [0, 1, 2].map(|i| u64::from_str_radix(place[i].as_str().unwrap(), 16).unwrap())
    });
    let track = Track(places.collect());
    matches(scenario, &scene(file, scenario), Some(&track));
}

#[test]
fn the_void_is_air_and_teleports_in_it_are_answered() {
    check("limbo", "void_teleports");
    check("limbo", "no_event_teleports");
    check("limbo", "falling");
    check("limbo", "falling_no_event");
    check("limbo", "teleport_flags");
    check("limbo-last", "into_missing_chunk");
}

/// A chunk comes under a falling player: with the next ping at once, 400 ms later or never. The real
/// client falls on in all three as if nothing had happened, so there is no wait for that ping.
#[test]
fn a_new_chunk_does_not_hold_a_falling_player() {
    check("state", "late_chunk_ping");
    check("state", "late_chunk_late_ping");
    check("state", "late_chunk_no_ping");
}

#[test]
fn a_server_can_make_a_player_fly_who_may_not() {
    check("limbo", "speeds");
    check("limbo-more", "fly_without_permission");
}

#[test]
fn riders_of_armor_stands_and_dropped_items_say_where_the_seat_is() {
    check("limbo", "ride_before_spawn");
    check("limbo", "ride_in_limbo");
    check("limbo-more", "ride_item");
    check("limbo-more", "ride_item_still");
    check("limbo-last", "ride_item_moved");
}

#[test]
fn a_dropped_item_bounces_rests_and_slides_under_its_rider_like_the_real_one() {
    check_places("limbo-last", "ride_item_floor");
    check_places("limbo-last", "ride_item_moved");
    check_places("limbo-again", "ride_item_slide");
    for scenario in [
        "bounce_speeds",
        "bounce_id_50",
        "bounce_id_51",
        "bounce_id_52",
        "bounce_id_53",
        "bounce_id_50_later",
        "slide_speeds",
    ] {
        check_places("bounce", scenario);
    }
    check_places("limits", "slide_threshold");
}

#[test]
fn a_join_or_another_dimension_empties_the_world() {
    check("limbo-again", "respawn_other_name_and_back");
    check("limbo-again", "rejoin_same_world");
}

/// Join Game a second time, without a configuration between: the numbers are the ones the recorder
/// read in the real client 45 ticks later (`state-1` of run 52133057656).
#[test]
fn a_second_join_keeps_what_the_real_one_keeps() {
    let player = check("state", "state_rejoin");
    assert_eq!(player.selected_slot(), 4);
    let vitals = player.vitals();
    assert_eq!((vitals.health, vitals.food), (20.0, 10));
    assert_eq!(player.xp_level(), 12);
    assert_eq!(player.status_effects().count(), 1);
    for scenario in ["chat_rejoin", "seen_rejoin", "rejoin_chunks"] {
        check("state", scenario);
    }
}

#[test]
fn a_camera_on_nobody_and_a_spectator_in_the_void_change_nothing() {
    check("limbo", "camera_nobody");
    check("limbo", "spectator_void");
}

#[test]
fn only_teleport_entity_moves_the_player_by_its_own_id() {
    check("limbo", "own_entity");
    for scenario in [
        "own_teleport_then_player",
        "own_teleport_twice",
        "own_teleport_motion",
        "own_teleport_far",
        "own_teleport_loading",
        "own_teleport_riding",
        "own_teleport_small",
        "remove_self",
    ] {
        check("limbo-more", scenario);
    }
    check("limbo-again", "own_teleport_threshold");
    check("limbo-again", "own_teleport_fall");
}

#[test]
fn a_respawn_in_the_same_dimension_keeps_its_chunks_and_entities() {
    check("limbo", "respawn_no_chunks");
    check("limbo-again", "respawn_same_keeps_entities");
    check("limbo-last", "respawn_other_name");
    check("limbo-again", "respawn_same_no_teleport_far");
}

#[test]
fn a_player_without_a_position_starts_like_the_real_one() {
    check("limbo", "respawn_late_teleport");
    check("limbo", "respawn_no_event");
    check("limbo", "join_late_position");
    check("limbo", "join_never_positioned");
    for scenario in [
        "join_spawn_position",
        "join_spawn_position_late",
        "respawn_spawn_position",
        "respawn_spawn_position_floor",
        "respawn_spawn_position_after",
        "respawn_keep_no_position",
        "respawn_chunks_later",
    ] {
        check("limbo-more", scenario);
    }
    check("limbo-last", "respawn_keep_1");
    check("limbo-last", "respawn_keep_2");
}

/// An anti-bot lets a player fall before any chunk is there and compares every step. Recorded by
/// Oracle traces run 52752299380.
#[test]
fn the_checks_of_an_anti_bot_are_passed_like_the_real_client_does() {
    for scenario in [
        "fall_from_above_the_world",
        "fall_no_chunks",
        "fall_chunks_late",
        "fall_own_chunk_only",
        "fall_after_teleport_out_of_chunks",
        "own_data_falling",
        "boat_in_the_void",
        "held_slot",
        "odd_ids",
    ] {
        check("checks", scenario);
    }
}

/// Before which tick our loading screen closes, and before which one the real client's does.
fn loaded_at(file: &str, scenario: &str) -> (usize, usize) {
    let recorded = connections(file, scenario).remove(0);
    let mut client = Client::new();
    let mut screen = LoadingScreen::default();
    let now = Instant::now();
    let (mut ticks, mut ours) = (0, None);
    for event in recorded["events"].as_array().unwrap() {
        if event["state"] != "play" {
            continue;
        }
        if event["dir"] == "out" {
            client.server(event);
            match event["kind"].as_str().unwrap() {
                "join" => screen.begin(now, LoadingBackdrop::Plain),
                "wait_event" => screen.chunks_coming(now),
                "teleport" => screen.place(&client.world, client.local.position()),
                _ => {}
            }
            continue;
        }
        let id = event["id"].as_i64().unwrap();
        if id == PLAYER_LOADED {
            return (ours.unwrap_or(usize::MAX), ticks);
        }
        if id == TICK_END {
            screen.follow(&client.world, client.local.position());
            if ours.is_none() && screen.terrain_in(&client.world, &client.local, |_, _| true) {
                ours = Some(ticks);
            }
            client.tick();
            client.out.clear();
            ticks += 1;
        }
    }
    panic!("{file} {scenario}: the real client never loaded");
}

/// The real client asks at every new place behind the loading screen what is loaded there, on foot
/// and in a vehicle. It goes on up to three ticks later than we could, because it builds the
/// section first. Recorded by Oracle traces runs 52763857269, 52781666669 and 52752299380.
#[test]
fn the_loading_screen_closes_when_the_real_clients_does() {
    for (file, scenario) in [
        ("boarding", "boat_on_the_floor_while_loading"),
        ("boarding", "boat_in_the_air_while_loading"),
        ("boarding", "minecart_in_the_air_while_loading"),
        ("boarding", "pig_in_the_air_while_loading"),
        ("boarding", "boat_without_a_chunk_while_loading"),
        ("boarding", "no_vehicle_while_loading"),
        ("placing", "teleport_into_air_while_loading"),
        ("placing", "teleport_on_the_floor_while_loading"),
        ("placing", "own_air_chunk_late"),
        ("placing", "moved_after_the_own_air_chunk"),
        ("placing", "boat_falls_after_its_chunk_came"),
        ("checks", "fall_own_chunk_only"),
        ("checks", "fall_chunks_late"),
    ] {
        let (ours, real) = loaded_at(file, scenario);
        assert!(
            (ours..=ours.saturating_add(3)).contains(&real),
            "{scenario}: ours before tick {ours}, the real client before tick {real}"
        );
    }
}
