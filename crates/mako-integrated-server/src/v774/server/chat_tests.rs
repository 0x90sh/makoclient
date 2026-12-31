//! The host and three guests say what they said in the real client's open world, and everybody has
//! to hear the same (`tools/lan-chat.py`; Oracle traces runs 52818416406 and 52818421797 from
//! `scenarios/1.21.11-lan-guests-chat` and `1.21.11-lan-guests-no-commands-chat`). The traces keep
//! what was typed and heard, without what was wrong with a signature: ours looks at none.

use mako_protocol::v774::hud::clientbound::{DisguisedChat, PlayerChat};
use mako_protocol::v774::hud::serverbound::{ChatCommandSigned, ChatMessage, ClientInformation};
use mako_protocol::v774::hud::{ChatTypeBound, LastSeenUpdate};
use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::play::clientbound::{Disconnect, SystemChat};
use mako_protocol::v774::play::serverbound::ChatCommand;
use serde_json::Value;

use super::super::guests::{Account, Guest as Known};
use super::hostile_tests::{Guest, OWNER, Server, config};
use super::*;

const WITH_COMMANDS: &str =
    include_str!("../../../../mako-difftest/traces/1.21.11-lan-chat/commands.json");
const WITHOUT_COMMANDS: &str =
    include_str!("../../../../mako-difftest/traces/1.21.11-lan-chat/no_commands.json");

/// The recorder's world keeps the answers to commands quiet; ours has no such rule.
const QUIET_THERE: [&str; 3] = [
    "commands.list.players",
    "commands.gamemode.success.other",
    "commands.kill.success.single",
];

#[derive(Debug, Clone, PartialEq)]
enum Heard {
    Player(Box<PlayerChat>),
    Disguised(DisguisedChat),
    System(Nbt),
}

/// The parts of a component have no order, and a bare text in a mixed list may be one with a nameless
/// part.
fn sorted(tag: &Nbt) -> Nbt {
    match tag {
        Nbt::Compound(parts) => {
            let mut parts: Vec<_> = parts
                .iter()
                .map(|(key, value)| {
                    let key = if key.is_empty() { "text" } else { key };
                    (key.to_owned(), sorted(value))
                })
                .collect();
            parts.sort_by(|a, b| a.0.cmp(&b.0));
            Nbt::Compound(parts)
        }
        Nbt::List(items) => Nbt::List(items.iter().map(sorted).collect()),
        other => other.clone(),
    }
}

fn sorted_names(bound: &mut ChatTypeBound) {
    bound.name = sorted(&bound.name);
    bound.target_name = bound.target_name.as_ref().map(sorted);
}

/// A chat packet without its time and its signature.
fn heard(payload: &[u8]) -> Option<Heard> {
    match packet_id(payload).unwrap() {
        PlayerChat::ID => {
            let mut chat = PlayerChat::decode(payload).unwrap();
            chat.timestamp = 0;
            chat.salt = 0;
            chat.signature = None;
            chat.index = 0;
            chat.previous_messages.clear();
            sorted_names(&mut chat.chat_type);
            Some(Heard::Player(Box::new(chat)))
        }
        DisguisedChat::ID => {
            let mut chat = DisguisedChat::decode(payload).unwrap();
            sorted_names(&mut chat.chat_type);
            Some(Heard::Disguised(chat))
        }
        SystemChat::ID => {
            let content = SystemChat::decode(payload).unwrap().content;
            let key = content.get("translate").and_then(Nbt::as_str);
            let left_out =
                |key: &str| QUIET_THERE.contains(&key) || key.starts_with("multiplayer.player.");
            (!key.is_some_and(left_out)).then(|| Heard::System(sorted(&content)))
        }
        _ => None,
    }
}

fn recorded(lines: &Value) -> Vec<Heard> {
    let line = |line: &Value| {
        let id = match line[0].as_str().unwrap() {
            "player_chat" => PlayerChat::ID,
            "disguised_chat" => DisguisedChat::ID,
            _ => SystemChat::ID,
        };
        let hex = line[1].as_str().unwrap().as_bytes();
        let byte = |two: &[u8]| u8::from_str_radix(std::str::from_utf8(two).unwrap(), 16).unwrap();
        let mut payload = vec![u8::try_from(id).unwrap()];
        payload.extend(hex.chunks(2).map(byte));
        heard(&payload).unwrap()
    };
    lines.as_array().unwrap().iter().map(line).collect()
}

fn type_in(server: &mut Server, id: u64, typed: &Value) {
    let text = |key: &str| typed[key].as_str().map(str::to_owned);
    let (timestamp, salt, last_seen) = (now_ms(), 5, LastSeenUpdate::default());
    if let Some(command) = text("command") {
        server.send(id, &ChatCommand { command });
    } else if let Some(command) = text("signed") {
        server.send(
            id,
            &ChatCommandSigned {
                command,
                timestamp,
                salt,
                argument_signatures: Vec::new(),
                last_seen,
            },
        );
    } else {
        server.send(
            id,
            &ChatMessage {
                message: text("say").unwrap(),
                timestamp,
                salt,
                signature: None,
                last_seen,
            },
        );
    }
}

fn world(owner: &str, uuid: u128) -> Server {
    let mut server = Server::owned_by(owner, uuid, config());
    // Nobody is to die of a monster in between.
    server
        .state
        .set_difficulty(super::super::mobs::Difficulty::Peaceful);
    server.owner.try_iter().for_each(drop);
    server
}

/// The host's world and the guests of the recording, in the order they came.
fn open(trace: &Value, commands: bool) -> (Server, Vec<Guest>) {
    let players = trace["players"].as_array().unwrap();
    let who = |player: &Value| {
        let uuid = u128::from_str_radix(player[1].as_str().unwrap(), 16).unwrap();
        (player[0].as_str().unwrap().to_owned(), uuid)
    };
    let (owner, uuid) = who(&players[0]);
    let mut server = world(&owner, uuid);
    let guests = (OWNER + 1..).zip(&players[1..]).map(|(id, player)| {
        let (name, uuid) = who(player);
        let properties = Vec::new();
        let known = Known::new(name, Some(Account { uuid, properties }));
        server.guest_known(known, id, PlayerMode::Survival, commands)
    });
    let guests = guests.collect();
    (server, guests)
}

#[test]
fn everybody_hears_what_they_heard_in_the_real_hosts_world() {
    for (trace, commands) in [(WITH_COMMANDS, true), (WITHOUT_COMMANDS, false)] {
        let trace: Value = serde_json::from_str(trace).unwrap();
        let (mut server, guests) = open(&trace, commands);
        let names = trace["players"].as_array().unwrap().iter();
        let names: Vec<&str> = names.map(|player| player[0].as_str().unwrap()).collect();
        server.owner.try_iter().for_each(drop);
        for guest in &guests {
            guest.rx.try_iter().for_each(drop);
        }
        let mut tick = trace["typed"][0]["tick"].as_u64().unwrap();
        for typed in trace["typed"].as_array().unwrap() {
            while tick < typed["tick"].as_u64().unwrap() {
                server.state.tick();
                tick += 1;
            }
            let who = names
                .iter()
                .position(|name| typed["who"] == **name)
                .unwrap();
            type_in(&mut server, OWNER + who as u64, typed);
        }
        let ears = std::iter::once(&server.owner).chain(guests.iter().map(|guest| &guest.rx));
        for (name, ear) in names.into_iter().zip(ears) {
            let ours: Vec<Heard> = ear.try_iter().filter_map(|p| heard(&p)).collect();
            let real = recorded(&trace["heard"][name]);
            for (at, (ours, real)) in ours.iter().zip(&real).enumerate() {
                assert_eq!(ours, real, "line {at} of {name}, commands {commands}");
            }
            assert_eq!(ours.len(), real.len(), "{name}, commands {commands}");
        }
    }
}

/// Guests that come alone and type something odd, or too much of it.
#[test]
fn a_guest_goes_for_the_same_lines_as_in_the_real_hosts_world() {
    for (trace, commands) in [(WITH_COMMANDS, true), (WITHOUT_COMMANDS, false)] {
        let trace: Value = serde_json::from_str(trace).unwrap();
        let mut server = world("MakoOracle", 7);
        for (id, probe) in (OWNER + 1..).zip(trace["alone"].as_array().unwrap()) {
            let name = probe["probe"].as_str().unwrap();
            let known = Known::new(format!("Guest{id}"), None);
            let guest = server.guest_known(known, id, PlayerMode::Survival, commands);
            let chat_mode = i32::try_from(probe["chat_mode"].as_i64().unwrap()).unwrap();
            let info = mako_protocol::v774::configuration::serverbound::ClientInformation {
                chat_mode,
                ..Default::default()
            };
            server.send(id, &ClientInformation(info));
            guest.rx.try_iter().for_each(drop);
            let mut tick = 0;
            for typed in probe["typed"].as_array().unwrap() {
                while tick < typed["ms"].as_u64().unwrap() / 50 {
                    server.state.tick();
                    tick += 1;
                }
                type_in(&mut server, id, typed);
            }
            let mut gone = None;
            let mut lines = Vec::new();
            for payload in guest.rx.try_iter() {
                if packet_id(&payload).unwrap() == Disconnect::ID {
                    let reason = Disconnect::decode(&payload).unwrap().reason;
                    gone = reason
                        .get("translate")
                        .and_then(Nbt::as_str)
                        .map(str::to_owned);
                }
                lines.extend(heard(&payload));
            }
            assert_eq!(gone.as_deref(), probe["gone"].as_str(), "{name} {commands}");
            assert_eq!(server.playing(id), gone.is_none(), "{name} {commands}");
            if let Some(many) = probe["heard"].as_u64() {
                assert_eq!(lines.len() as u64, many, "{name} {commands}");
                continue;
            }
            // Their names and accounts are others here.
            let real = recorded(&probe["heard"]);
            assert_eq!(lines.len(), real.len(), "{name}");
            for (ours, real) in lines.iter().zip(&real) {
                match (ours, real) {
                    (Heard::Player(ours), Heard::Player(real)) => {
                        assert_eq!(ours.plain_message, real.plain_message, "{name}");
                        assert_eq!(ours.global_index, real.global_index, "{name}");
                    }
                    (Heard::Disguised(ours), Heard::Disguised(real)) => {
                        assert_eq!(ours.message, real.message, "{name}");
                    }
                    _ => assert_eq!(ours, real, "{name}"),
                }
            }
        }
    }
}

/// The real host lets its owner type as fast as they like, also where nobody else may use commands.
#[test]
fn the_owner_is_never_sent_away() {
    let mut server = world("MakoOracle", 7);
    for _ in 0..50 {
        type_in(&mut server, OWNER, &serde_json::json!({"say": "fast"}));
        type_in(&mut server, OWNER, &serde_json::json!({"say": "\u{a7}c"}));
        type_in(
            &mut server,
            OWNER,
            &serde_json::json!({"command": "me \u{a7}c"}),
        );
    }
    assert!(server.playing(OWNER));
    let lines = server.owner.try_iter().filter_map(|p| heard(&p));
    assert_eq!(lines.count(), 50);
}
