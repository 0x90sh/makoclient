//! The questions of an anti-bot against the real 1.21.11 client: compression thresholds, odd ids,
//! logins and configurations that are held up, registries that are not the game's own, a second
//! configuration. Recorded by Oracle traces runs 52752299380 and 52752304370 from
//! `scenarios/1.21.11-network/checks.json` and `online_checks.json`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod network_fixture;

use std::sync::Arc;

use mako_protocol::v774::hud::serverbound::ChatMessage;
use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::{self, ConnectOptions, KnownData, KnownDataHook, PlayEvent};
use mako_protocol::{Error, FrameCodec, Packet};
use network_fixture::{
    Sent, connections, hex, json, replay, replay_until_left, sent_before_play, unhex,
};

/// Stands in for the game's own data pack.
struct GameData;

impl KnownData for GameData {
    fn entry(&self, registry: &str, id: &str) -> Option<Nbt> {
        Some(Nbt::String(format!("{registry} {id}")))
    }
}

/// The keep alives and the other packets, without the Login Start (the recorder's name) and the
/// client information (its options). A keep alive of the real client goes ahead of what waits for
/// its next frame, so its place among the others is chance.
fn compared(sent: Vec<Sent>) -> (Vec<Sent>, Vec<Sent>) {
    sent.into_iter()
        .filter(|p| p.id != 0)
        .partition(|p| p.state == "config" && p.id == 0x04)
}

/// Plays the login and the configuration of a scene to our client and compares every packet of
/// ours but the brand, and whether it came compressed.
fn check(scenario: &str) {
    let recorded = connections("checks", scenario).remove(0);
    let (port, server) = replay(&recorded);
    let options = ConnectOptions {
        known_data: KnownDataHook(Some(Arc::new(GameData))),
        ..ConnectOptions::default()
    };
    let session = v774::log_in("127.0.0.1", port, "MakoOracle", 0, None, &options).unwrap();
    let mut play = session.play_from_login().unwrap();
    let event = play.next_event(&options).unwrap();
    assert_eq!(event, PlayEvent::Reconfigured, "{scenario}");
    let sent = server.join().unwrap().sent;
    let real = sent_before_play(&recorded);
    assert_eq!(compared(sent), compared(real), "{scenario}");
}

#[test]
fn every_threshold_is_followed_like_the_real_client() {
    for scenario in [
        "compression_256",
        "compression_0",
        "compression_1",
        "compression_off",
        "compression_most",
        "compression_twice",
        "compression_then_off",
        "packed_below_the_threshold",
        "not_packed_above_the_threshold",
    ] {
        check(scenario);
    }
}

#[test]
fn odd_ids_and_registries_that_are_not_the_games_are_answered() {
    for scenario in ["odd_ids", "own_data_falling", "payloads"] {
        check(scenario);
    }
}

/// The real client says nothing more and closes the connection as soon as its player presses
/// Cancel. Recorded by Oracle traces run 52756118785 from `scenarios/1.21.11-network/cancel.json`.
#[test]
fn a_cancelled_join_leaves_like_the_real_client() {
    for scenario in [
        "cancel_in_login",
        "cancel_in_configuration",
        "cancel_before_the_registries",
        "cancel_in_silence",
    ] {
        let recorded = connections("cancel", scenario).remove(0);
        let options = ConnectOptions {
            known_data: KnownDataHook(Some(Arc::new(GameData))),
            ..ConnectOptions::default()
        };
        let player = options.cancel.clone();
        let (port, server) = replay_until_left(&recorded, move || player.cancel());
        let error = v774::log_in("127.0.0.1", port, "MakoOracle", 0, None, &options)
            .and_then(|session| session.play_from_login()?.next_event(&options))
            .unwrap_err();
        assert!(matches!(error, Error::Cancelled), "{scenario}: {error}");
        let served = server.join().unwrap();
        assert!(served.left, "{scenario}");
        assert_eq!(
            compared(served.sent),
            compared(sent_before_play(&recorded)),
            "{scenario}"
        );
    }
}

/// The bytes a client packs its packets into, which a proxy in front of a server sees.
#[test]
fn packed_packets_have_the_bytes_of_the_real_client() {
    let mut codec = FrameCodec::new();
    codec.set_compression(0);
    let mut checked = 0;
    for file in ["checks", "online_checks"] {
        let recorded = json(&format!("traces/1.21.11-network/{file}.json"));
        for scenario in recorded["scenarios"].as_array().unwrap() {
            let connections = scenario["connections"].as_array().unwrap();
            for event in connections
                .iter()
                .flat_map(|c| c["events"].as_array().unwrap())
            {
                let Some(packed) = event["packed"].as_str() else {
                    continue;
                };
                let mut payload = vec![event["id"].as_u64().unwrap() as u8];
                payload.extend(unhex(event["hex"].as_str().unwrap()));
                let mut frame = Vec::new();
                codec.encode(&payload, &mut frame).unwrap();
                let ours = hex(&frame);
                // Text that repeats itself is packed as well but not into the same bytes.
                let typed = event["id"] == ChatMessage::ID;
                let same = ours.ends_with(packed);
                assert!(same || typed, "{}: {event}", scenario["name"]);
                checked += 1;
            }
        }
    }
    assert!(checked > 100, "{checked}");
}
