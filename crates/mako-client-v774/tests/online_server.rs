//! Our client on the real 1.21.11 server in online mode with `enforce-secure-profile=true`. The
//! server and the client ask account services on this machine, for players that exist only there.
//! `tools/online-server.sh` starts both and runs these tests; without it they are ignored.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use mako_auth::{Endpoints, GameSession, Secret};
use mako_client_base::net_types::Target;
use mako_client_v774::v774_join::{apply_refresh, connect_options_at, log_in_at};
use mako_protocol::v774::chat_sign::LastSeenTracker;
use mako_protocol::v774::hud::clientbound::PlayerChat;
use mako_protocol::v774::hud::serverbound::ChatMessage;
use mako_protocol::v774::{PlayEvent, PlaySender};

const PATIENCE: Duration = Duration::from_secs(20);
/// The real server's answer to a message with a wrong signature.
const INVALID_SIGNATURE: &str = "chat.disabled.invalid_signature";
/// The server throws out who chats too fast.
const PAUSE: Duration = Duration::from_millis(1200);

fn setting(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} is set by tools/online-server.sh"))
}

#[derive(Debug)]
enum Heard {
    Ready,
    Player(Box<PlayerChat>),
    System(String),
    Ended(String),
}

struct Player {
    id: u128,
    sender: PlaySender,
    heard: Receiver<Heard>,
}

impl Player {
    /// Joins like the game does. `number` is the last byte of the id in `tools/online-server.sh`.
    fn join(name: &str, number: u8, signs: bool) -> Self {
        let accounts = Endpoints::local(&setting("MAKO_ACCOUNTS"));
        let id = format!("0f1c5e0a4b7d4c0e8a3a5d2f6b9e1c{number:02x}");
        let target = Target::parse(&setting("MAKO_ONLINE_SERVER"), name)
            .unwrap()
            .with_session(Some(GameSession {
                name: name.into(),
                uuid: id.clone(),
                access_token: Secret::new(format!("fixture-{}", name.to_lowercase())),
            }));
        let (options, signing) = connect_options_at(&target, accounts.clone());
        let mut signing = signing.filter(|_| signs);
        let mut play = log_in_at(&target, &options, accounts).unwrap();
        let sender = play.sender();
        assert!(sender.is_encrypted());
        let (tell, heard) = channel();
        let ticks = play.sender();
        std::thread::spawn(move || {
            while ticks.end_tick().is_ok() {
                std::thread::sleep(Duration::from_millis(50));
            }
        });
        std::thread::spawn(move || {
            loop {
                apply_refresh(&mut play, signing.as_mut());
                let told = match play.next_event(&options) {
                    Ok(PlayEvent::ChunkBatch { .. }) => tell.send(Heard::Ready),
                    Ok(PlayEvent::PlayerChat(chat)) => tell.send(Heard::Player(chat)),
                    Ok(PlayEvent::Chat { text, .. }) => tell.send(Heard::System(text)),
                    Ok(_) => Ok(()),
                    Err(error) => {
                        let _ = tell.send(Heard::Ended(error.to_string()));
                        return;
                    }
                };
                if told.is_err() {
                    return;
                }
            }
        });
        let player = Self {
            id: u128::from_str_radix(&id, 16).unwrap(),
            sender,
            heard,
        };
        player.until("the world", |heard| matches!(heard, Heard::Ready));
        let end = Instant::now() + PATIENCE;
        while signs && !player.sender.has_chat_signing() {
            assert!(Instant::now() < end, "{name} has no chat key");
            std::thread::sleep(Duration::from_millis(50));
        }
        player
    }

    /// The first thing heard that fits; what comes before it is given up.
    fn until(&self, what: &str, fits: impl Fn(&Heard) -> bool) -> Heard {
        let end = Instant::now() + PATIENCE;
        loop {
            let next = self
                .heard
                .recv_timeout(end.saturating_duration_since(Instant::now()))
                .unwrap_or_else(|error| panic!("waiting for {what}: {error}"));
            if fits(&next) {
                return next;
            }
            if let Heard::Ended(reason) = &next {
                panic!("waiting for {what}: the server ended it: {reason}");
            }
        }
    }

    fn message(&self, text: &str) -> PlayerChat {
        let fits =
            |heard: &Heard| matches!(heard, Heard::Player(chat) if chat.plain_message == text);
        match self.until(text, fits) {
            Heard::Player(chat) => *chat,
            other => panic!("{other:?}"),
        }
    }

    /// Everything that comes within the time.
    fn listen(&self, time: Duration) -> Vec<Heard> {
        let end = Instant::now() + time;
        let mut all = Vec::new();
        while let Ok(next) = self
            .heard
            .recv_timeout(end.saturating_duration_since(Instant::now()))
        {
            all.push(next);
        }
        all
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.sender.close();
    }
}

fn server_log() -> String {
    std::fs::read_to_string(setting("MAKO_SERVER_LOG")).unwrap()
}

#[test]
#[ignore = "needs the server of tools/online-server.sh"]
fn the_real_server_takes_our_signed_chat_and_commands() {
    let alice = Player::join("Alice", 1, true);
    let bob = Player::join("Bob", 2, true);
    // More messages than the 20 a client says it has seen, so that the lists move on.
    for turn in 0..15 {
        for (speaker, name) in [(&alice, "Alice"), (&bob, "Bob")] {
            let text = format!("{name} says \u{fc} {turn}");
            speaker.sender.send_chat(&text).unwrap();
            for listener in [&alice, &bob] {
                let chat = listener.message(&text);
                assert_eq!((chat.sender, chat.index), (speaker.id, turn), "{text}");
                assert!(chat.signature.is_some(), "{text}");
            }
            std::thread::sleep(PAUSE);
        }
    }
    for (index, command, text) in [
        (15, "me waves", "waves"),
        (16, "msg Bob a secret", "a secret"),
    ] {
        alice.sender.send_command(command).unwrap();
        let chat = bob.message(text);
        assert_eq!((chat.sender, chat.index), (alice.id, index), "{command}");
        assert!(chat.signature.is_some(), "{command}");
        std::thread::sleep(PAUSE);
    }
    bob.sender.send_chat("the end").unwrap();
    assert!(alice.message("the end").signature.is_some());
    let log = server_log();
    assert!(log.contains("<Alice> Alice says"), "{log}");
    // What the server writes before a message it could not verify.
    assert!(!log.contains("[Not Secure]"), "{log}");
}

#[test]
#[ignore = "needs the server of tools/online-server.sh"]
fn the_real_server_refuses_a_wrong_signature_and_an_unsigned_message() {
    let carol = Player::join("Carol", 3, true);
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    let forged = ChatMessage {
        message: "forged".into(),
        timestamp: now.as_millis() as i64,
        salt: 1,
        signature: Some(Box::new([7; 256])),
        last_seen: LastSeenTracker::new().build_update().0,
    };
    carol.sender.send(&forged).unwrap();
    let heard = carol.listen(Duration::from_secs(3));
    println!("after a wrong signature: {heard:?}");
    assert!(!heard.iter().any(|heard| matches!(heard, Heard::Player(_))));
    // It lets the player stay and says why nobody hears them.
    let told = |heard: &Heard| matches!(heard, Heard::System(text) if text == INVALID_SIGNATURE);
    assert!(heard.iter().any(told));
    drop(carol);

    std::thread::sleep(Duration::from_secs(1));
    let carol = Player::join("Carol", 3, false);
    carol.sender.send_chat("not signed").unwrap();
    let heard = carol.listen(Duration::from_secs(3));
    println!("after an unsigned message: {heard:?}");
    assert!(!heard.iter().any(|heard| matches!(heard, Heard::Player(_))));
}
