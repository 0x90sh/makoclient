//! The chat packets of the real 1.21.11 client against ours.
//!
//! `traces/1.21.11-chat/chat.json` is the connection capture (`received_wire`) of the oracle
//! scenarios `72_chat_send` and `73_chat_command` in `scenarios/1.21.11-shots-menus2` (Oracle traces
//! workflow, real 1.21.11 client in an integrated server): a typed line sent with Enter, and a typed
//! command. The singleplayer client has no profile key, so the line goes out unsigned; the packets
//! are compared with what our encoder writes for the same line, byte for byte except the clock
//! and the random salt, which are copied from the real packet.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::Path;

use mako_protocol::Packet;
use mako_protocol::v774::chat_sign::LastSeenTracker;
use mako_protocol::v774::hud::clientbound::PlayerChat;
use mako_protocol::v774::hud::serverbound::ChatMessage;
use mako_protocol::v774::play::serverbound::ChatCommand;
use serde_json::Value;

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect()
}

fn wire(scenario: &str, name: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("traces/1.21.11-chat/chat.json");
    let json: Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    let packet = json[scenario]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == name)
        .unwrap_or_else(|| panic!("{scenario} has no {name}"));
    unhex(packet["wire"].as_str().unwrap())
}

#[test]
fn a_typed_line_goes_out_as_the_real_client_sends_it() {
    let real = wire("chat_send", "minecraft:chat");
    let decoded = ChatMessage::decode_body(&mut real.as_slice()).unwrap();
    assert_eq!(decoded.message, "hello from the oracle");
    assert!(decoded.signature.is_none(), "no profile key, no signature");
    // The same line from our side: no signature and the empty last seen update.
    let ours = ChatMessage {
        message: "hello from the oracle".into(),
        timestamp: decoded.timestamp,
        salt: decoded.salt,
        signature: None,
        last_seen: LastSeenTracker::new().build_update().0,
    };
    let mut bytes = Vec::new();
    ours.encode_body(&mut bytes).unwrap();
    assert_eq!(bytes, real);
}

#[test]
fn a_typed_command_goes_out_as_the_real_client_sends_it() {
    let real = wire("chat_command", "minecraft:chat_command");
    let decoded = ChatCommand::decode_body(&mut real.as_slice()).unwrap();
    assert_eq!(decoded.command, "time set day");
    let mut bytes = Vec::new();
    ChatCommand {
        command: "time set day".into(),
    }
    .encode_body(&mut bytes)
    .unwrap();
    assert_eq!(bytes, real);
}

#[test]
fn the_echo_of_the_real_server_decodes_and_re_encodes_to_the_same_bytes() {
    let real = wire("chat_send", "minecraft:player_chat");
    let chat = PlayerChat::decode_body(&mut real.as_slice()).unwrap();
    assert_eq!(chat.plain_message, "hello from the oracle");
    assert!(chat.signature.is_none());
    let mut bytes = Vec::new();
    chat.encode_body(&mut bytes).unwrap();
    assert_eq!(bytes, real);
}

/// Client Information as the real client sends it after the options it was set to change
/// (`traces/1.21.11-client-info/client_info.json`, oracle scenarios `62_client_info_cs` and
/// `63_client_info_opts`: the language switched to cs_cz, and chat "commands only", colours off, left
/// hand, minimal particles, server listing off, each followed by the options screen's broadcast).
#[test]
fn client_information_matches_the_real_wires_for_changed_options() {
    use mako_client_base::game_options::{ChatVisibility, GameOptions, Particles};
    use mako_client_base::v774_settings::{Setting, client_information};

    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("traces/1.21.11-client-info/client_info.json");
    let trace: Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    let wires = |name: &str| -> Vec<Vec<u8>> {
        trace[name]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| unhex(f["wire"].as_str().unwrap()))
            .collect()
    };
    let encode = |options: &GameOptions| {
        let mut body = Vec::new();
        client_information(options).encode_body(&mut body).unwrap();
        body
    };
    let mut options = GameOptions::default();
    options.render_distance = 16;
    // The real client's first packet of the scenario is the default English one.
    assert_eq!(encode(&options), wires("client_info_cs")[0]);
    options.lang = "cs_CZ".into();
    assert_eq!(encode(&options), wires("client_info_cs")[1]);
    let mut options = GameOptions::default();
    options.render_distance = 16;
    options.chat_visibility = ChatVisibility::CommandsOnly;
    options.chat_colors = false;
    options.particles = Particles::Minimal;
    options.modern.set(Setting::MainHand, 0.0);
    options.modern.toggle(Setting::AllowServerListing);
    assert_eq!(encode(&options), wires("client_info_opts")[0]);
}
