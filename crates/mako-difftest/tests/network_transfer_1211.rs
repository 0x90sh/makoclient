//! Cookies and transfers on 1.21.11 against the real client: what a server stored is given back
//! in login, configuration and play state, goes along to the server a Transfer packet names, and
//! is gone after an ordinary leave. The resource packs go along too. Recorded by Oracle traces runs
//! 52113178603 (`join.json`) and 52133057656 (`state.json`) from `scenarios/1.21.11-network`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod network_fixture;

use std::collections::VecDeque;

use mako_assets::ResourcePack;
use mako_client_base::server_packs::{Flow, Offer, Step};
use mako_protocol::Packet;
use mako_protocol::error::Error;
use mako_protocol::v774::login::TransferHandshake;
use mako_protocol::v774::play::serverbound::ResourcePackResponse;
use mako_protocol::v774::{self, ConnectOptions};
use network_fixture::{Sent, connections, replay, root, sent_before_play, unhex};
use serde_json::Value;

/// The cookie answers of login and configuration.
fn cookies(sent: Vec<Sent>) -> Vec<Sent> {
    sent.into_iter()
        .filter(|p| (p.state == "login" && p.id == 0x04) || (p.state == "config" && p.id == 0x01))
        .collect()
}

fn join(recorded: &Value, options: &ConnectOptions) -> (Vec<Sent>, Vec<u8>, Option<Error>) {
    let (port, server) = replay(recorded);
    let result = v774::connect("127.0.0.1", port, "MakoOracle", 0, None, options);
    let error = result.map(|session| session.close()).err();
    let served = server.join().unwrap();
    (cookies(served.sent), served.handshake, error)
}

#[test]
fn cookies_follow_a_transfer_out_of_configuration() {
    let [first, second] = connections("join", "transfer_in_configuration")
        .try_into()
        .unwrap();
    let mut options = ConnectOptions::default();
    let (sent, _, error) = join(&first, &options);
    assert_eq!(sent, cookies(sent_before_play(&first)));
    assert!(matches!(error, Some(Error::Transferred { host, port: 25599 }) if host == "127.0.0.1"));

    options.transferred = true;
    let (sent, handshake, error) = join(&second, &options);
    assert_eq!(sent, cookies(sent_before_play(&second)));
    assert!(error.is_none());
    let mut wire = vec![0];
    wire.extend(handshake);
    let ours = TransferHandshake::decode(&wire).unwrap();
    assert_eq!(ours.0.protocol_version, second["handshake"]["protocol"]);
    assert_eq!(second["handshake"]["intent"], 3);
}

#[test]
fn a_new_join_starts_without_cookies() {
    let recorded = connections("join", "cookies_after_leaving").remove(0);
    let (sent, _, _) = join(&recorded, &ConnectOptions::default());
    assert_eq!(sent, cookies(sent_before_play(&recorded)));
    assert_eq!(sent.len(), 1);
}

#[test]
fn a_stored_cookie_is_given_back_in_the_same_configuration() {
    let first = connections("join", "cookies_and_transfer").remove(0);
    let (sent, _, _) = join(&first, &ConnectOptions::default());
    assert_eq!(sent, cookies(sent_before_play(&first)));
    assert_eq!(sent.len(), 1);
}

fn offer(event: &Value) -> Offer {
    Offer {
        uuid: 0x6d61_6b6f_5061_636b << 64 | u128::from(event["id"].as_u64().unwrap()),
        url: "http://127.0.0.1/pack.zip".into(),
        hash: String::new(),
        forced: false,
        prompt: None,
    }
}

/// The first server's pack stays on the stack: a pack of the second server brings "loaded" for
/// both. The player is asked once.
#[test]
fn packs_and_the_answer_to_their_question_follow_a_transfer() {
    let bytes = std::fs::read(root().join("fixtures/mako-test-pack.zip")).unwrap();
    let pack = ResourcePack::from_zip("test".into(), bytes).unwrap();
    for scenario in ["packs_transfer", "packs_transfer_same", "packs_reconfigure"] {
        let mut flow = Flow::new();
        flow.enter_play();
        let (mut ours, mut real, mut asked) = (Vec::new(), Vec::new(), 0);
        for connection in connections("state", scenario) {
            for event in connection["events"].as_array().unwrap() {
                if event["dir"] == "in" {
                    if event["state"] == "play" && event["id"] == ResourcePackResponse::ID {
                        let body = unhex(event["hex"].as_str().unwrap());
                        let answer =
                            ResourcePackResponse::decode_body(&mut body.as_slice()).unwrap();
                        real.push((answer.uuid, answer.result));
                    }
                    continue;
                }
                let mut steps = VecDeque::new();
                match event["kind"].as_str().unwrap() {
                    "transfer" | "start_configuration" => flow.enter_configuration(),
                    "join" => flow.enter_play(),
                    "pack" => steps.extend(flow.push(offer(event))),
                    _ => {}
                }
                while let Some(step) = steps.pop_front() {
                    match step {
                        Step::Reply(uuid, result) => ours.push((uuid, result)),
                        Step::Ask(offer) => {
                            asked += 1;
                            steps.extend(flow.answer(offer.uuid, true));
                        }
                        Step::Download(offer) => {
                            steps.extend(flow.downloaded(offer.uuid, Ok(pack.clone())));
                        }
                        Step::Reload => steps.extend(flow.reloaded(true)),
                        Step::Disconnect(text) => panic!("{scenario}: {text}"),
                    }
                }
            }
        }
        assert_eq!(ours, real, "{scenario}");
        assert_eq!(asked, 1, "{scenario}");
    }
}
