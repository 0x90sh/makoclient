use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use mako_auth::{Auth, AuthError, DiscordStatus, Endpoints, GameSession, LinkError, Secret};

use crate::account::{Accounts, spawn_browser};

const TOKEN_REUSE: Duration = Duration::from_secs(50 * 60);
const ACCOUNT_CHANGED: &str = "The Minecraft account changed. Try again.";

struct Held {
    uuid: String,
    token: Secret,
    at: Instant,
}

pub struct DiscordLink {
    accounts: Arc<Accounts>,
    endpoints: Endpoints,
    held: Mutex<Option<Held>>,
}

impl DiscordLink {
    pub fn new(accounts: Arc<Accounts>, endpoints: Endpoints) -> Self {
        Self {
            accounts,
            endpoints,
            held: Mutex::new(None),
        }
    }

    pub fn status(&self) -> Result<DiscordStatus, String> {
        self.call(&self.session()?, Auth::discord_status)
    }

    /// The profile picture of the linked Discord account, as a PNG file.
    pub fn picture(&self) -> Result<Vec<u8>, String> {
        self.call(&self.session()?, Auth::discord_picture)
    }

    /// Opens Discord in the browser and waits for the player's answer. The link belongs to the account that was
    /// signed in when it started.
    pub fn connect(&self, cancelled: &dyn Fn() -> bool) -> Result<DiscordStatus, String> {
        self.connect_with(spawn_browser, cancelled)
    }

    fn connect_with(
        &self,
        open: impl FnOnce(&str) -> Result<(), AuthError>,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<DiscordStatus, String> {
        let session = self.session()?;
        let sign_in = self.call(&session, Auth::discord_start)?;
        open(sign_in.authorization_url().as_str()).map_err(|_| LinkError::Browser.to_string())?;
        let code = sign_in.wait(cancelled).map_err(|error| error.to_string())?;
        if self.session()?.uuid != session.uuid {
            return Err(ACCOUNT_CHANGED.into());
        }
        self.call(&session, |auth, token| {
            auth.discord_finish(token, &sign_in, &code)
        })
    }

    pub fn unlink(&self) -> Result<(), String> {
        self.call(&self.session()?, Auth::discord_unlink)
    }

    fn session(&self) -> Result<GameSession, String> {
        self.accounts.verified_player()
    }

    fn call<T>(
        &self,
        session: &GameSession,
        action: impl Fn(&Auth, &Secret) -> Result<T, LinkError>,
    ) -> Result<T, String> {
        self.try_call(session, action)
            .map_err(|error| error.to_string())
    }

    fn try_call<T>(
        &self,
        session: &GameSession,
        action: impl Fn(&Auth, &Secret) -> Result<T, LinkError>,
    ) -> Result<T, LinkError> {
        let auth = Auth::new(self.endpoints.clone())?;
        let mut held = self.held.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(known) = held
            .as_ref()
            .filter(|known| known.uuid == session.uuid && known.at.elapsed() < TOKEN_REUSE)
        {
            match action(&auth, &known.token) {
                Err(LinkError::Auth(AuthError::InvalidSession)) => {}
                result => return result,
            }
        }
        let token = auth.backend_login(session)?;
        let result = action(&auth, &token);
        *held = Some(Held {
            uuid: session.uuid.clone(),
            token,
            at: Instant::now(),
        });
        result
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::sync::atomic::{AtomicUsize, Ordering};

    use serde_json::json;

    use super::*;
    use crate::account::DEFAULT_CLIENT_ID;
    use crate::keychain::TokenStore;
    use crate::keychain::tests::MemoryItems;

    const STEVE: &str = "069a79f444e94726a5befca90e38aaf5";

    fn page(body: &[u8]) -> String {
        let body: serde_json::Value = serde_json::from_slice(body).unwrap();
        format!(
            "https://discord.com/oauth2/authorize?scope=identify&state=S&redirect_uri=http://127.0.0.1:{}/",
            body["port"]
        )
    }

    fn allow(url: &str) -> Result<(), AuthError> {
        let address = url.split("redirect_uri=http://").nth(1).unwrap();
        let mut stream = std::net::TcpStream::connect(address.trim_end_matches('/')).unwrap();
        write!(stream, "GET /?code=C&state=S HTTP/1.1\r\n\r\n").unwrap();
        std::thread::spawn(move || stream.read_to_end(&mut Vec::new()));
        Ok(())
    }

    fn serve(expired: usize) -> (String, Arc<Mutex<Vec<String>>>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let paths = seen.clone();
        let expired = AtomicUsize::new(expired);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let path = line.split_whitespace().nth(1).unwrap_or("").to_string();
                let mut length = 0;
                loop {
                    let mut header = String::new();
                    reader.read_line(&mut header).unwrap();
                    if header.trim().is_empty() {
                        break;
                    }
                    if let Some(value) = header.to_ascii_lowercase().strip_prefix("content-length:")
                    {
                        length = value.trim().parse().unwrap();
                    }
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                paths.lock().unwrap().push(path.clone());
                let refuse = path.starts_with("/v1/me/discord")
                    && expired
                        .try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
                        .is_ok();
                let (status, reply) = match path.as_str() {
                    _ if refuse => (401, json!({"error": "unauthorized"})),
                    "/oauth2/v2.0/token" => {
                        (200, json!({"access_token": "MS", "refresh_token": "R"}))
                    }
                    "/user/authenticate" | "/xsts/authorize" => (
                        200,
                        json!({"Token": "X", "DisplayClaims": {"xui": [{"uhs": "U"}]}}),
                    ),
                    "/authentication/login_with_xbox" => {
                        (200, json!({"access_token": "MC", "expires_in": 86400}))
                    }
                    "/entitlements/mcstore" => {
                        (200, json!({"items": [{"name": "game_minecraft"}]}))
                    }
                    "/v1/login/start" => (200, json!({"server_id": "ab"})),
                    "/v1/login/finish" => (200, json!({"token": "m1.a.b"})),
                    "/v1/me/discord" => (200, json!({"linked": null})),
                    "/v1/me/discord/start" => (200, json!({ "url": page(&body) })),
                    "/v1/me/discord/finish" => (200, json!({"linked": {"name": "steve_dc"}})),
                    _ => (200, json!({"id": STEVE, "name": "Steve", "skins": []})),
                };
                let reply = reply.to_string();
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status} Mock\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                    reply.len()
                );
            }
        });
        (base, seen)
    }

    fn link(base: &str) -> DiscordLink {
        let store = TokenStore::new(Box::new(MemoryItems::default()));
        store.save(None, &Secret::new("R".into())).unwrap();
        let endpoints = Endpoints::local(base);
        let accounts = Arc::new(Accounts::new(
            Some(DEFAULT_CLIENT_ID.into()),
            false,
            endpoints.clone(),
            store,
            None,
            None,
            None,
        ));
        DiscordLink::new(accounts, endpoints)
    }

    fn count(seen: &Mutex<Vec<String>>, path: &str) -> usize {
        seen.lock().unwrap().iter().filter(|p| *p == path).count()
    }

    #[test]
    fn the_browser_answer_links_the_account_with_one_login() {
        let (base, seen) = serve(0);
        let status = link(&base).connect_with(allow, &|| false).unwrap();
        assert_eq!(status.linked.unwrap().name, "steve_dc");
        assert_eq!(count(&seen, "/v1/login/finish"), 1);
    }

    #[test]
    fn a_cancelled_link_or_a_missing_browser_sends_nothing_more() {
        let (base, seen) = serve(0);
        let link = link(&base);
        assert!(link.connect_with(|_| Ok(()), &|| true).is_err());
        assert!(
            link.connect_with(|_| Err(AuthError::BrowserUnavailable), &|| false)
                .is_err()
        );
        assert_eq!(count(&seen, "/v1/me/discord/finish"), 0);
    }

    #[test]
    fn an_expired_token_is_replaced_once() {
        let (base, seen) = serve(0);
        let link = link(&base);
        link.status().unwrap();
        link.picture().unwrap();
        let (base, again) = serve(1);
        let link = DiscordLink {
            endpoints: Endpoints::local(&base),
            ..link
        };
        link.status().unwrap();
        assert_eq!(count(&seen, "/v1/login/finish"), 1);
        assert_eq!(count(&again, "/v1/login/finish"), 1);
        assert_eq!(count(&again, "/v1/me/discord"), 2);
    }
}
