//! What the 1.21.11 client answers while a server logs it in and configures it, against the real
//! client: many login plugin requests, keep alives, pings and cookies in one go, codes of
//! conduct and dialogs. Recorded by Oracle traces run 52113178603 from
//! `scenarios/1.21.11-network/join.json`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod network_fixture;

use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use mako_protocol::v774::screens::serverbound::CustomClickAction;
use mako_protocol::v774::{
    self, ConfigHandler, ConfigHook, ConfigRequest, ConnectOptions, PlayEvent,
};
use network_fixture::{Sent, connections, replay, sent_before_play};

struct Player(Sender<ConfigRequest>);

impl ConfigHandler for Player {
    fn request(&self, request: ConfigRequest) {
        self.0.send(request).unwrap();
    }
}

/// The keep alives, then everything else but the Login Start (the recorder's name), the client
/// information (its options) and Known Packs (`network_packs_1211`). The real client answers a
/// keep alive on its network thread, ahead of what waits for the next frame, so its place among
/// the others is chance.
fn compared(sent: Vec<Sent>) -> (Vec<Sent>, Vec<Sent>) {
    sent.into_iter()
        .filter(|p| !(p.id == 0 || p.state == "config" && p.id == 0x07))
        .partition(|p| p.state == "config" && p.id == 0x04)
}

/// Plays the scene's server to our client; `act` answers for the player.
fn check(scenario: &str, act: impl FnOnce(&Receiver<ConfigRequest>, &v774::PlaySender)) {
    let recorded = connections("join", scenario).remove(0);
    let (port, server) = replay(&recorded);
    let (requests, asked) = channel();
    let options = ConnectOptions {
        requests: ConfigHook(Some(Arc::new(Player(requests)))),
        ..ConnectOptions::default()
    };
    let session = v774::log_in("127.0.0.1", port, "MakoOracle", 0, None, &options).unwrap();
    let mut play = session.play_from_login().unwrap();
    let sender = play.sender();
    let configured = std::thread::spawn(move || play.next_event(&options));
    act(&asked, &sender);
    let event = configured.join().unwrap().unwrap();
    assert_eq!(event, PlayEvent::Reconfigured, "{scenario}");
    let sent = server.join().unwrap().sent;
    assert_eq!(
        compared(sent),
        compared(sent_before_play(&recorded)),
        "{scenario}"
    );
}

fn next(asked: &Receiver<ConfigRequest>) -> ConfigRequest {
    asked.recv_timeout(Duration::from_secs(10)).unwrap()
}

#[test]
fn login_and_configuration_questions_are_answered_in_order() {
    check("login_queries", |_, _| {});
    check("config_answers", |asked, _| {
        assert_eq!(next(asked), ConfigRequest::ResetChat);
    });
}

#[test]
fn a_code_of_conduct_is_accepted_when_the_player_does() {
    check("conduct_accept", |asked, sender| {
        assert_eq!(
            next(asked),
            ConfigRequest::CodeOfConduct("Be nice.\nNo griefing.".into())
        );
        sender.accept_code_of_conduct().unwrap();
    });
}

#[test]
fn a_dialog_in_configuration_state_is_shown_and_cleared() {
    check("dialog_config_cleared", |asked, _| {
        assert!(matches!(next(asked), ConfigRequest::ShowDialog(_)));
        assert_eq!(next(asked), ConfigRequest::ClearDialog);
    });
    check("dialog_config_left_open", |asked, _| {
        assert!(matches!(next(asked), ConfigRequest::ShowDialog(_)));
    });
}

#[test]
fn a_click_in_configuration_state_uses_that_states_packet() {
    let recorded = connections("join", "dialog_config").remove(0);
    let click = sent_before_play(&recorded)
        .into_iter()
        .find(|p| p.state == "config" && p.id == 0x08)
        .expect("the real client clicked");
    assert!(click.hex.starts_with("0a666978747572653a676f"));
    let (port, server) = replay(&recorded);
    let (requests, asked) = channel();
    let options = ConnectOptions {
        requests: ConfigHook(Some(Arc::new(Player(requests)))),
        ..ConnectOptions::default()
    };
    let session = v774::log_in("127.0.0.1", port, "MakoOracle", 0, None, &options).unwrap();
    let mut play = session.play_from_login().unwrap();
    let sender = play.sender();
    let configured = std::thread::spawn(move || play.next_event(&options));
    assert!(matches!(next(&asked), ConfigRequest::ShowDialog(_)));
    sender
        .send_click(&CustomClickAction {
            id: "fixture:go".into(),
            payload: None,
        })
        .unwrap();
    configured.join().unwrap().unwrap();
    let sent = server.join().unwrap().sent;
    let ours = sent
        .iter()
        .find(|p| p.state == "config" && p.id == 0x08)
        .expect("our client clicked");
    // The payload's layout is another change's (`network_clicks_1211`).
    assert!(ours.hex.starts_with("0a666978747572653a676f"));
}
