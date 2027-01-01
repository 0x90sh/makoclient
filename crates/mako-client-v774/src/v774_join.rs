use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use mako_auth::{Auth, AuthError, Endpoints, GameSession, JoinRefusal, PlayerCertificates};
use mako_protocol::client::SessionJoin;
use mako_protocol::recording::Recorder;
use mako_protocol::v774::login::LoginStart;
use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::{self, ChatKeys, ConnectOptions, PlayEvent, PlaySession, address};

use crate::connect_error::{ConnectionEnded, vanilla_disconnect_text};
use crate::net_types::{Target, parse_uuid, recording_file};
use crate::v774_chat::{
    FlatSpan, MARK_ITALIC, MARK_OBFUSCATED, MARK_STRIKE, MARK_UNDERLINE, flatten,
};
use crate::v774_known_data::known_data;

const RETRY_AFTER_FAILURE_MS: i64 = 5 * 60 * 1000;
const MIN_REFRESH_GAP_MS: i64 = 60 * 1000;

type Fetcher = dyn Fn(&GameSession) -> Result<PlayerCertificates, AuthError> + Send + Sync;

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

fn fetcher(accounts: Endpoints) -> Arc<Fetcher> {
    Arc::new(move |session: &GameSession| {
        Auth::new(accounts.clone())?.fetch_certificates(&session.access_token)
    })
}

fn is_loopback(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost")
        || host
            .trim_matches(['[', ']'])
            .parse::<std::net::IpAddr>()
            .is_ok_and(|address| address.is_loopback())
}

pub struct ChatSigning {
    session: GameSession,
    fetcher: Arc<Fetcher>,
    refresh_after_ms: i64,
    pending: Option<Receiver<Result<PlayerCertificates, AuthError>>>,
}

impl ChatSigning {
    fn new(session: GameSession, fetcher: Arc<Fetcher>, refresh_after_ms: i64) -> Self {
        Self {
            session,
            fetcher,
            refresh_after_ms,
            pending: None,
        }
    }

    pub fn poll(&mut self, now_ms: i64, expired: bool) -> Option<ChatKeys> {
        if let Some(receiver) = &self.pending {
            return match receiver.try_recv() {
                Ok(result) => {
                    self.pending = None;
                    self.finish(result, now_ms)
                }
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => {
                    self.pending = None;
                    self.refresh_after_ms = now_ms.saturating_add(RETRY_AFTER_FAILURE_MS);
                    None
                }
            };
        }
        if expired || now_ms >= self.refresh_after_ms {
            self.start(now_ms);
        }
        None
    }

    fn start(&mut self, now_ms: i64) {
        let (sender, receiver) = mpsc::channel();
        let session = self.session.clone();
        let fetcher = Arc::clone(&self.fetcher);
        let spawned = std::thread::Builder::new()
            .name("v774-certificates".into())
            .spawn(move || {
                let _ = sender.send(fetcher(&session));
            });
        match spawned {
            Ok(_) => self.pending = Some(receiver),
            Err(error) => {
                log::warn!("cannot start the chat certificate refresh: {error}");
                self.refresh_after_ms = now_ms.saturating_add(RETRY_AFTER_FAILURE_MS);
            }
        }
    }

    fn finish(
        &mut self,
        result: Result<PlayerCertificates, AuthError>,
        now_ms: i64,
    ) -> Option<ChatKeys> {
        match result {
            Ok(certificates) => {
                self.refresh_after_ms = certificates
                    .refresh_after_ms
                    .max(now_ms.saturating_add(MIN_REFRESH_GAP_MS));
                Some(certificates.to_chat_keys())
            }
            Err(error) => {
                log::warn!("chat signing stays as it is, cannot refresh the certificates: {error}");
                self.refresh_after_ms = now_ms.saturating_add(RETRY_AFTER_FAILURE_MS);
                None
            }
        }
    }
}

pub fn connect_options(target: &Target) -> (ConnectOptions, Option<ChatSigning>) {
    connect_options_at(target, Endpoints::default())
}

/// The same with account services that are not Mojang's (`tests/online_server.rs`).
pub fn connect_options_at(
    target: &Target,
    accounts: Endpoints,
) -> (ConnectOptions, Option<ChatSigning>) {
    let (mut options, signing) = connect_options_with(target, fetcher(accounts), now_ms());
    options.known_data = known_data();
    (options, signing)
}

fn connect_options_with(
    target: &Target,
    fetcher: Arc<Fetcher>,
    now_ms: i64,
) -> (ConnectOptions, Option<ChatSigning>) {
    let mut options = ConnectOptions::default();
    let Some(session) = &target.session else {
        return (options, None);
    };
    // A world of our own needs no certificates. A server here that encrypts does: the first
    // `apply_refresh` fetches them then.
    if is_loopback(&target.host) {
        let signing = ChatSigning::new(session.clone(), fetcher, i64::MIN);
        return (options, Some(signing));
    }
    let refresh_after_ms = match fetcher(session) {
        Ok(certificates) => {
            options.chat_keys = Some(certificates.to_chat_keys());
            certificates.refresh_after_ms
        }
        Err(error) => {
            log::warn!("chat will be sent unsigned, cannot fetch the chat certificates: {error}");
            now_ms.saturating_add(RETRY_AFTER_FAILURE_MS)
        }
    };
    (
        options,
        Some(ChatSigning::new(session.clone(), fetcher, refresh_after_ms)),
    )
}

pub fn apply_refresh(play: &mut PlaySession, signing: Option<&mut ChatSigning>) {
    // Without encryption the real client signs nothing (`online_no_encryption` in
    // `scenarios/1.21.11-network`).
    let Some(signing) = signing.filter(|_| play.is_encrypted()) else {
        return;
    };
    let now = now_ms();
    if let Some(keys) = signing.poll(now, play.needs_certificate_refresh(now))
        && let Err(error) = play.update_chat_keys(&keys)
    {
        log::warn!("cannot switch to the new chat certificates: {error}");
    }
}

/// Joins and waits until the server has configured the client.
pub fn connect(target: &Target, options: &ConnectOptions) -> Result<PlaySession> {
    let mut play = log_in(target, options)?;
    play.next_event(options)
        .with_context(|| failed_configuration(target))?;
    Ok(play)
}

pub fn failed_configuration(target: &Target) -> ConnectionEnded {
    ConnectionEnded(format!("cannot configure {}:{}", target.host, target.port))
}

/// The answers of the session service that the real client has words for: the key of its language
/// file and the English text.
const REFUSALS: [(&str, &str); 3] = [
    (
        "disconnect.loginFailedInfo.invalidSession",
        "Invalid session (Try restarting your game and the launcher)",
    ),
    (
        "disconnect.loginFailedInfo.insufficientPrivileges",
        "Multiplayer is disabled. Please check your Microsoft account settings.",
    ),
    (
        "disconnect.loginFailedInfo.serversUnavailable",
        "The authentication servers are currently not reachable. Please try again.",
    ),
];

/// Why the session service did not let the player join: a key of [`REFUSALS`] or its own words
/// (`online_session_*` in `online.json` and `online_no_certificate.json`).
fn refusal(answer: JoinRefusal) -> String {
    let known = match (answer.status, answer.error.as_str()) {
        (500.., _) => 2,
        (401, _) | (_, "ForbiddenOperationException") => 0,
        (_, "InsufficientPrivilegesException") => 1,
        _ => {
            let words = answer.message.unwrap_or(answer.error);
            return match words.is_empty() {
                true => format!("Status: {}", answer.status),
                false => words,
            };
        }
    };
    REFUSALS[known].0.to_owned()
}

/// Why the server ended the connection, as runs of text in the player's language. `reason` is a text
/// component as JSON, or bare text.
fn reason_spans(reason: &str, language: &HashMap<String, String>) -> Vec<FlatSpan> {
    let reason = reason.strip_prefix("disconnected: ").unwrap_or(reason);
    let component = serde_json::from_str(reason).ok();
    let component = component.and_then(|value| Nbt::from_json(&value));
    let component = component.unwrap_or_else(|| Nbt::String(reason.to_owned()));
    let mut spans = flatten(&component, language);
    for span in &mut spans {
        // The language of the game may be missing.
        span.text = vanilla_disconnect_text(&span.text);
    }
    spans
}

/// The reason for the disconnect page, as a component without translations: the page does not have
/// the language of this version.
pub fn page_reason(reason: &str, language: &HashMap<String, String>) -> String {
    let spans = reason_spans(reason, language).into_iter().map(|span| {
        let marked = |mark: u8| span.marks & mark != 0;
        serde_json::json!({
            "color": format!("#{:06x}", span.color),
            "bold": span.bold,
            "italic": marked(MARK_ITALIC),
            "underlined": marked(MARK_UNDERLINE),
            "strikethrough": marked(MARK_STRIKE),
            "obfuscated": marked(MARK_OBFUSCATED),
            "text": span.text,
        })
    });
    serde_json::Value::from_iter(spans).to_string()
}

/// The reason for a place that shows no colours.
pub fn plain_reason(reason: &str, language: &HashMap<String, String>) -> String {
    let spans = reason_spans(reason, language);
    spans.into_iter().map(|span| span.text).collect()
}

/// Why a join or a transfer failed, in the words of the real client (`online_session_*` in
/// `online.json` and `transfer_*` in `dns_transfer.json`, `scenarios/1.21.11-network`). What the
/// server wrote itself comes as `page_reason`.
pub fn failure_text(
    error: &anyhow::Error,
    address: &str,
    language: &HashMap<String, String>,
) -> String {
    let word = |key: &str, english: &str| match language.get(key) {
        Some(text) => text.clone(),
        None => english.to_owned(),
    };
    let cause = error
        .chain()
        .find_map(|cause| cause.downcast_ref::<mako_protocol::Error>());
    match cause {
        Some(mako_protocol::Error::SessionJoin(reason)) => {
            let known = REFUSALS.iter().find(|(key, _)| key == reason);
            let reason = known.map_or_else(|| reason.clone(), |(key, text)| word(key, text));
            word("disconnect.loginFailedInfo", "Failed to log in: %s").replacen("%s", &reason, 1)
        }
        Some(
            mako_protocol::Error::LoginDisconnected(reason) | mako_protocol::Error::Kicked(reason),
        ) => page_reason(reason, language),
        Some(mako_protocol::Error::Silent) => word("disconnect.timeout", "Timed out"),
        // No address for the name.
        Some(mako_protocol::Error::Connect(_)) => word("disconnect.unknownHost", "Unknown host"),
        _ => crate::connect_error::friendly_connect_error(error, address)
            .unwrap_or_else(|| format!("{error:#}")),
    }
}

/// Logs in. The configuration runs with the session's first event.
pub fn log_in(target: &Target, options: &ConnectOptions) -> Result<PlaySession> {
    log_in_at(target, options, Endpoints::default())
}

/// The same with account services that are not Mojang's (`tests/online_server.rs`).
pub fn log_in_at(
    target: &Target,
    options: &ConnectOptions,
    accounts: Endpoints,
) -> Result<PlaySession> {
    let recorder = target.record_packets.then(|| recorder(target)).flatten();
    log::info!("looking up the server's address");
    let address = address::find_for_join(&target.host, target.explicit_port.then_some(target.port));
    let endpoint = address.endpoint;
    if let Some(recorder) = &recorder {
        recorder.note(&format!(
            "connecting to {}:{}",
            endpoint.host, endpoint.port
        ));
    }
    let options = &ConnectOptions {
        announced: Some(address.announced),
        ..options.clone()
    };
    let log_in = |name: &str, uuid, join: Option<SessionJoin<'_>>| {
        let player = LoginStart {
            name: name.to_owned(),
            uuid,
        };
        let (host, port) = (&endpoint.host, endpoint.port);
        v774::log_in_recorded(host, port, player, join, options, recorder)
    };
    let session = match &target.session {
        Some(session) => {
            let auth = Auth::new(accounts)?;
            let join = |server_hash: &str| match auth.ask_to_join(session, server_hash) {
                Ok(None) => Ok(()),
                Ok(Some(answer)) => Err(refusal(answer)),
                Err(AuthError::Offline) => Err(REFUSALS[2].0.to_owned()),
                Err(error) => Err(error.to_string()),
            };
            let uuid = parse_uuid(&session.uuid).context("the session has an invalid UUID")?;
            log_in(&session.name, uuid, Some(&join))
        }
        None => log_in(&target.name, address::offline_uuid(&target.name), None),
    }
    .with_context(|| failed_configuration(target))?;
    session
        .play_from_login()
        .context(ConnectionEnded("cannot enter the play state".into()))
}

fn recorder(target: &Target) -> Option<Recorder> {
    let Some(path) = recording_file(&target.host, target.port, "-1.21.11") else {
        log::warn!("packet recording could not start: no data folder");
        return None;
    };
    match Recorder::create_for(&path, v774::PROTOCOL, v774::record::MAX_BYTES) {
        Ok(recorder) => {
            log::info!("recording 1.21.11 packets to the recordings folder");
            Some(recorder)
        }
        Err(error) => {
            log::warn!("packet recording could not start: {error}");
            None
        }
    }
}

pub fn run(target: &Target, seconds: u64) -> Result<()> {
    let (options, mut signing) = connect_options(target);
    let mut play = connect(target, &options)?;
    let deadline = Instant::now() + Duration::from_secs(seconds);
    let mut chunks = 0usize;
    let mut result = Ok(());
    while Instant::now() < deadline {
        apply_refresh(&mut play, signing.as_mut());
        match play.next_event(&options) {
            Ok(PlayEvent::Joined(login)) => log::info!(
                "joined 1.21.11: entity {}, view distance {}, game mode {}",
                login.entity_id,
                login.view_distance,
                login.spawn.game_mode
            ),
            Ok(PlayEvent::ChunkBatch(size)) => chunks += usize::try_from(size).unwrap_or(0),
            Ok(PlayEvent::Chat { text, .. }) => log::info!("chat: {text}"),
            Ok(PlayEvent::PlayerChat(chat)) => log::info!("chat: {}", chat.plain_text()),
            Ok(_) => {}
            Err(error) => {
                result = Err(error).context(ConnectionEnded("the 1.21.11 connection ended".into()));
                break;
            }
        }
    }
    log::info!("1.21.11 session finished, {chunks} chunks received");
    play.close();
    result
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use mako_auth::{Secret, SecretBytes};

    use super::*;

    fn certificates(refresh_after_ms: i64, tag: u8) -> PlayerCertificates {
        PlayerCertificates {
            private_key_der: SecretBytes::new(vec![tag; 8]),
            public_key_der: vec![tag; 4],
            signature_v1: vec![1],
            signature_v2: vec![tag, 2],
            expires_at_ms: refresh_after_ms + 10_000,
            refresh_after_ms,
        }
    }

    fn target(host: &str, with_session: bool) -> Target {
        let target = Target::parse(host, "guest").unwrap();
        target.with_session(with_session.then(|| GameSession {
            name: "Steve".into(),
            uuid: "00000000-0000-0000-0000-000000000001".into(),
            access_token: Secret::new("fake-token".into()),
        }))
    }

    fn counting(
        calls: &Arc<AtomicUsize>,
        reply: impl Fn(usize) -> Result<PlayerCertificates, AuthError> + Send + Sync + 'static,
    ) -> Arc<Fetcher> {
        let calls = Arc::clone(calls);
        Arc::new(move |_| reply(calls.fetch_add(1, Ordering::SeqCst)))
    }

    fn wait_for(signing: &mut ChatSigning, now: i64) -> Option<ChatKeys> {
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if let Some(keys) = signing.poll(now, false) {
                return Some(keys);
            }
            signing.pending.as_ref()?;
            std::thread::sleep(Duration::from_millis(5));
        }
        None
    }

    #[test]
    fn loopback_hosts_are_recognised() {
        for host in [
            "localhost",
            "LOCALHOST",
            "127.0.0.1",
            "127.9.9.9",
            "::1",
            "[::1]",
        ] {
            assert!(is_loopback(host), "{host}");
        }
        for host in ["mc.example.com", "192.168.1.5", "8.8.8.8"] {
            assert!(!is_loopback(host), "{host}");
        }
    }

    #[test]
    fn a_session_gets_keys_from_the_fetched_certificates() {
        let calls = Arc::new(AtomicUsize::new(0));
        let fetcher = counting(&calls, |_| Ok(certificates(5_000, 7)));
        let (options, signing) = connect_options_with(&target("mc.example.com", true), fetcher, 0);
        let keys = options.chat_keys.expect("keys");
        assert_eq!(keys.public_key_der, vec![7; 4]);
        assert_eq!(keys.key_signature, vec![7, 2]);
        assert_eq!(keys.expires_at_ms, 15_000);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(signing.expect("refresh").refresh_after_ms, 5_000);
    }

    #[test]
    fn a_failed_fetch_falls_back_to_unsigned_chat_and_retries_later() {
        let calls = Arc::new(AtomicUsize::new(0));
        let fetcher = counting(&calls, |_| Err(AuthError::Offline));
        let (options, signing) =
            connect_options_with(&target("mc.example.com", true), fetcher, 1_000);
        assert!(options.chat_keys.is_none());
        assert_eq!(
            signing.expect("refresh").refresh_after_ms,
            1_000 + RETRY_AFTER_FAILURE_MS
        );
    }

    #[test]
    fn offline_targets_never_fetch_and_loopback_ones_not_before_the_login() {
        let calls = Arc::new(AtomicUsize::new(0));
        for (target, signs) in [
            (target("mc.example.com", false), false),
            (target("127.0.0.1:25565", true), true),
            (target("localhost", true), true),
        ] {
            let fetcher = counting(&calls, |_| Ok(certificates(5_000, 7)));
            let (options, signing) = connect_options_with(&target, fetcher, 0);
            assert!(options.chat_keys.is_none());
            assert_eq!(signing.is_some(), signs);
        }
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    /// The answers of the session service in `online_session_*` and the texts of the real client's
    /// screens (runs 52334062956 and 52336594055), and `transfer_unknown_name`.
    #[test]
    fn a_failed_join_says_what_the_real_client_says() {
        const INVALID: &str = "Invalid session (Try restarting your game and the launcher)";
        const DISABLED: &str =
            "Multiplayer is disabled. Please check your Microsoft account settings.";
        const DOWN: &str =
            "The authentication servers are currently not reachable. Please try again.";
        let none = HashMap::new();
        let text = |error: mako_protocol::Error, language: &HashMap<String, String>| {
            failure_text(&anyhow::Error::new(error).context("x"), "h:1", language)
        };
        let refused = |status: u16, body: &str| {
            mako_protocol::Error::SessionJoin(refusal(JoinRefusal::new(status, body.as_bytes())))
        };
        for (status, body, real) in [
            (403, r#"{"error":"ForbiddenOperationException"}"#, INVALID),
            (
                403,
                r#"{"error":"InsufficientPrivilegesException"}"#,
                DISABLED,
            ),
            (
                403,
                r#"{"error":"UserBannedException"}"#,
                "UserBannedException",
            ),
            (401, r#"{"error":"UNAUTHORIZED"}"#, INVALID),
            (503, r#"{"error":"SERVICE_UNAVAILABLE"}"#, DOWN),
            (
                429,
                r#"{"error":"TooManyRequestsException"}"#,
                "TooManyRequestsException",
            ),
            (
                403,
                r#"{"error":"ForbiddenOperationException","errorMessage":"UserBannedException"}"#,
                INVALID,
            ),
            (
                403,
                r#"{"error":"UserBannedException","errorMessage":"The user is banned"}"#,
                "The user is banned",
            ),
            (
                403,
                r#"{"error":"ForbiddenOperationException","errorMessage":"Invalid token"}"#,
                INVALID,
            ),
            (
                403,
                r#"{"error":"InsufficientPrivilegesException","errorMessage":"Insufficient privileges"}"#,
                DISABLED,
            ),
            (403, "null", "Status: 403"),
            (
                429,
                r#"{"error":"TooManyRequestsException","errorMessage":"The client has sent too many requests within a certain amount of time"}"#,
                "The client has sent too many requests within a certain amount of time",
            ),
            (429, "null", "Status: 429"),
            (500, r#"{"error":"INTERNAL_SERVER_ERROR"}"#, DOWN),
            (500, "null", DOWN),
            (404, r#"{"error":"NOT_FOUND"}"#, "NOT_FOUND"),
        ] {
            let ours = text(refused(status, body), &none);
            assert_eq!(ours, format!("Failed to log in: {real}"), "{status} {body}");
        }
        let unknown = || mako_protocol::Error::Connect("nowhere.mako.test:25565".into());
        assert_eq!(text(unknown(), &none), "Unknown host");
        let language = HashMap::from([
            ("disconnect.unknownHost".into(), "Unbekannter Host".into()),
            ("disconnect.loginFailedInfo".into(), "Fehler: %s".into()),
        ]);
        assert_eq!(text(unknown(), &language), "Unbekannter Host");
        assert_eq!(text(refused(429, "null"), &language), "Fehler: Status: 429");
    }

    /// A ban of a vanilla server, and one a plugin wrote with a colour of its own.
    #[test]
    fn a_kick_keeps_its_colours_lines_and_arguments_in_the_players_language() {
        let language = HashMap::from([(
            "multiplayer.disconnect.banned.reason".to_owned(),
            "Du bist gesperrt.\nGrund: %s".to_owned(),
        )]);
        let ban = r#"{"translate":"multiplayer.disconnect.banned.reason","with":["Testing"]}"#;
        assert_eq!(
            plain_reason(ban, &language),
            "Du bist gesperrt.\nGrund: Testing"
        );
        let shut = r#"{"translate":"multiplayer.disconnect.server_shutdown"}"#;
        assert_eq!(plain_reason(shut, &HashMap::new()), "Server closed");
        assert_eq!(plain_reason("§cNo\nentry", &language), "No\nentry");

        let styled =
            r##"{"text":"Kicked: ","color":"red","extra":[{"text":"a\nb","color":"#12ab34"}]}"##;
        for error in [
            mako_protocol::Error::Kicked(styled.into()),
            mako_protocol::Error::LoginDisconnected(styled.into()),
        ] {
            let page = failure_text(&anyhow::Error::new(error).context("x"), "h:1", &language);
            let drawn = crate::chat::parse(&page, &crate::chat::Translations::default());
            let drawn: Vec<_> = drawn.iter().map(|s| (s.text.as_str(), s.color)).collect();
            let [red, own] = [0xff5555, 0x12ab34].map(mako_render::rgb);
            assert_eq!(drawn, [("Kicked: ", red), ("a\nb", own)]);
        }
    }

    #[test]
    fn nothing_is_fetched_before_the_refresh_time() {
        let calls = Arc::new(AtomicUsize::new(0));
        let fetcher = counting(&calls, |_| Ok(certificates(9_000, 3)));
        let (_, signing) = connect_options_with(&target("mc.example.com", true), fetcher, 0);
        let mut signing = signing.unwrap();
        assert!(signing.poll(4_999, false).is_none());
        assert!(signing.pending.is_none());
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_due_refresh_runs_once_and_delivers_new_keys() {
        let calls = Arc::new(AtomicUsize::new(0));
        let fetcher = counting(&calls, |call| {
            Ok(certificates(
                if call == 0 { 100 } else { 900_000 },
                call as u8,
            ))
        });
        let (_, signing) = connect_options_with(&target("mc.example.com", true), fetcher, 0);
        let mut signing = signing.unwrap();
        assert!(signing.poll(200, false).is_none());
        assert!(signing.pending.is_some());
        let keys = wait_for(&mut signing, 200).expect("new keys");
        assert_eq!(keys.public_key_der, vec![1; 4]);
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert_eq!(signing.refresh_after_ms, 900_000);
        assert!(signing.poll(300, false).is_none());
        assert!(signing.pending.is_none());
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn expired_keys_refresh_before_the_refresh_time() {
        let calls = Arc::new(AtomicUsize::new(0));
        let fetcher = counting(&calls, |_| Ok(certificates(900_000, 4)));
        let (_, signing) = connect_options_with(&target("mc.example.com", true), fetcher, 0);
        let mut signing = signing.unwrap();
        assert!(signing.poll(10, true).is_none());
        assert!(signing.pending.is_some());
        assert!(wait_for(&mut signing, 10).is_some());
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn a_failed_refresh_keeps_the_old_state_and_backs_off() {
        let calls = Arc::new(AtomicUsize::new(0));
        let fetcher = counting(&calls, |call| {
            if call == 0 {
                Ok(certificates(100, 1))
            } else {
                Err(AuthError::Offline)
            }
        });
        let (_, signing) = connect_options_with(&target("mc.example.com", true), fetcher, 0);
        let mut signing = signing.unwrap();
        assert!(signing.poll(200, false).is_none());
        assert!(wait_for(&mut signing, 200).is_none());
        assert!(signing.pending.is_none());
        assert_eq!(signing.refresh_after_ms, 200 + RETRY_AFTER_FAILURE_MS);
        assert!(signing.poll(201, false).is_none());
        assert!(signing.pending.is_none());
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }
}
