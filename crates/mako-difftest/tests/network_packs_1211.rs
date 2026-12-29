//! Known Packs on 1.21.11 against the real client: which of the packs a server offers it
//! confirms, that the names a server then sends without data get the data of the player's
//! own game, and when it leaves instead. Recorded by Oracle traces run 52113178603 from
//! `scenarios/1.21.11-network/join.json` (`packs_*`; `own_data_no_tags` by run 52391954124).

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod network_fixture;

use std::sync::Arc;

use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::{self, ConnectOptions, KnownData, KnownDataHook};
use network_fixture::{Sent, connections, replay, sent_before_play};

const CONFIG_KNOWN_PACKS: i64 = 0x07;
const LEFT: &str = "login rejected: Network Protocol Error";

struct Names;

impl KnownData for Names {
    fn entry(&self, registry: &str, id: &str) -> Option<Nbt> {
        (!id.starts_with("fixture:")).then(|| Nbt::String(format!("{registry} {id}")))
    }
}

fn join(
    name: &str,
) -> (
    mako_protocol::Result<v774::ConfiguredSession>,
    Vec<Sent>,
    Vec<Sent>,
) {
    let recorded = connections("join", name).remove(0);
    let (port, server) = replay(&recorded);
    let options = ConnectOptions {
        known_data: KnownDataHook(Some(Arc::new(Names))),
        ..ConnectOptions::default()
    };
    let session = v774::connect("127.0.0.1", port, "MakoOracle", 0, None, &options);
    let answers = |sent: Vec<Sent>| {
        sent.into_iter()
            .filter(|p| p.state == "config" && p.id == CONFIG_KNOWN_PACKS)
            .collect()
    };
    (
        session,
        answers(server.join().unwrap().sent),
        answers(sent_before_play(&recorded)),
    )
}

#[test]
fn the_offered_packs_we_have_are_confirmed_like_the_real_client_does() {
    for name in [
        "packs_more",
        "packs_twice",
        "no_features",
        "registry_unknown",
    ] {
        let (session, ours, real) = join(name);
        assert_eq!(ours, real, "{name}");
        let session = session.unwrap();
        let overworld = &session
            .registry("minecraft:dimension_type")
            .unwrap()
            .entries[0];
        assert_eq!(
            overworld.data,
            Some(Nbt::String(format!(
                "minecraft:dimension_type {}",
                overworld.id
            ))),
            "{name}"
        );
    }
}

#[test]
fn we_leave_where_the_real_client_leaves() {
    for name in [
        "packs_old",
        "packs_empty",
        "packs_never",
        "registry_entry_without_data",
        "no_tags",
        "no_registries",
    ] {
        let (session, ours, real) = join(name);
        assert_eq!(ours, real, "{name}");
        let error = session.map(|_| ()).unwrap_err();
        assert_eq!(error.to_string(), LEFT, "{name}");
    }
}

#[test]
fn a_server_with_its_own_registries_and_no_tags_is_joined_like_the_real_client_does() {
    let recorded = connections("join", "own_data_no_tags").remove(0);
    assert!(
        recorded["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["dir"] == "in" && e["state"] == "play"),
        "the real client joined"
    );
    let (port, server) = replay(&recorded);
    let options = ConnectOptions {
        known_data: KnownDataHook(Some(Arc::new(Names))),
        ..ConnectOptions::default()
    };
    let session = v774::connect("127.0.0.1", port, "MakoOracle", 0, None, &options).unwrap();
    assert!(session.tags.is_empty());
    let answers = |sent: Vec<Sent>| {
        sent.into_iter()
            .filter(|p| !(p.id == 0 || p.state == "config" && p.id == CONFIG_KNOWN_PACKS))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        answers(server.join().unwrap().sent),
        answers(sent_before_play(&recorded))
    );
}

#[test]
fn without_the_games_data_no_pack_is_confirmed() {
    let recorded = connections("join", "packs_more").remove(0);
    let (port, server) = replay(&recorded);
    v774::connect(
        "127.0.0.1",
        port,
        "MakoOracle",
        0,
        None,
        &ConnectOptions::default(),
    )
    .unwrap();
    let sent = server.join().unwrap().sent;
    let answer = sent
        .iter()
        .find(|p| p.state == "config" && p.id == CONFIG_KNOWN_PACKS)
        .unwrap();
    assert_eq!(answer.hex, "00");
}
