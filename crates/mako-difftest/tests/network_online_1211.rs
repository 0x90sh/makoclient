//! Chat of a signed-in player on 1.21.11 against the real client: when it announces a chat
//! session, and every byte of its messages and commands, signed again with the recorded key.
//! Recorded by Oracle traces runs 52334062956 and 52336594055 from
//! `scenarios/1.21.11-network/online.json` and `online_no_certificate.json`, with account services
//! of our own (`tools/account-fixture.py`): the player and the key exist only
//! there.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod network_fixture;

use std::collections::HashSet;

use mako_protocol::packet::Packet;
use mako_protocol::v774::chat_sign::ChatSigner;
use mako_protocol::v774::command_sign::SignTree;
use mako_protocol::v774::entities::clientbound::PlayerInfoUpdate;
use mako_protocol::v774::hud::clientbound::PlayerChat;
use mako_protocol::v774::hud::serverbound::{ChatCommandSigned, ChatMessage, ChatSessionUpdate};
use mako_protocol::v774::play::clientbound::{Commands, Login};
use mako_protocol::v774::play::serverbound::{ChatCommand, ClientTickEnd, ConfirmTeleport};
use mako_protocol::v774::seen_chat::SeenChat;
use network_fixture::{json, packets, unhex};
use serde_json::Value;

fn decode<P: Packet>(body: &[u8]) -> P {
    P::decode_body(&mut &*body).unwrap()
}

/// The player of the recording.
struct Account {
    uuid: u128,
    private: Vec<u8>,
    public: Vec<u8>,
}

/// What a recorded connection did.
#[derive(Default)]
struct Count {
    sessions: usize,
    signed: usize,
    unsigned: usize,
}

/// Plays one connection: the server's packets as they came, and in place of each chat packet the
/// one our code makes from the same words, time and salt. `certified` is whether the account
/// services gave the player a key.
fn replay(
    name: &str,
    connection: &Value,
    account: &Account,
    certified: bool,
    ids: &mut HashSet<u128>,
) -> Count {
    let events = connection["events"].as_array().unwrap();
    let encrypted = events.iter().any(|event| event["kind"] == "encryption");
    let announces = encrypted && certified;
    let mut count = Count::default();
    let mut seen = SeenChat::default();
    let mut tree = SignTree::default();
    let mut signer: Option<ChatSigner> = None;
    // A join the client has not taken part in yet, and one whose session has to come.
    let (mut joining, mut due) = (false, false);
    for event in events.iter().filter(|event| event["state"] == "play") {
        if event["dir"] == "out" {
            for (id, body) in packets(&unhex(event["frames"].as_str().unwrap_or_default())) {
                match id {
                    Login::ID => {
                        seen.join(decode::<Login>(&body).enforces_secure_chat);
                        signer = None;
                        joining = true;
                    }
                    Commands::ID => tree = SignTree::new(&decode(&body)),
                    PlayerInfoUpdate::ID => seen.players(&decode(&body)),
                    PlayerChat::ID => seen.message(&decode(&body)).unwrap(),
                    _ => {}
                }
            }
            continue;
        }
        let Some(body) = event["hex"].as_str().map(unhex) else {
            continue;
        };
        match event["id"].as_i64().unwrap() as i32 {
            // The answer to the teleport that each scene sends with the join.
            ConfirmTeleport::ID if joining => (joining, due) = (false, announces),
            ClientTickEnd::ID => assert!(!due, "{name}: a tick without the chat session"),
            ChatSessionUpdate::ID => {
                let real: ChatSessionUpdate = decode(&body);
                assert!(due, "{name}: a chat session nobody waits for");
                assert_eq!(real.public_key, account.public, "{name}");
                assert!(ids.insert(real.session_id), "{name}: a session twice");
                let new = ChatSigner::new(
                    account.uuid,
                    real.session_id,
                    &account.private,
                    real.public_key.clone(),
                    real.key_signature.clone(),
                    real.expires_at,
                )
                .unwrap();
                assert_eq!(new.session_update_packet(), real, "{name}");
                (signer, due) = (Some(new), false);
                count.sessions += 1;
            }
            ChatMessage::ID => {
                let real: ChatMessage = decode(&body);
                let ours = match &mut signer {
                    Some(signer) => signer
                        .sign_message(&real.message, real.timestamp, real.salt, &mut seen.tracker)
                        .unwrap(),
                    None => ChatMessage {
                        signature: None,
                        last_seen: seen.tracker.build_update().0,
                        ..real.clone()
                    },
                };
                assert_eq!(ours, real, "{name}");
                *if signer.is_some() {
                    &mut count.signed
                } else {
                    &mut count.unsigned
                } += 1;
            }
            ChatCommandSigned::ID => {
                let real: ChatCommandSigned = decode(&body);
                let named = tree.signable(&real.command);
                assert!(!named.is_empty(), "{name}: {}", real.command);
                let named: Vec<(&str, &str)> = named
                    .iter()
                    .map(|(a, b)| (a.as_str(), b.as_str()))
                    .collect();
                let ours = match &mut signer {
                    Some(signer) => signer
                        .sign_command(
                            &real.command,
                            &named,
                            real.timestamp,
                            real.salt,
                            &mut seen.tracker,
                        )
                        .unwrap(),
                    None => ChatCommandSigned {
                        argument_signatures: Vec::new(),
                        last_seen: seen.tracker.build_update().0,
                        ..real.clone()
                    },
                };
                assert_eq!(ours, real, "{name}");
                *if signer.is_some() {
                    &mut count.signed
                } else {
                    &mut count.unsigned
                } += 1;
            }
            ChatCommand::ID => {
                let command = decode::<ChatCommand>(&body).command;
                assert!(tree.signable(&command).is_empty(), "{name}: {command}");
            }
            _ => {}
        }
    }
    assert!(!due, "{name}");
    count
}

/// The key is missing if the services did not give one.
fn account(recorded: &Value) -> Account {
    let account = &recorded["accounts"];
    let key = |half: &str| unhex(account["key"][half].as_str().unwrap_or_default());
    Account {
        uuid: u128::from_str_radix(account["uuid"].as_str().unwrap(), 16).unwrap(),
        private: key("private"),
        public: key("public"),
    }
}

/// The account services had no key for the player: chat goes out unsigned, also to a server that
/// wants it signed.
#[test]
fn without_a_certificate_nothing_is_announced_or_signed() {
    let recorded = json("traces/1.21.11-network/online_no_certificate.json");
    let account = account(&recorded);
    let scenarios = recorded["scenarios"].as_array().unwrap();
    assert_eq!(scenarios.len(), 2);
    for scenario in scenarios {
        let name = scenario["name"].as_str().unwrap();
        let connection = &scenario["connections"][0];
        let count = replay(name, connection, &account, false, &mut HashSet::new());
        assert_eq!((count.sessions, count.signed, count.unsigned), (0, 0, 3));
    }
}

#[test]
fn sessions_signatures_and_signed_commands_have_the_bytes_of_the_real_client() {
    let recorded = json("traces/1.21.11-network/online.json");
    let account = account(&recorded);
    let mut ids = HashSet::new();
    let mut all = Count::default();
    for scenario in recorded["scenarios"].as_array().unwrap() {
        let name = scenario["name"].as_str().unwrap();
        for connection in scenario["connections"].as_array().unwrap() {
            let count = replay(name, connection, &account, true, &mut ids);
            if name == "online_no_encryption" {
                assert_eq!((count.sessions, count.signed), (0, 0));
                assert_eq!(count.unsigned, 4);
            } else {
                assert_eq!(count.unsigned, 0, "{name}");
            }
            all.sessions += count.sessions;
            all.signed += count.signed;
        }
    }
    assert_eq!((all.sessions, all.signed), (11, 25));
}

/// The same on the way through a limbo with its own registries, compressed, and after a second
/// login, a second configuration and a transfer. Recorded by Oracle traces run 52752304370.
#[test]
fn a_limbo_before_the_server_changes_nothing_about_the_chat_session() {
    let recorded = json("traces/1.21.11-network/online_checks.json");
    let account = account(&recorded);
    let mut ids = HashSet::new();
    let mut counts = Vec::new();
    for scenario in recorded["scenarios"].as_array().unwrap() {
        let name = scenario["name"].as_str().unwrap();
        for connection in scenario["connections"].as_array().unwrap() {
            let count = replay(name, connection, &account, true, &mut ids);
            assert_eq!(count.unsigned, 0, "{name}");
            counts.push((name, count.sessions, count.signed));
        }
    }
    assert_eq!(
        counts,
        [
            ("warmup", 0, 0),
            ("online_packed", 1, 2),
            ("online_own_data_then_server", 2, 2),
            ("online_own_data_then_rejoin", 2, 1),
            ("online_own_data_then_transfer", 1, 0),
            ("online_own_data_then_transfer", 1, 0),
            ("online_captcha", 1, 1),
        ]
    );
}
