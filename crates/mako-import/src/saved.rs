use std::collections::BTreeMap;

use mako_mods::MAX_SERVERS;
use serde_json::{Map, Value};

use crate::report::ServerImport;

pub const SETTINGS_FILE: &str = "settings.json";
pub const SERVERS_FILE: &str = "servers.json";
pub(crate) const DEFAULT_VOLUME: f32 = 1.0;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SavedFiles {
    pub sound: BTreeMap<String, f32>,
    pub servers: Vec<String>,
    pub(crate) settings: Option<Vec<u8>>,
    pub(crate) server_list: Option<Vec<u8>>,
}

impl SavedFiles {
    pub(crate) fn from_bytes(settings: Option<Vec<u8>>, server_list: Option<Vec<u8>>) -> Self {
        let sound = settings
            .as_deref()
            .and_then(|bytes| serde_json::from_slice::<Value>(bytes).ok())
            .and_then(|value| value.get("sound").and_then(Value::as_object).cloned())
            .map(|map| {
                map.iter()
                    .filter_map(|(name, value)| {
                        let volume = value.as_f64()? as f32;
                        volume
                            .is_finite()
                            .then(|| (name.clone(), volume.clamp(0.0, 1.0)))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let servers = server_entries(server_list.as_deref())
            .iter()
            .filter_map(|entry| entry.get("address")?.as_str().map(str::to_string))
            .collect();
        Self {
            sound,
            servers,
            settings,
            server_list,
        }
    }

    pub fn volume(&self, category: &str) -> f32 {
        self.sound.get(category).copied().unwrap_or(DEFAULT_VOLUME)
    }

    pub fn knows_server(&self, address: &str) -> bool {
        self.servers
            .iter()
            .any(|known| known.eq_ignore_ascii_case(address))
    }
}

fn server_entries(bytes: Option<&[u8]>) -> Vec<Value> {
    bytes
        .and_then(|bytes| serde_json::from_slice::<Vec<Value>>(bytes).ok())
        .unwrap_or_default()
}

fn number(volume: f32) -> Value {
    volume
        .to_string()
        .parse::<f64>()
        .ok()
        .and_then(serde_json::Number::from_f64)
        .map_or(Value::Null, Value::Number)
}

fn pretty(value: &impl serde::Serialize) -> Vec<u8> {
    serde_json::to_vec_pretty(value).unwrap_or_default()
}

pub(crate) fn merge_sound(settings: Option<&[u8]>, updates: &[(String, f32)]) -> Vec<u8> {
    let mut root = settings
        .and_then(|bytes| serde_json::from_slice::<Value>(bytes).ok())
        .and_then(|value| match value {
            Value::Object(map) => Some(map),
            _ => None,
        })
        .unwrap_or_default();
    let sound = root
        .entry("sound")
        .or_insert_with(|| Value::Object(Map::new()));
    if !sound.is_object() {
        *sound = Value::Object(Map::new());
    }
    if let Value::Object(sound) = sound {
        for (category, volume) in updates {
            sound.insert(category.clone(), number(*volume));
        }
    }
    pretty(&Value::Object(root))
}

pub(crate) fn merge_servers(server_list: Option<&[u8]>, imports: &[ServerImport]) -> Vec<u8> {
    let mut entries = server_entries(server_list);
    for server in imports {
        if entries.len() >= MAX_SERVERS {
            break;
        }
        let known = entries.iter().any(|entry| {
            entry
                .get("address")
                .and_then(Value::as_str)
                .is_some_and(|address| address.eq_ignore_ascii_case(&server.address))
        });
        if known {
            continue;
        }
        let mut entry = Map::new();
        entry.insert("name".into(), Value::String(server.name.clone()));
        entry.insert("address".into(), Value::String(server.address.clone()));
        if let Some(accept) = server.accept_textures {
            let mode = if accept { "enabled" } else { "disabled" };
            entry.insert("packs".into(), Value::String(mode.into()));
        }
        entries.push(Value::Object(entry));
    }
    pretty(&entries)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server(name: &str, address: &str, accept: Option<bool>) -> ServerImport {
        ServerImport {
            name: name.into(),
            address: address.into(),
            accept_textures: accept,
        }
    }

    #[test]
    fn saved_files_read_sound_and_server_addresses() {
        let saved = SavedFiles::from_bytes(
            Some(br#"{"sound":{"music":0.25,"block":"loud","master":9},"video":{}}"#.to_vec()),
            Some(br#"[{"name":"A","address":"a.net"},{"name":"B"}]"#.to_vec()),
        );
        assert_eq!(saved.volume("music"), 0.25);
        assert_eq!(saved.volume("master"), 1.0);
        assert_eq!(saved.volume("block"), DEFAULT_VOLUME);
        assert!(saved.knows_server("A.NET"));
        assert!(!saved.knows_server("b.net"));
        let broken = SavedFiles::from_bytes(Some(b"{".to_vec()), Some(b"nope".to_vec()));
        assert!(broken.sound.is_empty() && broken.servers.is_empty());
    }

    #[test]
    fn sound_merge_keeps_other_settings() {
        let merged = merge_sound(
            Some(br#"{"video":{"fov":90},"sound":{"music":0.5,"record":0.1}}"#),
            &[("music".into(), 0.3), ("master".into(), 0.75)],
        );
        let value: Value = serde_json::from_slice(&merged).unwrap();
        assert_eq!(value["video"]["fov"], 90);
        assert_eq!(value["sound"]["music"], 0.3);
        assert_eq!(value["sound"]["master"], 0.75);
        assert_eq!(value["sound"]["record"], 0.1);
        let fresh: Value = serde_json::from_slice(&merge_sound(
            Some(br#"{"sound":7}"#),
            &[("music".into(), 0.0)],
        ))
        .unwrap();
        assert_eq!(fresh["sound"]["music"], 0.0);
    }

    #[test]
    fn server_merge_appends_new_addresses_only() {
        let merged = merge_servers(
            Some(br#"[{"name":"Mine","address":"MC.HYPIXEL.NET","icon":"x"}]"#),
            &[
                server("Hypixel", "mc.hypixel.net", Some(true)),
                server("Other", "other.org", Some(false)),
                server("Third", "third.org", None),
            ],
        );
        let value: Value = serde_json::from_slice(&merged).unwrap();
        assert_eq!(
            value,
            serde_json::json!([
                {"name": "Mine", "address": "MC.HYPIXEL.NET", "icon": "x"},
                {"name": "Other", "address": "other.org", "packs": "disabled"},
                {"name": "Third", "address": "third.org"}
            ])
        );
        let full: Vec<ServerImport> = (0..MAX_SERVERS + 6)
            .map(|n| server("S", &format!("s{n}.net"), None))
            .collect();
        let value: Vec<Value> = serde_json::from_slice(&merge_servers(None, &full)).unwrap();
        assert_eq!(value.len(), MAX_SERVERS);
    }
}
