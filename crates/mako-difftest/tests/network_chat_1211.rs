//! When the 1.21.11 client leaves over a missed or reordered player message and when it says how
//! many it has seen, against the real client. Recorded by Oracle traces runs 52133057656 (`state.json`) and 52134355769
//! (`limits.json`) from `scenarios/1.21.11-network`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use mako_client_v774::v774_chat::ChatOrder;
use mako_protocol::packet::Packet;
use mako_protocol::v774::PlayEvent;
use mako_protocol::v774::chat_sign::LastSeenTracker;
use mako_protocol::v774::hud::clientbound::PlayerChat;
use mako_protocol::v774::hud::serverbound::ChatAck;
use mako_protocol::v774::play::clientbound::Login;
use serde_json::Value;

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect()
}

/// The Logins and player messages in what the server sent.
fn events(mut frames: &[u8]) -> Vec<PlayEvent> {
    let mut out = Vec::new();
    while !frames.is_empty() {
        let digits = 1 + frames.iter().position(|byte| byte & 0x80 == 0).unwrap();
        let length = frames[..digits]
            .iter()
            .rev()
            .fold(0, |sum, byte| sum << 7 | usize::from(byte & 0x7f));
        let (packet, rest) = frames[digits..].split_at(length);
        let mut body = &packet[1..];
        match i32::from(packet[0]) {
            Login::ID => out.push(PlayEvent::Joined(Box::new(
                Login::decode_body(&mut body).unwrap(),
            ))),
            PlayerChat::ID => out.push(PlayEvent::PlayerChat(Box::new(
                PlayerChat::decode_body(&mut body).unwrap(),
            ))),
            _ => {}
        }
        frames = rest;
    }
    out
}

/// Whether the real client was still there when the server ended the scene.
fn stayed(connection: &Value) -> bool {
    let events = connection["events"].as_array().unwrap();
    events.iter().any(|e| e["kind"] == "disconnect")
}

#[test]
fn a_player_message_out_of_order_ends_the_connection_like_in_the_real_client() {
    let (mut kept, mut left) = (0, 0);
    for file in ["state", "limits"] {
        let path = format!("traces/1.21.11-network/{file}.json");
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(path);
        let recorded: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        for scenario in recorded["scenarios"].as_array().unwrap() {
            let name = scenario["name"].as_str().unwrap();
            if !name.starts_with("chat_") {
                continue;
            }
            // One order for all connections: the server of a transfer starts with a Login too.
            let mut order = ChatOrder::default();
            let connections = scenario["connections"].as_array().unwrap();
            let in_order = connections
                .iter()
                .flat_map(|connection| connection["events"].as_array().unwrap())
                .filter(|event| event["dir"] == "out" && event["state"] == "play")
                .flat_map(|event| events(&unhex(event["frames"].as_str().unwrap_or_default())))
                .all(|event| order.accept(&event));
            assert_eq!(in_order, stayed(connections.last().unwrap()), "{name}");
            *if in_order { &mut kept } else { &mut left } += 1;
        }
    }
    assert_eq!((kept, left), (6, 5));
}

/// Seventy signed messages in one go.
#[test]
fn seen_messages_are_counted_like_in_the_real_client() {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("traces/1.21.11-network/state.json");
    let recorded: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let scenarios = recorded["scenarios"].as_array().unwrap();
    let scene = scenarios
        .iter()
        .find(|s| s["name"] == "seen_control")
        .unwrap();
    let real: Vec<i32> = scene["connections"][0]["events"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["dir"] == "in" && e["state"] == "play" && e["id"] == ChatAck::ID)
        .map(|e| {
            let body = unhex(e["hex"].as_str().unwrap());
            ChatAck::decode_body(&mut body.as_slice()).unwrap().offset
        })
        .collect();
    let mut tracker = LastSeenTracker::new();
    let ours: Vec<i32> = (0..70)
        .filter_map(|nth| {
            tracker.add_pending([nth + 1; 256], true);
            tracker.take_ack().map(|ack| ack.offset)
        })
        .collect();
    assert_eq!(real, [65]);
    assert_eq!(ours, real);
}
