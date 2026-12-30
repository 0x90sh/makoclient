//! Rides where no chunk is, as an anti-bot's limbo sends them, and rides that begin behind the
//! loading screen, against the real 1.21.11 client. Recorded by Oracle traces runs 52757502031 and
//! 52763857269 from `void.json` and `boarding.json` in `scenarios/1.21.11-network`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod network_fixture;

use std::collections::HashSet;

use mako_client_v774::v774_player::{LocalPlayer, Outgoing};
use mako_physics_v774::{Aabb, BlockPhysics, CollisionWorld, Input, MovePacket};
use mako_protocol::packet::Packet;
use mako_protocol::v774::entities::clientbound::{SetPassengers, SpawnEntity};
use mako_protocol::v774::play::clientbound::SyncPosition;
use mako_world_v774::{Dimension, World};
use network_fixture::{PLAY_TICK_END, connections, hex, packets, unhex};
use serde_json::Value;

const TICK: f32 = 0.05;
const FORGET_CHUNK: i64 = 0x25;
const PLAYER_LOADED: i64 = 0x2b;
const LOOK: i64 = 0x1f;
const MOVE_VEHICLE: i64 = 0x21;
/// Paddles, look, place of the vehicle, keys, the end of the loading, and the end of the tick.
const OF_A_RIDE: [i64; 6] = [0x22, LOOK, MOVE_VEHICLE, 0x2a, PLAYER_LOADED, PLAY_TICK_END];

/// Chunks of air.
#[derive(Default)]
struct Air(HashSet<(i32, i32)>);

impl CollisionWorld for Air {
    fn block_physics(&self, _: i32, _: i32, _: i32) -> BlockPhysics {
        BlockPhysics::AIR
    }

    fn block_boxes(&self, _: i32, _: i32, _: i32, _: &mut Vec<Aabb>) {}

    fn is_loaded(&self, chunk_x: i32, chunk_z: i32) -> bool {
        self.0.contains(&(chunk_x, chunk_z))
    }
}

impl Air {
    fn take(&mut self, event: &Value) {
        if event["kind"] == "chunk" {
            for at in event["chunks"].as_array().unwrap() {
                let at = [0, 1].map(|axis| at[axis].as_i64().unwrap() as i32);
                self.0.insert(at.into());
            }
        } else if event["kind"] == "raw" && event["id"] == FORGET_CHUNK {
            assert!(self.0.remove(&(0, 0)));
        }
    }
}

fn wire(packet: &Outgoing) -> (i64, String) {
    fn body<P: Packet>(packet: &P) -> (i64, String) {
        let mut out = Vec::new();
        packet.encode_body(&mut out).unwrap();
        (i64::from(P::ID), hex(&out))
    }
    match packet {
        Outgoing::SteerBoat(p) => body(p),
        Outgoing::Move(MovePacket::Rot(p)) => body(p),
        Outgoing::MoveVehicle(p) => body(p),
        Outgoing::Input(p) => body(p),
        Outgoing::PlayerLoaded(p) => body(p),
        Outgoing::TickEnd(p) => body(p),
        other => panic!("our player sent {other:?}"),
    }
}

/// Seats our player where the recording does and runs a tick for each of the real client's until
/// the vehicle is removed or lands (there are no blocks here). Gives the ticks and how many of
/// them sent more than their end.
fn ride(file: &str, scenario: &str, input: Input) -> (usize, usize) {
    let recorded = connections(file, scenario).remove(0);
    let mut world = World::new(Dimension::OVERWORLD);
    let mut chunks = Air::default();
    let mut local = LocalPlayer::new();
    let mut names = vec![String::new(); 160];
    names[85] = "minecraft:minecart".into();
    names[89] = "minecraft:oak_boat".into();
    names[100] = "minecraft:pig".into();
    local.set_entity_names(names);
    local.join(1, 0, false);
    if file == "boarding" {
        local.begin_loading();
    }
    let mut look = [0.0, 0.0];
    let (mut ticks, mut moved, mut real) = (0, 0, Vec::new());
    let mut out = Vec::new();
    for event in recorded["events"].as_array().unwrap() {
        if event["state"] != "play" {
            continue;
        }
        if event["dir"] == "out" {
            chunks.take(event);
            match event["kind"].as_str().unwrap() {
                "teleport" => local.apply_position(
                    &SyncPosition {
                        teleport_id: 1,
                        position: [0, 1, 2].map(|axis| event["pos"][axis].as_f64().unwrap()),
                        motion: [0.0; 3],
                        yaw: 0.0,
                        pitch: 0.0,
                        relative: 0,
                    },
                    &mut out,
                ),
                "many" => {
                    let sent = packets(&unhex(event["frames"].as_str().unwrap()));
                    let [(_, spawn), (_, seat)] = &sent[..] else {
                        panic!("{scenario}: not a vehicle and its rider");
                    };
                    let spawn = SpawnEntity::decode_body(&mut &spawn[..]).unwrap();
                    world.entities.spawn(&spawn);
                    let seat = SetPassengers::decode_body(&mut &seat[..]).unwrap();
                    world.entities.set_passengers(&seat);
                    out.clear();
                }
                "remove" => return (ticks, moved),
                _ => {}
            }
            continue;
        }
        let id = event["id"].as_i64().unwrap();
        if world.entities.is_empty() || !OF_A_RIDE.contains(&id) {
            continue;
        }
        let body = event["hex"].as_str().unwrap();
        if id == LOOK {
            let sent = unhex(body);
            let [yaw, pitch] =
                [0, 4].map(|at| f32::from_be_bytes(sent[at..at + 4].try_into().unwrap()));
            local.turn(yaw - look[0], pitch - look[1]);
            look = [yaw, pitch];
        }
        if id == MOVE_VEHICLE && body.ends_with("01") {
            return (ticks, moved);
        }
        if id == PLAYER_LOADED {
            local.finish_loading(&mut out);
        }
        real.push((id, body.to_owned()));
        if id == PLAY_TICK_END {
            local.gather_pushers(&world, "MakoOracle");
            local.advance(TICK, input, &chunks, &mut out);
            let ours: Vec<_> = out.drain(..).map(|packet| wire(&packet)).collect();
            assert_eq!(ours, real, "{scenario}, tick {ticks} of the ride");
            ticks += 1;
            moved += usize::from(real.len() > 1);
            real.clear();
        }
    }
    panic!("{scenario}: the vehicle stays");
}

#[test]
fn nothing_is_sent_from_a_vehicle_whose_chunk_is_not_there() {
    // The keys the real player held at some time of the ride.
    let keys = Input {
        forward: true,
        left: true,
        jump: true,
        shift: true,
        ..Input::default()
    };
    for scenario in ["void_boat_keys", "void_minecart_keys", "void_pig_keys"] {
        let (ticks, moved) = ride("void", scenario, keys);
        assert!(ticks > 40 && moved == 0, "{scenario}: {ticks} {moved}");
    }
    let (ticks, moved) = ride("void", "boat_far_from_its_player", Input::default());
    assert!(ticks > 30 && moved == 0, "{ticks} {moved}");
}

#[test]
fn a_boat_stops_while_its_chunk_is_away_and_goes_on_where_it_was() {
    let (ticks, moved) = ride("void", "boat_falls_out_of_its_chunk", Input::default());
    assert_eq!((ticks, moved), (54, 34));
    let (ticks, moved) = ride("void", "boat_in_a_chunk_player_not", Input::default());
    assert_eq!((ticks, moved), (34, 34));
}

/// Until the client says that it has loaded, a boat sends its paddles and nothing else, and falls
/// all the same: the first place it reports is three ticks down.
#[test]
fn a_boat_boarded_behind_the_loading_screen_moves_and_sends_only_its_paddles() {
    for (scenario, ridden) in [
        ("boat_on_the_floor_while_loading", (41, 41)),
        ("boat_in_the_air_while_loading", (52, 52)),
        ("boat_without_a_chunk_while_loading", (60, 20)),
        ("minecart_in_the_air_while_loading", (60, 58)),
    ] {
        assert_eq!(
            ride("boarding", scenario, Input::default()),
            ridden,
            "{scenario}"
        );
    }
}
