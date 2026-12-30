use std::io::{self, BufRead, Write};
use std::time::Duration;

use mako_protocol::v774::login::{MAX_PROFILE_PROPERTIES, ProfileProperty};
use reqwest::{StatusCode, Url};
use serde::{Deserialize, Serialize};
use serde_json::json;
use thiserror::Error;
use zeroize::Zeroizing;

use crate::{Account, Auth, AuthError, Secret, valid_name, valid_token, valid_uuid};

pub const MAX_HANDOFF_BYTES: usize = 32 * 1024;
const SESSION: &str = "the Mojang session server";
/// How long the real 1.21.11 host waits for the session service (`1.21.11-lan-guests`).
const JOINED_TIMEOUT: Duration = Duration::from_secs(5);
/// The longest value and signature that fit into the packets which hand them on.
const MAX_PROPERTY_VALUE: usize = 32_767;
const MAX_PROPERTY_SIGNATURE: usize = 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GameSession {
    pub name: String,
    pub uuid: String,
    pub access_token: Secret,
}

#[derive(Debug, Error)]
pub enum HandoffError {
    #[error("could not read the session from the launcher: {0}")]
    Io(#[from] io::Error),
    #[error("the session from the launcher is too large")]
    TooLarge,
    #[error("the session from the launcher is not valid")]
    Invalid,
}

/// The answer of the session service that keeps a player off a server.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct JoinRefusal {
    #[serde(skip)]
    pub status: u16,
    pub error: String,
    #[serde(rename = "errorMessage")]
    pub message: Option<String>,
}

impl JoinRefusal {
    /// An answer that is not the usual JSON leaves only its status.
    pub fn new(status: u16, body: &[u8]) -> Self {
        Self {
            status,
            ..serde_json::from_slice(body).unwrap_or_default()
        }
    }
}

impl From<JoinRefusal> for AuthError {
    fn from(refusal: JoinRefusal) -> Self {
        match (refusal.status, refusal.error.as_str()) {
            (401 | 403, "InsufficientPrivilegesException") => Self::MultiplayerDisabled,
            (401 | 403, "UserBannedException") => Self::Banned,
            (401 | 403, _) => Self::InvalidSession,
            (429, _) => Self::RateLimited,
            (status, _) => Self::Status {
                service: SESSION,
                status,
            },
        }
    }
}

/// The account behind a player who joins a world of ours.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JoinedPlayer {
    pub uuid: u128,
    /// The skin, signed by Mojang.
    pub properties: Vec<ProfileProperty>,
}

#[derive(Deserialize)]
struct JoinedReply {
    id: String,
    #[serde(default)]
    properties: Vec<JoinedProperty>,
}

#[derive(Deserialize)]
struct JoinedProperty {
    name: String,
    value: String,
    signature: Option<String>,
}

impl JoinedReply {
    fn player(self) -> Option<JoinedPlayer> {
        let uuid = valid_uuid(&self.id).then(|| u128::from_str_radix(&self.id, 16).ok())??;
        let fits = |property: &JoinedProperty| {
            property.name == "textures"
                && property.value.len() <= MAX_PROPERTY_VALUE
                && property.signature.as_ref().map_or(0, String::len) <= MAX_PROPERTY_SIGNATURE
        };
        let properties = self
            .properties
            .into_iter()
            .filter(fits)
            .take(MAX_PROFILE_PROPERTIES)
            .map(|property| ProfileProperty {
                name: property.name,
                value: property.value,
                signature: property.signature,
            })
            .collect();
        Some(JoinedPlayer { uuid, properties })
    }
}

impl GameSession {
    pub fn from_account(account: &Account) -> Self {
        Self {
            name: account.profile.name.clone(),
            uuid: account.profile.uuid.clone(),
            access_token: account.minecraft_token.clone(),
        }
    }

    pub fn is_valid(&self) -> bool {
        valid_name(&self.name) && valid_uuid(&self.uuid) && valid_token(self.access_token.expose())
    }

    pub fn write_to(&self, mut out: impl Write) -> io::Result<()> {
        let mut line = Zeroizing::new(serde_json::to_vec(self).map_err(io::Error::other)?);
        line.push(b'\n');
        out.write_all(&line)?;
        out.flush()
    }

    pub fn read_from(input: &mut impl BufRead) -> Result<Self, HandoffError> {
        let bytes = crate::channel::next_line(input)?.ok_or(HandoffError::Invalid)?;
        let line = bytes.strip_suffix(b"\n").unwrap_or(&bytes);
        let session: Self = serde_json::from_slice(line).map_err(|_| HandoffError::Invalid)?;
        if !session.is_valid() {
            return Err(HandoffError::Invalid);
        }
        Ok(session)
    }
}

impl Auth {
    pub fn join_server(&self, session: &GameSession, server_hash: &str) -> Result<(), AuthError> {
        match self.ask_to_join(session, server_hash)? {
            Some(refusal) => Err(refusal.into()),
            None => Ok(()),
        }
    }

    /// Tells the session service which server the player joins, and gives its refusal as it came.
    pub fn ask_to_join(
        &self,
        session: &GameSession,
        server_hash: &str,
    ) -> Result<Option<JoinRefusal>, AuthError> {
        let body = json!({
            "accessToken": session.access_token.expose(),
            "selectedProfile": session.uuid,
            "serverId": server_hash,
        });
        let reply = self.send(self.http().post(&self.endpoints().session_join).json(&body))?;
        Ok((!reply.status.is_success())
            .then(|| JoinRefusal::new(reply.status.as_u16(), &reply.body)))
    }

    /// What a server tells its players about an account: the skin, signed by Mojang. Every client may
    /// read it, so it needs no token. Empty for an account without a skin of its own.
    pub fn signed_profile(&self, uuid: &str) -> Result<Vec<ProfileProperty>, AuthError> {
        if !valid_uuid(uuid) {
            return Err(AuthError::Unexpected(SESSION));
        }
        let url = format!("{}{uuid}?unsigned=false", self.endpoints().session_profile);
        let reply = self.send(self.http().get(url).timeout(JOINED_TIMEOUT))?;
        match reply.status {
            StatusCode::NO_CONTENT => Ok(Vec::new()),
            StatusCode::OK => reply
                .json::<JoinedReply>(SESSION)?
                .player()
                .map(|player| player.properties)
                .ok_or(AuthError::Unexpected(SESSION)),
            status => Err(AuthError::Status {
                service: SESSION,
                status: status.as_u16(),
            }),
        }
    }

    /// Asks the session service which account joined a server of ours as `name`. `None`: no account
    /// of that name told it that it joins `server_hash`.
    pub fn who_joined(
        &self,
        name: &str,
        server_hash: &str,
    ) -> Result<Option<JoinedPlayer>, AuthError> {
        let query = [("serverId", server_hash), ("username", name)];
        let url = Url::parse_with_params(&self.endpoints().session_joined, query)
            .map_err(|_| AuthError::Unexpected(SESSION))?;
        let reply = self.send(self.http().get(url).timeout(JOINED_TIMEOUT))?;
        match reply.status {
            StatusCode::NO_CONTENT => Ok(None),
            StatusCode::OK => reply
                .json::<JoinedReply>(SESSION)?
                .player()
                .map(Some)
                .ok_or(AuthError::Unexpected(SESSION)),
            status => Err(AuthError::Status {
                service: SESSION,
                status: status.as_u16(),
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::microsoft::tests::auth;
    use crate::minecraft::tests::UUID;
    use crate::mock::{MockServer, json};

    fn session() -> GameSession {
        GameSession {
            name: "Notch".into(),
            uuid: UUID.into(),
            access_token: Secret::new("MC-TOKEN".into()),
        }
    }

    #[test]
    fn handoff_round_trips_through_a_pipe_and_stops_at_the_first_line() {
        let mut pipe = Vec::new();
        session().write_to(&mut pipe).unwrap();
        assert!(pipe.ends_with(b"\n"));
        pipe.extend_from_slice(b"ignored second line");
        assert_eq!(GameSession::read_from(&mut &pipe[..]).unwrap(), session());
        assert!(!format!("{:?}", session()).contains("MC-TOKEN"));
    }

    #[test]
    fn handoff_rejects_bad_or_oversized_input() {
        let too_large = vec![b' '; MAX_HANDOFF_BYTES + 1];
        assert!(matches!(
            GameSession::read_from(&mut &too_large[..]),
            Err(HandoffError::TooLarge)
        ));
        for text in [
            "",
            "{",
            r#"{"name":"Notch","uuid":"069a79f444e94726a5befca90e38aaf5"}"#,
            r#"{"name":"--connect","uuid":"069a79f444e94726a5befca90e38aaf5","access_token":"t"}"#,
            r#"{"name":"Notch","uuid":"not-hex","access_token":"t"}"#,
            r#"{"name":"Notch","uuid":"069a79f444e94726a5befca90e38aaf5","access_token":"has space"}"#,
            r#"{"name":"Notch","uuid":"069a79f444e94726a5befca90e38aaf5","access_token":""}"#,
            r#"{"name":"Notch","uuid":"069a79f444e94726a5befca90e38aaf5","access_token":"t","extra":1}"#,
        ] {
            assert!(
                matches!(
                    GameSession::read_from(&mut text.as_bytes()),
                    Err(HandoffError::Invalid)
                ),
                "{text}"
            );
        }
    }

    #[test]
    fn join_posts_the_token_profile_and_hash() {
        let server = MockServer::start(|request| {
            assert_eq!(request.path, "/session/minecraft/join");
            assert_eq!(
                request.json(),
                json!({"accessToken": "MC-TOKEN", "selectedProfile": UUID, "serverId": "-7c9d5b"})
            );
            (204, Vec::new())
        });
        auth(&server).join_server(&session(), "-7c9d5b").unwrap();
        assert_eq!(server.paths(), ["POST /session/minecraft/join"]);
    }

    #[test]
    fn join_errors_are_clear() {
        for (status, body, expected) in [
            (
                403,
                json!({"error": "ForbiddenOperationException", "errorMessage": "Invalid token"}),
                AuthError::InvalidSession,
            ),
            (
                403,
                json!({"error": "InsufficientPrivilegesException"}),
                AuthError::MultiplayerDisabled,
            ),
            (
                403,
                json!({"error": "UserBannedException"}),
                AuthError::Banned,
            ),
            (401, json!({}), AuthError::InvalidSession),
            (429, json!({}), AuthError::RateLimited),
            (
                503,
                json!({}),
                AuthError::Status {
                    service: SESSION,
                    status: 503,
                },
            ),
        ] {
            let server = MockServer::start(move |_| json(status, body.clone()));
            assert_eq!(
                auth(&server).join_server(&session(), "abc").err(),
                Some(expected)
            );
        }
    }

    #[test]
    fn the_account_of_a_guest_comes_from_the_session_service() {
        let server = MockServer::start(|request| {
            assert_eq!(request.method, "GET");
            assert_eq!(
                request.path,
                "/session/minecraft/hasJoined?serverId=-7c9d5b&username=%26a%3D%23"
            );
            assert!(request.header("authorization").is_none());
            json(
                200,
                json!({"id": UUID, "name": "Notch", "properties": [
                    {"name": "textures", "value": "e30=", "signature": "c2ln"},
                    {"name": "textures", "value": "e30=", "signature": "s".repeat(1025)},
                    {"name": "textures", "value": "v".repeat(32_768)},
                    {"name": "else", "value": "e30="},
                ]}),
            )
        });
        let player = auth(&server).who_joined("&a=#", "-7c9d5b").unwrap();
        let skin = ProfileProperty {
            name: "textures".into(),
            value: "e30=".into(),
            signature: Some("c2ln".into()),
        };
        assert_eq!(
            player,
            Some(JoinedPlayer {
                uuid: u128::from_str_radix(UUID, 16).unwrap(),
                properties: vec![skin],
            })
        );
    }

    #[test]
    fn the_own_skin_is_asked_for_with_its_signature_and_without_a_token() {
        let server = MockServer::start(|request| {
            assert!(request.header("authorization").is_none());
            let skin = json!({"name": "textures", "value": "e30=", "signature": "c2ln"});
            json(
                200,
                json!({"id": UUID, "name": "Notch", "properties": [skin]}),
            )
        });
        let auth = auth(&server);
        let skin = ProfileProperty {
            name: "textures".into(),
            value: "e30=".into(),
            signature: Some("c2ln".into()),
        };
        assert_eq!(auth.signed_profile(UUID).unwrap(), [skin]);
        assert!(auth.signed_profile("../etc").is_err());
        let asked = format!("GET /session/minecraft/profile/{UUID}?unsigned=false");
        assert_eq!(server.paths(), [asked]);
    }

    #[test]
    fn only_a_clear_answer_names_an_account() {
        let ask = |status, body: serde_json::Value| {
            let server = MockServer::start(move |_| json(status, body.clone()));
            auth(&server).who_joined("Notch", "abc")
        };
        assert_eq!(ask(204, json!(null)), Ok(None));
        for (status, body) in [
            (200, json!({})),
            (200, json!("Notch")),
            (200, json!({"name": "Notch"})),
            (200, json!({"id": "not-hex"})),
            (200, json!({"id": "+69a79f444e94726a5befca90e38aaf5"})),
            (200, json!({"id": 7})),
            (302, json!({"id": UUID})),
            (403, json!({"id": UUID})),
            (429, json!({"id": UUID})),
            (503, json!({"id": UUID})),
        ] {
            assert!(ask(status, body.clone()).is_err(), "{status} {body}");
        }
    }

    /// Also when it sends a byte now and then.
    #[test]
    fn a_session_service_that_hangs_is_given_up() {
        use std::io::Write as _;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let head = b"HTTP/1.1 200 OK\r\nContent-Length: 1000\r\n\r\n";
            stream.write_all(head).unwrap();
            while stream.write_all(b" ").is_ok() {
                std::thread::sleep(Duration::from_millis(200));
            }
        });
        let auth = Auth::new(crate::Endpoints::local(&base)).unwrap();
        let asked = std::time::Instant::now();
        assert_eq!(auth.who_joined("Notch", "abc"), Err(AuthError::Offline));
        assert!(asked.elapsed() < JOINED_TIMEOUT + Duration::from_secs(3));
    }
}
