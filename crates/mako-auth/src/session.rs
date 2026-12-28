use std::io::{self, BufRead, Write};

use serde::{Deserialize, Serialize};
use serde_json::json;
use thiserror::Error;
use zeroize::Zeroizing;

use crate::{Account, Auth, AuthError, Secret, valid_name, valid_token, valid_uuid};

pub const MAX_HANDOFF_BYTES: usize = 32 * 1024;
const SESSION: &str = "the Mojang session server";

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
}
