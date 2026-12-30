use std::net::{Ipv4Addr, TcpListener};

use reqwest::Url;
use reqwest::blocking::RequestBuilder;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::json;
use thiserror::Error;

use crate::browser::{Callback, DISCORD_PAGE};
use crate::{Auth, AuthError, Reply, Secret, valid_token};

const SERVICE: &str = "the Mako account server";
/// Registered as redirects of our Discord app, so they cannot be random. The server allows only these.
const DISCORD_PORTS: [u16; 3] = [47811, 47812, 47813];

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LinkError {
    #[error("Linking was cancelled on Discord.")]
    Declined,
    #[error("Discord did not answer in time. Try again.")]
    Expired,
    #[error("Linking did not finish. Try again.")]
    Refused,
    #[error("This Minecraft account is already linked.")]
    MinecraftLinked,
    #[error(
        "That Discord account is already linked to another Minecraft account. Use /unlink on the Mako Discord first."
    )]
    DiscordLinked,
    #[error("Too many tries. Wait 10 minutes.")]
    RateLimited,
    #[error("Discord linking is not available yet.")]
    Unavailable,
    #[error("The browser could not be opened. Close other launchers and try again.")]
    Browser,
    #[error("{}", sign_in_problem(.0))]
    Auth(#[from] AuthError),
}

/// Signing in to Mako goes through Mojang, so the text says which of the two refused it.
fn sign_in_problem(error: &AuthError) -> String {
    match error {
        AuthError::Offline => {
            "Mako or Mojang did not answer. Check your internet connection and try again.".into()
        }
        AuthError::InvalidSession => {
            "Your Minecraft sign-in is no longer valid. Sign in again.".into()
        }
        AuthError::Unexpected(_) | AuthError::Status { .. } => {
            format!("Signing in to Mako did not work: {error}")
        }
        other => other.to_string(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct DiscordStatus {
    pub linked: Option<DiscordUser>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct DiscordUser {
    pub name: String,
}

pub struct DiscordSignIn {
    callback: Callback,
    authorization: Url,
}

#[derive(Deserialize)]
struct Start {
    url: String,
}

#[derive(Deserialize)]
struct ErrorReply {
    error: String,
}

#[derive(Deserialize)]
struct Unlinked {}

fn valid_name(name: &str) -> bool {
    (2..=32).contains(&name.len())
        && name
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_' || c == b'.')
}

fn checked(status: DiscordStatus) -> Result<DiscordStatus, LinkError> {
    if status
        .linked
        .as_ref()
        .is_none_or(|user| valid_name(&user.name))
    {
        Ok(status)
    } else {
        Err(AuthError::Unexpected(SERVICE).into())
    }
}

/// The page opens in the player's browser, so only Discord's own sign-in that returns to us is accepted.
fn sign_in_page(url: &str, redirect: &str) -> Option<(Url, Secret)> {
    let url = Url::parse(url).ok()?;
    let discord = url.scheme() == "https"
        && url.host_str() == Some("discord.com")
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url.path() == "/oauth2/authorize";
    let only = |name: &str| {
        let mut values = url.query_pairs().filter(|(key, _)| key == name);
        let value = values.next()?.1.into_owned();
        values.next().is_none().then_some(value)
    };
    if !discord || only("redirect_uri")? != redirect || only("scope")? != "identify" {
        return None;
    }
    let state = only("state").filter(|state| valid_token(state))?;
    Some((url, Secret::new(state)))
}

impl DiscordSignIn {
    pub fn authorization_url(&self) -> &Url {
        &self.authorization
    }

    /// Waits until the player answered on Discord. `cancelled` is asked all the time.
    pub fn wait(&self, cancelled: &dyn Fn() -> bool) -> Result<Secret, LinkError> {
        self.callback.wait(cancelled).map_err(|error| match error {
            AuthError::Declined => LinkError::Declined,
            AuthError::BrowserExpired => LinkError::Expired,
            _ => LinkError::Refused,
        })
    }
}

impl Auth {
    fn discord<T: DeserializeOwned>(
        &self,
        request: RequestBuilder,
        token: &Secret,
    ) -> Result<T, LinkError> {
        Ok(self.discord_reply(request, token)?.json(SERVICE)?)
    }

    fn discord_reply(&self, request: RequestBuilder, token: &Secret) -> Result<Reply, LinkError> {
        let reply = self.send(request.bearer_auth(token.expose()))?;
        let status = reply.status.as_u16();
        match status {
            200..=299 => Ok(reply),
            401 => Err(AuthError::InvalidSession.into()),
            404 => Err(LinkError::Unavailable),
            429 => Err(LinkError::RateLimited),
            _ => Err(match reply.json::<ErrorReply>(SERVICE)?.error.as_str() {
                "attempt_gone" | "discord_refused" => LinkError::Refused,
                "minecraft_already_linked" => LinkError::MinecraftLinked,
                "discord_already_linked" => LinkError::DiscordLinked,
                _ => AuthError::Status {
                    service: SERVICE,
                    status,
                }
                .into(),
            }),
        }
    }

    fn discord_url(&self, path: &str) -> String {
        format!("{}/v1/me/discord{path}", self.endpoints().backend)
    }

    pub fn discord_status(&self, token: &Secret) -> Result<DiscordStatus, LinkError> {
        checked(self.discord(self.http().get(self.discord_url("")), token)?)
    }

    /// The profile picture of the linked Discord account, as a PNG file. Our server fetches it from Discord.
    pub fn discord_picture(&self, token: &Secret) -> Result<Vec<u8>, LinkError> {
        let request = self.http().get(self.discord_url("/picture"));
        Ok(self.discord_reply(request, token)?.body)
    }

    pub fn discord_start(&self, token: &Secret) -> Result<DiscordSignIn, LinkError> {
        let (listener, port) = DISCORD_PORTS
            .iter()
            .find_map(|&port| {
                let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).ok()?;
                Some((listener, port))
            })
            .ok_or(LinkError::Browser)?;
        listener
            .set_nonblocking(true)
            .map_err(|_| LinkError::Browser)?;
        let redirect = format!("http://127.0.0.1:{port}/");
        let request = self
            .http()
            .post(self.discord_url("/start"))
            .json(&json!({ "port": port }));
        let Start { url } = self.discord(request, token)?;
        let (authorization, state) =
            sign_in_page(&url, &redirect).ok_or(AuthError::Unexpected(SERVICE))?;
        Ok(DiscordSignIn {
            callback: Callback {
                listener,
                redirect: Url::parse(&redirect).map_err(|_| LinkError::Browser)?,
                state,
                done_page: DISCORD_PAGE,
            },
            authorization,
        })
    }

    pub fn discord_finish(
        &self,
        token: &Secret,
        sign_in: &DiscordSignIn,
        code: &Secret,
    ) -> Result<DiscordStatus, LinkError> {
        let request = self
            .http()
            .post(self.discord_url("/finish"))
            .json(&json!({ "code": code.expose(), "state": sign_in.callback.state.expose() }));
        checked(self.discord(request, token)?)
    }

    pub fn discord_unlink(&self, token: &Secret) -> Result<(), LinkError> {
        let request = self
            .http()
            .post(self.discord_url("/unlink"))
            .json(&json!({}));
        let Unlinked {} = self.discord(request, token)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};

    use super::*;
    use crate::microsoft::tests::auth;
    use crate::mock::{MockServer, json};

    const REDIRECT: &str = "http://127.0.0.1:47811/";

    fn token() -> Secret {
        Secret::new("m1.a.b".into())
    }

    fn page(redirect: &str) -> String {
        let mut url = Url::parse("https://discord.com/oauth2/authorize").unwrap();
        url.query_pairs_mut().extend_pairs([
            ("client_id", "1"),
            ("redirect_uri", redirect),
            ("scope", "identify"),
            ("state", "STATE"),
        ]);
        url.into()
    }

    #[test]
    fn the_browser_answer_goes_to_our_server_with_the_token_and_nothing_else() {
        let server = MockServer::start(|request| {
            assert_eq!(request.header("authorization"), Some("Bearer m1.a.b"));
            if request.path == "/v1/me/discord/start" {
                let port = request.json()["port"].as_u64().unwrap();
                let url = page(&format!("http://127.0.0.1:{port}/"));
                return json(200, json!({ "url": url }));
            }
            assert_eq!(request.path, "/v1/me/discord/finish");
            assert_eq!(request.json(), json!({"code": "CODE", "state": "STATE"}));
            json(200, json!({"linked": {"name": "a.b"}}))
        });
        let auth = auth(&server);
        let sign_in = auth.discord_start(&token()).unwrap();
        let port = sign_in.callback.redirect.port().unwrap();
        let visit = |target: &str| {
            let mut stream = std::net::TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
            write!(stream, "GET {target} HTTP/1.1\r\n\r\n").unwrap();
            let mut answer = String::new();
            stream.read_to_string(&mut answer).unwrap();
            answer
        };
        let code = std::thread::scope(|threads| {
            threads.spawn(|| {
                assert!(visit("/?code=EVIL&state=OTHER").starts_with("HTTP/1.1 400"));
                assert!(visit("/?code=CODE&state=STATE").contains("Discord answered"));
            });
            sign_in.wait(&|| false).unwrap()
        });
        let status = auth.discord_finish(&token(), &sign_in, &code).unwrap();
        assert_eq!(status.linked.unwrap().name, "a.b");
    }

    #[test]
    fn only_discords_own_page_that_returns_to_us_is_opened() {
        let good = page(REDIRECT);
        assert!(sign_in_page(&good, REDIRECT).is_some());
        // A page as the account Worker makes it.
        let real = format!(
            "https://discord.com/oauth2/authorize?client_id=1234&response_type=code&redirect_uri=http%3A%2F%2F127.0.0.1%3A47811%2F&scope=identify&state={}&prompt=consent&code_challenge=x-_&code_challenge_method=S256",
            "0f".repeat(32)
        );
        assert!(sign_in_page(&real, REDIRECT).is_some());
        for bad in [
            good.replace("https://", "http://"),
            good.replace("discord.com", "discord.com.evil.test"),
            good.replace("discord.com", "discord.com@evil.test"),
            good.replace("/oauth2/authorize", "/invite/x"),
            good.replace("identify", "identify+guilds.join"),
            good.replace("47811", "47812"),
            format!("{good}&state=SECOND"),
            "file:///C:/Windows/System32/calc.exe".into(),
        ] {
            assert!(sign_in_page(&bad, REDIRECT).is_none(), "{bad}");
        }
    }

    #[test]
    fn a_name_that_could_mislead_is_refused() {
        for name in ["Mako Admin", "a\nb", "ａdmin", "x"] {
            let server =
                MockServer::start(move |_| json(200, json!({ "linked": { "name": name } })));
            assert_eq!(
                auth(&server).discord_status(&token()),
                Err(AuthError::Unexpected(SERVICE).into())
            );
        }
    }

    #[test]
    fn the_picture_comes_from_our_server_and_may_be_missing() {
        let server = MockServer::start(|request| {
            assert_eq!(request.path, "/v1/me/discord/picture");
            assert_eq!(request.header("authorization"), Some("Bearer m1.a.b"));
            (200, vec![1, 2, 3])
        });
        assert_eq!(auth(&server).discord_picture(&token()), Ok(vec![1, 2, 3]));
        let server = MockServer::start(|_| json(404, json!({ "error": "not_found" })));
        assert_eq!(
            auth(&server).discord_picture(&token()),
            Err(LinkError::Unavailable)
        );
    }

    #[test]
    fn unlinking_is_a_signed_in_post() {
        let server = MockServer::start(|request| {
            assert_eq!(request.path, "/v1/me/discord/unlink");
            assert_eq!(request.header("authorization"), Some("Bearer m1.a.b"));
            assert_eq!(request.header("content-type"), Some("application/json"));
            json(200, json!({ "unlinked": true }))
        });
        auth(&server).discord_unlink(&token()).unwrap();
    }

    #[test]
    fn errors_are_clear() {
        for (status, error, expected) in [
            (400, "attempt_gone", LinkError::Refused),
            (400, "discord_refused", LinkError::Refused),
            (409, "minecraft_already_linked", LinkError::MinecraftLinked),
            (409, "discord_already_linked", LinkError::DiscordLinked),
            (429, "rate_limited", LinkError::RateLimited),
            (404, "not_found", LinkError::Unavailable),
            (401, "unauthorized", AuthError::InvalidSession.into()),
        ] {
            let server = MockServer::start(move |_| json(status, json!({ "error": error })));
            assert_eq!(auth(&server).discord_status(&token()), Err(expected));
        }
    }

    #[test]
    fn a_failed_sign_in_names_who_refused_it() {
        let text = |error: AuthError| LinkError::from(error).to_string();
        assert_eq!(
            text(AuthError::Offline),
            "Mako or Mojang did not answer. Check your internet connection and try again."
        );
        assert_eq!(
            text(AuthError::Status {
                service: "the Mojang session server",
                status: 400
            }),
            "Signing in to Mako did not work: the Mojang session server answered with error 400."
        );
        assert_eq!(
            text(AuthError::InvalidSession),
            "Your Minecraft sign-in is no longer valid. Sign in again."
        );
        assert_eq!(text(AuthError::Banned), AuthError::Banned.to_string());
    }
}
