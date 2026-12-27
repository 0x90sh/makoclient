//! Cookies and transfers on 1.21.11 against the real client: what a server stored is given back
//! in login, configuration and play state, goes along to the server a Transfer packet names, and
//! is gone after an ordinary leave. Recorded by Oracle traces run 52113178603 from
//! `scenarios/1.21.11-network/join.json`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod network_fixture;

use mako_protocol::Packet;
use mako_protocol::error::Error;
use mako_protocol::v774::login::TransferHandshake;
use mako_protocol::v774::{self, ConnectOptions};
use network_fixture::{Sent, connections, replay, sent_before_play};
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
