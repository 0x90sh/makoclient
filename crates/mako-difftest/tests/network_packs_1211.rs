//! Known Packs on 1.21.11 against the real client: which of the packs a server offers it
//! confirms, and that the names a server then sends without data get the data of the player's
//! own game. Recorded by Oracle traces run 52113178603 from
//! `scenarios/1.21.11-network/join.json` (`packs_*`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod network_fixture;

use std::sync::Arc;

use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::{self, ConnectOptions, KnownData, KnownDataHook};
use network_fixture::{connections, replay, sent_before_play};

const CONFIG_KNOWN_PACKS: i64 = 0x07;

struct Names;

impl KnownData for Names {
    fn entry(&self, registry: &str, id: &str) -> Option<Nbt> {
        Some(Nbt::String(format!("{registry} {id}")))
    }
}

#[test]
fn the_offered_packs_we_have_are_confirmed_like_the_real_client_does() {
    for name in [
        "packs_more",
        "packs_old",
        "packs_empty",
        "packs_never",
        "packs_twice",
    ] {
        let recorded = connections("join", name).remove(0);
        let (port, server) = replay(&recorded);
        let options = ConnectOptions {
            known_data: KnownDataHook(Some(Arc::new(Names))),
            ..ConnectOptions::default()
        };
        let session = v774::connect("127.0.0.1", port, "MakoOracle", 0, None, &options).unwrap();
        let sent = server.join().unwrap().sent;
        let answers = |sent: &[network_fixture::Sent]| -> Vec<String> {
            sent.iter()
                .filter(|p| p.state == "config" && p.id == CONFIG_KNOWN_PACKS)
                .map(|p| p.hex.clone())
                .collect()
        };
        assert_eq!(
            answers(&sent),
            answers(&sent_before_play(&recorded)),
            "{name}"
        );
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
