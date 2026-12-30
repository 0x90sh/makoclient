use std::borrow::Cow;
use std::io::Write;

use super::configuration::{clientbound as config_cb, serverbound as config_sb};
use super::debug::clientbound as debug_cb;
use super::entities::clientbound as entity_cb;
use super::entities::serverbound as entity_sb;
use super::hud::clientbound as hud_cb;
use super::hud::serverbound as hud_sb;
use super::login::{
    CookieRequest, CookieResponse, EncryptionRequest, LoginAcknowledged, LoginPluginRequest,
    LoginPluginResponse, LoginStart, LoginSuccess, ProfileProperty,
};
use super::nbt::Nbt;
use super::play::clientbound as play_cb;
use super::play::serverbound as play_sb;
use super::screens::clientbound as screens_cb;
use crate::error::Result;
use crate::frame::FrameCodec;
use crate::packet::{LoginDisconnect, Packet, SetCompression, packet_id};
use crate::recording::{Content, Direction, RecordSink, State};
use crate::status;

pub const MAX_BYTES: u64 = 256 * 1024 * 1024;

pub(crate) const BRAND_CHANNEL: &str = "minecraft:brand";

/// Packets of the play state that leave their id: that one went out says how a server's question
/// was answered. What the player typed leaves nothing, not even when.
const TRACED_OUTGOING: [i32; 4] = [
    play_sb::CookieResponse::ID,
    play_sb::PluginMessage::ID,
    hud_sb::ChatSessionUpdate::ID,
    super::screens::serverbound::CustomClickAction::ID,
];

pub fn keeps_outgoing(payload: &[u8]) -> bool {
    packet_id(payload).is_ok_and(|id| {
        [
            play_sb::ConfirmTeleport::ID,
            play_sb::ChunkBatchReceived::ID,
            play_sb::ClientTickEnd::ID,
            play_sb::AcknowledgeConfiguration::ID,
            play_sb::PlayerLoaded::ID,
            play_sb::KeepAlive::ID,
            play_sb::Pong::ID,
            play_sb::ClientCommand::ID,
            play_sb::MovePlayerPos::ID,
            play_sb::MovePlayerPosRot::ID,
            play_sb::MovePlayerRot::ID,
            play_sb::MovePlayerStatusOnly::ID,
            play_sb::PlayerAbilities::ID,
            play_sb::PlayerInput::ID,
            play_sb::SetHeldSlot::ID,
            play_sb::SwingArm::ID,
            play_sb::MoveVehicle::ID,
            play_sb::SteerBoat::ID,
            play_sb::ResourcePackResponse::ID,
            entity_sb::ContainerClick::ID,
            entity_sb::CloseContainer::ID,
            entity_sb::Interact::ID,
            entity_sb::PlayerAction::ID,
            entity_sb::PlayerCommand::ID,
            entity_sb::UseItemOn::ID,
            entity_sb::UseItem::ID,
            hud_sb::ClientInformation::ID,
        ]
        .contains(&id)
    })
}

pub fn kept_incoming(payload: &[u8]) -> Option<Cow<'_, [u8]>> {
    let id = packet_id(payload).ok()?;
    let private = [
        hud_cb::PlayerChat::ID,
        hud_cb::DisguisedChat::ID,
        hud_cb::DeleteChat::ID,
        hud_cb::ChatSuggestions::ID,
        hud_cb::CommandCompletions::ID,
        play_cb::SystemChat::ID,
        play_cb::CookieRequest::ID,
        play_cb::StoreCookie::ID,
        play_cb::Transfer::ID,
        play_cb::PluginMessage::ID,
        play_cb::ResourcePackPush::ID,
        screens_cb::ShowDialog::ID,
        debug_cb::CustomReportDetails::ID,
    ];
    if private.contains(&id) {
        return None;
    }
    if id == play_cb::Disconnect::ID {
        let reason = public_reason(&play_cb::Disconnect::decode(payload).ok()?.reason);
        return play_cb::Disconnect { reason }.encode().ok().map(Cow::Owned);
    }
    if id != entity_cb::PlayerInfoUpdate::ID {
        return Some(Cow::Borrowed(payload));
    }
    let mut update = entity_cb::PlayerInfoUpdate::decode(payload).ok()?;
    for entry in &mut update.entries {
        entry.chat_session = None;
        unsign(&mut entry.properties);
    }
    update.encode().ok().map(Cow::Owned)
}

fn unsign(properties: &mut [ProfileProperty]) {
    for property in properties {
        property.signature = None;
    }
}

fn is_link(word: &str) -> Option<usize> {
    let host = word.find("://").map_or(0, |at| at + 3);
    let end = host + word[host..].find(['/', '?', '#'])?;
    word[host..end].contains('.').then_some(end)
}

/// The bytes of `text` from `at` on that `belongs` holds for.
fn run(text: &str, at: usize, belongs: impl Fn(u8) -> bool) -> &str {
    let len = text[at..].bytes().take_while(|&b| belongs(b)).count();
    &text[at..at + len]
}

/// The words of a server without what a kick can tell about the player: internet addresses, and
/// what follows the host of a link (a ban or a verification page).
pub fn public_text(text: &str) -> String {
    let ends = |c: char| c.is_whitespace() || "\"'<>()[]{}\\,".contains(c);
    let mut plain = String::with_capacity(text.len());
    for word in text.split_inclusive(ends) {
        let body = word.trim_end_matches(ends);
        plain.push_str(is_link(body).map_or(body, |end| &body[..end]));
        plain.push_str(&word[body.len()..]);
    }
    let mut out = String::with_capacity(plain.len());
    let mut at = 0;
    while let Some(next) = plain[at..].chars().next() {
        let dotted = run(&plain, at, |b| b.is_ascii_digit() || b == b'.');
        let colons = run(&plain, at, |b| b.is_ascii_hexdigit() || b == b':');
        let groups = |run: &str, by: char| run.split(by).filter(|part| !part.is_empty()).count();
        let address = if groups(dotted, '.') >= 4 {
            dotted
        } else if colons.contains("::") || groups(colons, ':') >= 4 {
            colons
        } else {
            ""
        };
        if address.is_empty() {
            out.push(next);
            at += next.len_utf8();
        } else {
            out.push_str("<address>");
            at += address.len();
        }
    }
    out
}

fn public_reason(reason: &Nbt) -> Nbt {
    Nbt::String(public_text(&reason.plain_text()))
}

fn login_incoming(id: i32, payload: &[u8]) -> Result<Option<Vec<u8>>> {
    match id {
        LoginDisconnect::ID => LoginDisconnect {
            reason: public_text(&LoginDisconnect::decode(payload)?.reason),
        }
        .encode(),
        EncryptionRequest::ID => {
            let mut request = EncryptionRequest::decode(payload)?;
            request.verify_token.fill(0);
            request.encode()
        }
        LoginSuccess::ID => {
            let mut success = LoginSuccess::decode(payload)?;
            unsign(&mut success.properties);
            success.encode()
        }
        LoginPluginRequest::ID => {
            let mut request = LoginPluginRequest::decode(payload)?;
            request.data.fill(0);
            request.encode()
        }
        SetCompression::ID | <CookieRequest as Packet>::ID => Ok(payload.to_vec()),
        _ => return Ok(None),
    }
    .map(Some)
}

fn blank_cookie(mut cookie: CookieResponse) -> CookieResponse {
    if let Some(value) = &mut cookie.value {
        value.fill(0);
    }
    cookie
}

fn login_outgoing(id: i32, payload: &[u8]) -> Result<Option<Vec<u8>>> {
    match id {
        <CookieResponse as Packet>::ID => blank_cookie(CookieResponse::decode(payload)?).encode(),
        LoginPluginResponse::ID => {
            let mut response = LoginPluginResponse::decode(payload)?;
            if let Some(data) = &mut response.data {
                data.fill(0);
            }
            response.encode()
        }
        LoginStart::ID | LoginAcknowledged::ID => Ok(payload.to_vec()),
        _ => return Ok(None),
    }
    .map(Some)
}

fn configuration_incoming(id: i32, payload: &[u8]) -> Result<Option<Vec<u8>>> {
    match id {
        config_cb::PluginMessage::ID => {
            let mut message = config_cb::PluginMessage::decode(payload)?;
            if message.channel != BRAND_CHANNEL {
                message.data.fill(0);
            }
            message.encode()
        }
        config_cb::Disconnect::ID => {
            let reason = public_reason(&config_cb::Disconnect::decode(payload)?.reason);
            config_cb::Disconnect { reason }.encode()
        }
        config_cb::AddResourcePack::ID => {
            let mut pack = config_cb::AddResourcePack::decode(payload)?;
            if let Some(end) = is_link(&pack.url) {
                pack.url.truncate(end);
            }
            pack.prompt = None;
            pack.encode()
        }
        config_cb::StoreCookie::ID => {
            let mut cookie = config_cb::StoreCookie::decode(payload)?;
            cookie.value.fill(0);
            cookie.encode()
        }
        config_cb::CookieRequest::ID
        | config_cb::FinishConfiguration::ID
        | config_cb::KeepAlive::ID
        | config_cb::Ping::ID
        | config_cb::ResetChat::ID
        | config_cb::RegistryData::ID
        | config_cb::RemoveResourcePack::ID
        | config_cb::Transfer::ID
        | config_cb::FeatureFlags::ID
        | config_cb::UpdateTags::ID
        | config_cb::KnownPacks::ID
        | config_cb::ClearDialog::ID => Ok(payload.to_vec()),
        _ => return Ok(None),
    }
    .map(Some)
}

fn configuration_outgoing(id: i32, payload: &[u8]) -> Result<Option<Vec<u8>>> {
    match id {
        config_sb::CookieResponse::ID => {
            let cookie = config_sb::CookieResponse::decode(payload)?.0;
            config_sb::CookieResponse(blank_cookie(cookie)).encode()
        }
        config_sb::PluginMessage::ID => {
            let mut message = config_sb::PluginMessage::decode(payload)?;
            if message.channel != BRAND_CHANNEL {
                message.data.fill(0);
            }
            message.encode()
        }
        config_sb::ClientInformation::ID
        | config_sb::AcknowledgeFinishConfiguration::ID
        | config_sb::KeepAlive::ID
        | config_sb::Pong::ID
        | config_sb::ResourcePackResponse::ID
        | config_sb::KnownPacks::ID
        | config_sb::AcceptCodeOfConduct::ID => Ok(payload.to_vec()),
        _ => return Ok(None),
    }
    .map(Some)
}

/// What a recording keeps of a packet before the play state, with every secret as zeros of the
/// same length. None for a packet of which only the id is kept: a new one has to be allowed here.
pub fn kept_before_play(state: State, direction: Direction, payload: &[u8]) -> Option<Vec<u8>> {
    let id = packet_id(payload).ok()?;
    match (state, direction) {
        (State::Handshake, Direction::ClientToServer) => Ok(Some(payload.to_vec())),
        (State::Login, Direction::ServerToClient) => login_incoming(id, payload),
        (State::Login, Direction::ClientToServer) => login_outgoing(id, payload),
        (State::Configuration, Direction::ServerToClient) => configuration_incoming(id, payload),
        (State::Configuration, Direction::ClientToServer) => configuration_outgoing(id, payload),
        _ => Ok(None),
    }
    .ok()
    .flatten()
}

fn trace(sink: &RecordSink, state: State, direction: Direction, payload: &[u8]) {
    if let Ok(id) = packet_id(payload) {
        let mut only_id = Vec::new();
        crate::codec::write_var_int(&mut only_id, id);
        sink.record_in(state, direction, Content::LeftOut, &only_id);
    }
}

/// Records a packet before the play state.
pub(crate) fn early(tap: Option<&RecordSink>, state: State, direction: Direction, payload: &[u8]) {
    let Some(sink) = tap else {
        return;
    };
    match kept_before_play(state, direction, payload) {
        Some(kept) => sink.record_in(state, direction, Content::Packet, &kept),
        None => trace(sink, state, direction, payload),
    }
}

/// A line of the client's own in the recording, for a state it happened in.
pub(crate) fn note(tap: Option<&RecordSink>, state: State, text: &str) {
    if let Some(sink) = tap {
        let text = public_text(text);
        let from = Direction::ClientToServer;
        sink.record_in(state, from, Content::Note, text.as_bytes());
    }
}

pub(crate) fn incoming(sink: &RecordSink, payload: &[u8]) {
    match kept_incoming(payload) {
        Some(kept) => sink.record(Direction::ServerToClient, &kept),
        None => trace(sink, State::Play, Direction::ServerToClient, payload),
    }
}

pub(crate) fn send_early<P: Packet, W: Write>(
    tap: Option<&RecordSink>,
    state: State,
    stream: &mut W,
    codec: &FrameCodec,
    packet: &P,
) -> Result<()> {
    if tap.is_some() {
        early(tap, state, Direction::ClientToServer, &packet.encode()?);
    }
    status::send(stream, codec, packet)
}

pub(crate) fn send_tapped<P: Packet, W: Write>(
    tap: Option<&RecordSink>,
    stream: &mut W,
    codec: &FrameCodec,
    packet: &P,
) -> Result<()> {
    if let Some(sink) = tap {
        let payload = packet.encode()?;
        if keeps_outgoing(&payload) {
            sink.record(Direction::ClientToServer, &payload);
        } else if TRACED_OUTGOING.contains(&P::ID) {
            trace(sink, State::Play, Direction::ClientToServer, &payload);
        }
    }
    status::send(stream, codec, packet)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::fs::File;

    use super::*;
    use crate::recording::{Recorder, RecordingReader};
    use crate::v774::PROTOCOL;
    use crate::v774::login::ProfileProperty;

    fn only_id(id: i32) -> Vec<u8> {
        let mut payload = Vec::new();
        crate::codec::write_var_int(&mut payload, id);
        payload.extend_from_slice(b"secret");
        payload
    }

    fn info_update() -> entity_cb::PlayerInfoUpdate {
        entity_cb::PlayerInfoUpdate {
            actions: entity_cb::ACTION_ADD_PLAYER | entity_cb::ACTION_INITIALIZE_CHAT,
            entries: vec![entity_cb::PlayerInfoEntry {
                uuid: 7,
                name: Some("Steve".into()),
                properties: vec![ProfileProperty {
                    name: "textures".into(),
                    value: "skin".into(),
                    signature: Some("SIGNATURE".into()),
                }],
                chat_session: Some(Some(entity_cb::ChatSessionData {
                    uuid: 9,
                    expire_time: 1,
                    key_bytes: b"KEYBYTES".to_vec(),
                    key_signature: b"KEYSIGNATURE".to_vec(),
                })),
                ..entity_cb::PlayerInfoEntry::default()
            }],
        }
    }

    #[test]
    fn chat_cookies_transfer_and_custom_payloads_are_left_out() {
        for id in [
            hud_cb::PlayerChat::ID,
            hud_cb::DisguisedChat::ID,
            hud_cb::DeleteChat::ID,
            play_cb::SystemChat::ID,
            play_cb::CookieRequest::ID,
            play_cb::StoreCookie::ID,
            play_cb::Transfer::ID,
            play_cb::PluginMessage::ID,
            screens_cb::ShowDialog::ID,
        ] {
            assert!(kept_incoming(&only_id(id)).is_none(), "{id:#x}");
        }
        for id in [
            hud_sb::ChatMessage::ID,
            hud_sb::ChatCommandSigned::ID,
            hud_sb::ChatSessionUpdate::ID,
            hud_sb::ChatAck::ID,
            hud_sb::TabComplete::ID,
            play_sb::ChatCommand::ID,
            play_sb::CookieResponse::ID,
            play_sb::PluginMessage::ID,
            play_sb::EditBook::ID,
            play_sb::NameItem::ID,
            play_sb::SignUpdate::ID,
            crate::v774::screens::serverbound::CustomClickAction::ID,
        ] {
            assert!(!keeps_outgoing(&only_id(id)), "{id:#x}");
        }
        assert!(keeps_outgoing(&only_id(play_sb::MovePlayerPosRot::ID)));
        assert!(!keeps_outgoing(&[]));
        assert!(kept_incoming(&[]).is_none());
    }

    fn has(bytes: &[u8], secret: &[u8]) -> bool {
        bytes.windows(secret.len()).any(|w| w == secret)
    }

    fn login_in<P: Packet>(packet: &P) -> Option<Vec<u8>> {
        let payload = packet.encode().unwrap();
        kept_before_play(State::Login, Direction::ServerToClient, &payload)
    }

    fn configuration_in<P: Packet>(packet: &P) -> Option<Vec<u8>> {
        let payload = packet.encode().unwrap();
        kept_before_play(State::Configuration, Direction::ServerToClient, &payload)
    }

    #[test]
    fn no_secret_of_the_login_is_kept() {
        let kept = login_in(&EncryptionRequest {
            server_id: String::new(),
            public_key: vec![1, 2, 3],
            verify_token: b"VERIFY".to_vec(),
            should_authenticate: true,
        });
        let request = EncryptionRequest::decode(&kept.unwrap()).unwrap();
        assert_eq!(request.public_key, [1, 2, 3]);
        assert_eq!(request.verify_token, [0; 6]);
        assert!(request.should_authenticate);

        let kept = login_in(&LoginPluginRequest {
            message_id: 3,
            channel: "velocity:player_info".into(),
            data: b"SECRET".to_vec(),
        });
        let request = LoginPluginRequest::decode(&kept.unwrap()).unwrap();
        assert_eq!(request.message_id, 3);
        assert_eq!(request.channel, "velocity:player_info");
        assert_eq!(request.data, [0; 6]);

        let kept = login_in(&LoginSuccess {
            uuid: 5,
            name: "Steve".into(),
            properties: info_update().entries.remove(0).properties,
        });
        let success = LoginSuccess::decode(&kept.unwrap()).unwrap();
        assert_eq!(success.properties[0].signature, None);

        let cookie = CookieResponse {
            key: "a:b".into(),
            value: Some(b"COOKIE".to_vec()),
        };
        let out = |state, payload: Vec<u8>| {
            kept_before_play(state, Direction::ClientToServer, &payload).unwrap()
        };
        let kept = out(State::Login, cookie.encode().unwrap());
        assert_eq!(
            CookieResponse::decode(&kept).unwrap().value,
            Some(vec![0; 6])
        );
        let cookie = config_sb::CookieResponse(cookie);
        let kept = out(State::Configuration, cookie.encode().unwrap());
        assert!(has(&kept, b"a:b") && !has(&kept, b"COOKIE"));
        let encryption = [&[1][..], b"SHARED SECRET"].concat();
        let kept = kept_before_play(State::Login, Direction::ClientToServer, &encryption);
        assert_eq!(kept, None);
    }

    #[test]
    fn no_secret_of_the_configuration_is_kept() {
        let kept = configuration_in(&config_cb::StoreCookie {
            key: "a:b".into(),
            value: b"COOKIE".to_vec(),
        });
        assert!(has(kept.as_deref().unwrap(), b"a:b"));
        assert!(!has(&kept.unwrap(), b"COOKIE"));

        let message = |channel: &str| config_cb::PluginMessage {
            channel: channel.into(),
            data: b"PAYLOAD".to_vec(),
        };
        assert!(has(
            &configuration_in(&message(BRAND_CHANNEL)).unwrap(),
            b"PAYLOAD"
        ));
        let kept = configuration_in(&message("bot:check")).unwrap();
        assert!(has(&kept, b"bot:check") && !has(&kept, b"PAYLOAD"));

        let kept = configuration_in(&config_cb::AddResourcePack {
            uuid: 1,
            url: "https://packs.example.com/for/TOKEN?name=Steve".into(),
            hash: "00".into(),
            forced: true,
            prompt: Some(Nbt::String("PROMPT".into())),
        });
        let pack = config_cb::AddResourcePack::decode(&kept.unwrap()).unwrap();
        assert_eq!(pack.url, "https://packs.example.com");
        assert_eq!((pack.forced, pack.prompt), (true, None));

        for payload in [
            only_id(config_cb::ShowDialog::ID),
            only_id(config_cb::CodeOfConduct::ID),
            only_id(config_cb::CUSTOM_REPORT_DETAILS),
            only_id(config_cb::SERVER_LINKS),
            only_id(0x55),
        ] {
            let state = State::Configuration;
            let kept = kept_before_play(state, Direction::ServerToClient, &payload);
            assert_eq!(kept, None);
        }
        let click = only_id(crate::v774::screens::serverbound::CONFIG_CUSTOM_CLICK_ID);
        let kept = kept_before_play(State::Configuration, Direction::ClientToServer, &click);
        assert_eq!(kept, None);
    }

    #[test]
    fn a_kick_keeps_its_words_but_no_address_and_no_link() {
        for (text, kept) in [
            (
                "Your request was flagged by our security system",
                "Your request was flagged by our security system",
            ),
            ("\u{a7}cBanned: 203.0.113.9!", "\u{a7}cBanned: <address>!"),
            ("from 203.0.113.9:51234 now", "from <address>:51234 now"),
            ("2001:db8::7 is a proxy", "<address> is a proxy"),
            (
                r#"{"text":"\u00a7c203.0.113.9","extra":["x"]}"#,
                r#"{"text":"\u00a7c<address>","extra":["x"]}"#,
            ),
            (
                "go to https://verify.example.com/u/TOKEN?id=7 first",
                "go to https://verify.example.com first",
            ),
            (
                "discord.gg/abc or 1/2 at 12:30:45",
                "discord.gg or 1/2 at 12:30:45",
            ),
            (
                "Outdated client! Please use 1.21.11",
                "Outdated client! Please use 1.21.11",
            ),
        ] {
            assert_eq!(public_text(text), kept);
        }
        let reason = Nbt::String("no 203.0.113.9".into());
        let play = play_cb::Disconnect {
            reason: reason.clone(),
        }
        .encode()
        .unwrap();
        assert!(!has(&kept_incoming(&play).unwrap(), b"203.0"));
        let configuration = configuration_in(&config_cb::Disconnect { reason });
        assert!(!has(&configuration.unwrap(), b"203.0"));
    }

    #[test]
    fn player_info_loses_chat_keys_and_signatures() {
        let payload = info_update().encode().unwrap();
        let kept = kept_incoming(&payload).unwrap();
        for secret in [&b"SIGNATURE"[..], b"KEYBYTES", b"KEYSIGNATURE"] {
            assert!(!kept.windows(secret.len()).any(|w| w == secret));
        }
        let read = entity_cb::PlayerInfoUpdate::decode(&kept).unwrap();
        assert_eq!(read.entries[0].name.as_deref(), Some("Steve"));
        assert_eq!(read.entries[0].properties[0].value, "skin");
        assert!(kept_incoming(&payload[..payload.len() - 1]).is_none());
    }

    #[test]
    fn a_recording_holds_both_directions_without_the_secrets() {
        let dir = std::env::temp_dir().join(format!("mako-rec-774-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("a.makorec");
        let recorder = Recorder::create_for(&path, PROTOCOL, MAX_BYTES).unwrap();
        let sink = recorder.sink();
        let codec = FrameCodec::new();
        let mut wire = Vec::new();
        incoming(&sink, &only_id(play_cb::SystemChat::ID));
        incoming(&sink, &only_id(play_cb::KeepAlive::ID));
        send_tapped(
            Some(&sink),
            &mut wire,
            &codec,
            &play_sb::ChatCommand {
                command: "login hunter2".into(),
            },
        )
        .unwrap();
        send_tapped(Some(&sink), &mut wire, &codec, &play_sb::ClientTickEnd).unwrap();
        assert!(!wire.is_empty());
        drop(recorder);
        let mut reader =
            RecordingReader::for_protocol(File::open(&path).unwrap(), PROTOCOL).unwrap();
        let mut read = Vec::new();
        while let Some(record) = reader.next_record().unwrap() {
            assert_eq!(record.state, State::Play);
            read.push((record.direction, record.content, record.payload));
        }
        let (from, to) = (Direction::ServerToClient, Direction::ClientToServer);
        assert_eq!(
            read,
            vec![
                (from, Content::LeftOut, vec![play_cb::SystemChat::ID as u8]),
                (from, Content::Packet, only_id(play_cb::KeepAlive::ID)),
                (to, Content::Packet, vec![play_sb::ClientTickEnd::ID as u8]),
            ]
        );
        let _ = std::fs::remove_dir_all(dir);
    }
}
