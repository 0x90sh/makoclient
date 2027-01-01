use serde::Deserialize;

use crate::backend::{BACKEND, MAX_ITEMS, status_error, valid_item};
use crate::{Auth, AuthError, Secret};

const MAX_STEPS: usize = 8;
const MAX_TEXT: usize = 160;
const MAX_NEED: u32 = 10_000_000;

/// The items a player can still unlock, and how far they are.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Unlocks {
    /// Whether the player has linked a Discord account.
    pub discord: bool,
    pub unlocks: Vec<Unlock>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Unlock {
    pub item: String,
    /// There is a way to get it, but the server does not say which.
    #[serde(default)]
    pub secret: bool,
    /// The player did everything, and now a person looks at it.
    #[serde(default)]
    pub checking: bool,
    #[serde(default)]
    pub ends_on: Option<String>,
    #[serde(default)]
    pub steps: Vec<UnlockStep>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct UnlockStep {
    pub kind: String,
    pub text: String,
    #[serde(default)]
    pub note: String,
    pub have: u32,
    pub need: u32,
    /// Friends who joined our Discord and still have to link it in Mako.
    #[serde(default)]
    pub soon: u32,
}

fn valid_text(text: &str) -> bool {
    text.chars().count() <= MAX_TEXT && !text.chars().any(char::is_control)
}

impl UnlockStep {
    fn valid(&self) -> bool {
        (1..=MAX_NEED).contains(&self.need)
            && self.have <= self.need
            && self.soon <= self.need - self.have
            && !self.text.is_empty()
            && [&self.kind, &self.text, &self.note]
                .into_iter()
                .all(|text| valid_text(text))
    }
}

impl Unlock {
    fn valid(&self) -> bool {
        valid_item(&self.item)
            && self.secret == self.steps.is_empty()
            && self.steps.len() <= MAX_STEPS
            && self.steps.iter().all(UnlockStep::valid)
            && self.ends_on.as_deref().is_none_or(valid_text)
    }
}

impl Auth {
    pub fn backend_unlocks(&self, token: &Secret) -> Result<Unlocks, AuthError> {
        let url = format!("{}/v1/me/unlocks", self.endpoints().backend);
        let reply = self.send(self.http().get(url).bearer_auth(token.expose()))?;
        match reply.status.as_u16() {
            200..=299 => {}
            401 => return Err(AuthError::InvalidSession),
            status => return Err(status_error(status)),
        }
        let unlocks: Unlocks = reply.json(BACKEND)?;
        if unlocks.unlocks.len() > MAX_ITEMS || !unlocks.unlocks.iter().all(Unlock::valid) {
            return Err(AuthError::Unexpected(BACKEND));
        }
        Ok(unlocks)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::microsoft::tests::auth;
    use crate::mock::{MockServer, json as answer};

    fn ask(status: u16, body: serde_json::Value) -> Result<Unlocks, AuthError> {
        let server = MockServer::start(move |request| {
            assert_eq!(request.header("authorization"), Some("Bearer m1.a.b"));
            assert_eq!(request.path, "/v1/me/unlocks");
            answer(status, body.clone())
        });
        auth(&server).backend_unlocks(&Secret::new("m1.a.b".into()))
    }

    fn friends(have: u32, need: u32, soon: u32) -> serde_json::Value {
        json!({"discord": true, "unlocks": [{"item": "some_cape", "steps": [
            {"kind": "invites_linked", "text": "Friends", "have": have, "need": need, "soon": soon}
        ]}]})
    }

    #[test]
    fn the_steps_and_the_secret_ones_are_read() {
        let found = ask(200, friends(7, 10, 2)).unwrap();
        assert!(found.discord);
        let step = &found.unlocks[0].steps[0];
        assert_eq!((step.have, step.need, step.soon), (7, 10, 2));
        let secret = json!({"discord": false, "unlocks": [{"item": "some_cape", "secret": true}]});
        assert!(ask(200, secret).unwrap().unlocks[0].secret);
        let nothing = json!({"discord": false, "unlocks": []});
        assert_eq!(ask(200, nothing), Ok(Unlocks::default()));
    }

    #[test]
    fn numbers_and_texts_that_make_no_sense_are_refused() {
        let wrong = Err(AuthError::Unexpected(BACKEND));
        assert_eq!(ask(200, friends(11, 10, 0)), wrong);
        assert_eq!(ask(200, friends(0, 0, 0)), wrong);
        assert_eq!(ask(200, friends(9, 10, 2)), wrong);
        for entry in [
            json!({"item": "Bad Item", "secret": true}),
            json!({"item": "no_steps"}),
            json!({"item": "long", "steps": [{"kind": "a", "text": "x".repeat(161), "have": 0, "need": 1}]}),
            json!({"item": "line", "steps": [{"kind": "a", "text": "a\nb", "have": 0, "need": 1}]}),
        ] {
            assert_eq!(
                ask(200, json!({"discord": true, "unlocks": [entry]})),
                wrong
            );
        }
    }

    #[test]
    fn refusals_are_told_apart() {
        assert_eq!(ask(401, json!({})), Err(AuthError::InvalidSession));
        assert_eq!(ask(429, json!({})), Err(AuthError::RateLimited));
        assert!(matches!(
            ask(404, json!({})),
            Err(AuthError::Status { status: 404, .. })
        ));
    }
}
