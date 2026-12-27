use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value};

use crate::config::{PEAKSTONE_PREFIX, valid_peakstone_id};

pub const CHANNEL: &str = "mako:control";
pub const REGISTER: &str = "REGISTER";
pub const VERSION: u64 = 1;
pub const MAX_MESSAGE_BYTES: usize = 32 * 1024;
pub const MAX_RULES: usize = 256;
pub const MAX_ID_CHARS: usize = 64;
pub const MAX_REASON_CHARS: usize = 200;
pub const ALL: &str = "*";
pub const DEFAULT_REASON: &str = "Disabled by this server.";

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ControlError {
    #[error("control message is larger than {MAX_MESSAGE_BYTES} bytes")]
    TooLarge,
    #[error("control message is not a JSON object")]
    NotObject,
    #[error("control message has version {0}, this client understands {VERSION}")]
    UnsupportedVersion(u64),
    #[error("control message has no version")]
    MissingVersion,
    #[error("control message has an unknown type {0:?}")]
    UnknownType(String),
    #[error("control message field {0:?} is missing or has the wrong type")]
    BadField(&'static str),
    #[error("control message names an invalid mod id")]
    BadId,
    #[error("control message names more than {MAX_RULES} mods")]
    TooManyMods,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Message {
    Disable(Vec<(String, String)>),
    Allow(Vec<String>),
    Reset,
}

pub fn valid_id(id: &str) -> bool {
    if let Some(mod_id) = id.strip_prefix(PEAKSTONE_PREFIX) {
        return valid_peakstone_id(mod_id);
    }
    id == ALL
        || (!id.is_empty()
            && id.len() <= MAX_ID_CHARS
            && id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'))
}

fn clean_reason(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '\u{a7}' {
            chars.next();
            continue;
        }
        if c.is_control() {
            continue;
        }
        if out.chars().count() >= MAX_REASON_CHARS {
            break;
        }
        out.push(c);
    }
    let trimmed = out.trim();
    if trimmed.is_empty() {
        DEFAULT_REASON.to_string()
    } else {
        trimmed.to_string()
    }
}

fn mods(root: &Map<String, Value>) -> Result<&Vec<Value>, ControlError> {
    let list = root
        .get("mods")
        .and_then(Value::as_array)
        .ok_or(ControlError::BadField("mods"))?;
    if list.len() > MAX_RULES {
        return Err(ControlError::TooManyMods);
    }
    Ok(list)
}

fn id_of(value: &Value) -> Result<String, ControlError> {
    let id = value.as_str().ok_or(ControlError::BadField("id"))?;
    if !valid_id(id) {
        return Err(ControlError::BadId);
    }
    Ok(id.to_string())
}

pub fn parse(data: &[u8]) -> Result<Message, ControlError> {
    if data.len() > MAX_MESSAGE_BYTES {
        return Err(ControlError::TooLarge);
    }
    let root: Value = serde_json::from_slice(data).map_err(|_| ControlError::NotObject)?;
    let root = root.as_object().ok_or(ControlError::NotObject)?;
    let version = root
        .get("v")
        .ok_or(ControlError::MissingVersion)?
        .as_u64()
        .ok_or(ControlError::BadField("v"))?;
    if version != VERSION {
        return Err(ControlError::UnsupportedVersion(version));
    }
    let kind = root
        .get("type")
        .and_then(Value::as_str)
        .ok_or(ControlError::BadField("type"))?;
    match kind {
        "disable" => {
            let mut out = Vec::new();
            for entry in mods(root)? {
                let (id, reason) = match entry {
                    Value::Object(rule) => (
                        id_of(rule.get("id").ok_or(ControlError::BadField("id"))?)?,
                        match rule.get("reason") {
                            None | Some(Value::Null) => DEFAULT_REASON.to_string(),
                            Some(Value::String(text)) => clean_reason(text),
                            Some(_) => return Err(ControlError::BadField("reason")),
                        },
                    ),
                    other => (id_of(other)?, DEFAULT_REASON.to_string()),
                };
                out.push((id, reason));
            }
            Ok(Message::Disable(out))
        }
        "allow" => Ok(Message::Allow(
            mods(root)?.iter().map(id_of).collect::<Result<_, _>>()?,
        )),
        "reset" => Ok(Message::Reset),
        other => Err(ControlError::UnknownType(other.chars().take(32).collect())),
    }
}

pub fn lists_control_channel(register: &[u8]) -> bool {
    register
        .split(|&b| b == 0)
        .any(|name| name == CHANNEL.as_bytes())
}

pub fn register_payload() -> Vec<u8> {
    CHANNEL.as_bytes().to_vec()
}

pub fn hello_payload<'a>(mods: impl IntoIterator<Item = &'a str>) -> Vec<u8> {
    let list: Vec<Value> = mods
        .into_iter()
        .map(|id| Value::String(id.to_string()))
        .collect();
    let mut root = Map::new();
    root.insert("v".into(), Value::from(VERSION));
    root.insert("type".into(), Value::from("hello"));
    root.insert("client".into(), Value::from("mako"));
    root.insert("mods".into(), Value::Array(list));
    serde_json::to_vec(&Value::Object(root)).unwrap_or_default()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reply {
    pub channel: &'static str,
    pub data: Vec<u8>,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Received {
    pub replies: Vec<Reply>,
    pub changed: bool,
    pub error: Option<ControlError>,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ServerPolicy {
    all: Option<String>,
    allowed: BTreeSet<String>,
    disabled: BTreeMap<String, String>,
    announced: bool,
}

impl ServerPolicy {
    pub fn reason(&self, id: &str) -> Option<&str> {
        if let Some(reason) = self.disabled.get(id) {
            return Some(reason);
        }
        match &self.all {
            Some(reason) if !self.allowed.contains(id) => Some(reason),
            _ => None,
        }
    }

    pub fn allows(&self, id: &str) -> bool {
        self.reason(id).is_none()
    }

    pub fn is_empty(&self) -> bool {
        self.all.is_none() && self.disabled.is_empty()
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn apply(&mut self, message: Message) {
        match message {
            Message::Reset => {
                self.all = None;
                self.allowed.clear();
                self.disabled.clear();
            }
            Message::Disable(rules) => {
                for (id, reason) in rules {
                    if id == ALL {
                        self.all = Some(reason);
                        self.allowed.clear();
                        self.disabled.clear();
                    } else if self.disabled.len() < MAX_RULES || self.disabled.contains_key(&id) {
                        self.allowed.remove(&id);
                        self.disabled.insert(id, reason);
                    }
                }
            }
            Message::Allow(ids) => {
                for id in ids {
                    if id == ALL {
                        self.all = None;
                        self.allowed.clear();
                        self.disabled.clear();
                        continue;
                    }
                    self.disabled.remove(&id);
                    if self.all.is_some() && self.allowed.len() < MAX_RULES {
                        self.allowed.insert(id);
                    }
                }
            }
        }
    }

    fn announce<'a>(&mut self, mods: impl IntoIterator<Item = &'a str>, out: &mut Vec<Reply>) {
        if self.announced {
            return;
        }
        self.announced = true;
        out.push(Reply {
            channel: REGISTER,
            data: register_payload(),
        });
        out.push(Reply {
            channel: CHANNEL,
            data: hello_payload(mods),
        });
    }

    pub fn receive<'a>(
        &mut self,
        channel: &str,
        data: &[u8],
        mods: impl IntoIterator<Item = &'a str>,
    ) -> Received {
        let mut received = Received::default();
        if channel == REGISTER {
            if lists_control_channel(data) {
                self.announce(mods, &mut received.replies);
            }
            return received;
        }
        if channel != CHANNEL {
            return received;
        }
        self.announce(mods, &mut received.replies);
        match parse(data) {
            Ok(message) => {
                let before = self.clone();
                self.apply(message);
                received.changed = *self != before;
            }
            Err(error) => received.error = Some(error),
        }
        received
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const IDS: [&str; 2] = ["freelook", "cps"];

    #[test]
    fn parses_every_message_type() {
        assert_eq!(
            parse(br#"{"v":1,"type":"disable","mods":[{"id":"freelook","reason":"No freelook in ranked."},"cps"]}"#),
            Ok(Message::Disable(vec![
                ("freelook".into(), "No freelook in ranked.".into()),
                ("cps".into(), DEFAULT_REASON.into()),
            ]))
        );
        assert_eq!(
            parse(br#"{"v":1,"type":"allow","mods":["cps","*"]}"#),
            Ok(Message::Allow(vec!["cps".into(), "*".into()]))
        );
        assert_eq!(parse(br#"{"v":1,"type":"reset"}"#), Ok(Message::Reset));
    }

    #[test]
    fn a_server_turns_off_single_peakstone_mods() {
        let mut policy = ServerPolicy::default();
        let received = policy.receive(
            CHANNEL,
            br#"{"v":1,"type":"disable","mods":["peakstone:entity-radar","freelook"]}"#,
            IDS,
        );
        assert_eq!(received.error, None);
        assert!(!policy.allows("peakstone:entity-radar"));
        assert!(!policy.allows("freelook"));
        assert!(policy.allows("peakstone:afk-timer"));
        for bad in [
            "peakstone:",
            "peakstone:A",
            "peakstone:a b",
            "peakstone:a:b",
        ] {
            assert!(!valid_id(bad), "{bad}");
        }
    }

    #[test]
    fn rejects_bad_messages() {
        assert_eq!(parse(b"not json"), Err(ControlError::NotObject));
        assert_eq!(parse(b"[]"), Err(ControlError::NotObject));
        assert_eq!(
            parse(br#"{"type":"reset"}"#),
            Err(ControlError::MissingVersion)
        );
        assert_eq!(
            parse(br#"{"v":2,"type":"reset"}"#),
            Err(ControlError::UnsupportedVersion(2))
        );
        assert_eq!(
            parse(br#"{"v":1,"type":"explode"}"#),
            Err(ControlError::UnknownType("explode".into()))
        );
        assert_eq!(
            parse(br#"{"v":1,"type":"disable","mods":["Free Look"]}"#),
            Err(ControlError::BadId)
        );
        assert_eq!(
            parse(br#"{"v":1,"type":"disable","mods":[{"id":"cps","reason":5}]}"#),
            Err(ControlError::BadField("reason"))
        );
        assert_eq!(
            parse(br#"{"v":1,"type":"disable"}"#),
            Err(ControlError::BadField("mods"))
        );
        let many: Vec<String> = (0..=MAX_RULES).map(|i| format!("\"m{i}\"")).collect();
        let text = format!(r#"{{"v":1,"type":"allow","mods":[{}]}}"#, many.join(","));
        assert_eq!(parse(text.as_bytes()), Err(ControlError::TooManyMods));
        assert_eq!(
            parse(&vec![b' '; MAX_MESSAGE_BYTES + 1]),
            Err(ControlError::TooLarge)
        );
    }

    #[test]
    fn reasons_are_cleaned() {
        let long = "x".repeat(500);
        let text = format!(
            r#"{{"v":1,"type":"disable","mods":[{{"id":"cps","reason":"§cRed\n text"}},{{"id":"fps","reason":"{long}"}},{{"id":"cps2","reason":"  "}}]}}"#
        );
        let Ok(Message::Disable(rules)) = parse(text.as_bytes()) else {
            panic!("expected a disable message");
        };
        assert_eq!(rules[0].1, "Red text");
        assert_eq!(rules[1].1.chars().count(), MAX_REASON_CHARS);
        assert_eq!(rules[2].1, DEFAULT_REASON);
    }

    #[test]
    fn nothing_is_sent_until_the_server_speaks() {
        let mut policy = ServerPolicy::default();
        let quiet = policy.receive("MC|Brand", b"\x07vanilla", IDS);
        assert!(quiet.replies.is_empty());
        let other = policy.receive(REGISTER, b"BungeeCord\0WECUI", IDS);
        assert!(other.replies.is_empty());
        let announced = policy.receive(REGISTER, b"WECUI\0mako:control", IDS);
        assert_eq!(announced.replies.len(), 2);
        assert_eq!(announced.replies[0].channel, REGISTER);
        assert_eq!(announced.replies[0].data, b"mako:control");
        assert_eq!(announced.replies[1].channel, CHANNEL);
        let hello: Value = serde_json::from_slice(&announced.replies[1].data).unwrap();
        assert_eq!(hello["type"], "hello");
        assert_eq!(hello["mods"], serde_json::json!(["freelook", "cps"]));
        assert!(
            policy
                .receive(REGISTER, b"mako:control", IDS)
                .replies
                .is_empty()
        );
    }

    #[test]
    fn server_disables_and_allows_mods() {
        let mut policy = ServerPolicy::default();
        let first = policy.receive(
            CHANNEL,
            br#"{"v":1,"type":"disable","mods":[{"id":"freelook","reason":"No freelook here."}]}"#,
            IDS,
        );
        assert_eq!(first.replies.len(), 2);
        assert!(first.changed);
        assert_eq!(policy.reason("freelook"), Some("No freelook here."));
        assert!(policy.allows("cps"));

        let all = policy.receive(
            CHANNEL,
            br#"{"v":1,"type":"disable","mods":[{"id":"*","reason":"Tournament mode."}]}"#,
            IDS,
        );
        assert!(all.replies.is_empty());
        assert_eq!(policy.reason("cps"), Some("Tournament mode."));
        assert_eq!(policy.reason("some_future_mod"), Some("Tournament mode."));
        policy.receive(CHANNEL, br#"{"v":1,"type":"allow","mods":["cps"]}"#, IDS);
        assert!(policy.allows("cps"));
        assert!(!policy.allows("freelook"));

        let bad = policy.receive(CHANNEL, br#"{"v":1,"type":"allow"}"#, IDS);
        assert_eq!(bad.error, Some(ControlError::BadField("mods")));
        assert!(!bad.changed);

        policy.receive(CHANNEL, br#"{"v":1,"type":"reset"}"#, IDS);
        assert!(policy.is_empty() && policy.allows("freelook"));
        let same = policy.receive(CHANNEL, br#"{"v":1,"type":"reset"}"#, IDS);
        assert!(!same.changed);
        policy.clear();
        assert_eq!(
            policy
                .receive(CHANNEL, br#"{"v":1,"type":"reset"}"#, IDS)
                .replies
                .len(),
            2
        );
    }
}
