//! Custom Click Action on 1.21.11: what the real client sends when a dialog button with the
//! `custom` action is pressed. Recorded by Oracle traces run 52117247716 from
//! `scenarios/1.21.11-network/clicks.json`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod network_fixture;

use mako_protocol::Packet;
use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::screens::serverbound::CustomClickAction;
use network_fixture::{connections, hex, unhex};

const CUSTOM_CLICK: i64 = 0x41;

fn recorded(scenario: &str) -> Vec<u8> {
    let connection = connections("clicks", scenario).remove(0);
    let events = connection["events"].as_array().unwrap();
    let mut clicks = events
        .iter()
        .filter(|e| e["dir"] == "in" && e["state"] == "play" && e["id"] == CUSTOM_CLICK);
    let click = clicks.next().expect("a click");
    assert!(clicks.next().is_none(), "{scenario}: one click");
    unhex(click["hex"].as_str().unwrap())
}

fn compound(fields: &[(&str, Nbt)]) -> Nbt {
    Nbt::Compound(
        fields
            .iter()
            .map(|(name, value)| ((*name).to_owned(), value.clone()))
            .collect(),
    )
}

#[test]
fn clicks_have_the_bytes_of_the_real_client() {
    // The real client orders the fields of a compound by hash, so the order here is the recorded one.
    for (scenario, id, payload) in [
        ("click_static", "fixture:plain", None),
        (
            "click_static_payload",
            "fixture:data",
            Some(compound(&[
                ("name", Nbt::String("x".into())),
                ("k", Nbt::Int(7)),
            ])),
        ),
        (
            "click_static_text",
            "fixture:text",
            Some(Nbt::String("words".into())),
        ),
        ("click_dynamic", "fixture:dynamic", Some(compound(&[]))),
        (
            "click_dynamic_additions",
            "fixture:dynamic",
            Some(compound(&[("a", Nbt::Int(1))])),
        ),
    ] {
        let click = CustomClickAction {
            id: id.into(),
            payload,
        };
        let wire = recorded(scenario);
        let mut ours = Vec::new();
        click.encode_body(&mut ours).unwrap();
        assert_eq!(hex(&ours), hex(&wire), "{scenario}");
        assert_eq!(
            CustomClickAction::decode_body(&mut wire.as_slice()).unwrap(),
            click,
            "{scenario}"
        );
    }
}
