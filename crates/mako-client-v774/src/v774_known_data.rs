//! The registry entries of the game's own data pack (`data/minecraft/<registry>/<name>.json` in
//! the player's 1.21.11 jar), for servers that send them as names only.

use std::sync::{Arc, Mutex, PoisonError};

use mako_assets::{MinecraftDir, VersionJar};
use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::{KnownData, KnownDataHook};
use serde_json::Value;

use crate::v774_game::VERSION_ID;

struct JarData(Mutex<VersionJar>);

impl KnownData for JarData {
    fn entry(&self, registry: &str, id: &str) -> Option<Nbt> {
        let path = entry_path(registry, id)?;
        let mut jar = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let bytes = jar.read(&path).ok()?;
        match serde_json::from_slice(&bytes) {
            Ok(value) => nbt(&value),
            Err(error) => {
                log::warn!("cannot read {path}: {error}");
                None
            }
        }
    }
}

/// The data pack of the installed game. Without one the client knows no pack, and the server
/// sends everything.
pub fn known_data() -> KnownDataHook {
    match MinecraftDir::locate().and_then(|dir| dir.version(VERSION_ID)) {
        Ok(jar) => KnownDataHook(Some(Arc::new(JarData(Mutex::new(jar))))),
        Err(error) => {
            log::warn!("cannot read the game's data pack: {error}");
            KnownDataHook(None)
        }
    }
}

fn entry_path(registry: &str, id: &str) -> Option<String> {
    let registry = registry.strip_prefix("minecraft:")?;
    let id = id.strip_prefix("minecraft:")?;
    let plain = |part: &str| {
        part.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_-/".contains(&b))
    };
    (plain(registry) && plain(id)).then(|| format!("data/minecraft/{registry}/{id}.json"))
}

fn nbt(value: &Value) -> Option<Nbt> {
    Some(match value {
        Value::Null => return None,
        Value::Bool(flag) => Nbt::Byte(i8::from(*flag)),
        Value::Number(number) => match number.as_i64() {
            Some(whole) => i32::try_from(whole).map_or(Nbt::Long(whole), Nbt::Int),
            None => Nbt::Double(number.as_f64()?),
        },
        Value::String(text) => Nbt::String(text.clone()),
        Value::Array(items) => Nbt::List(items.iter().filter_map(nbt).collect()),
        Value::Object(fields) => Nbt::Compound(
            fields
                .iter()
                .filter_map(|(key, field)| Some((key.clone(), nbt(field)?)))
                .collect(),
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_games_own_plain_names_have_a_file() {
        assert_eq!(
            entry_path("minecraft:worldgen/biome", "minecraft:plains").as_deref(),
            Some("data/minecraft/worldgen/biome/plains.json")
        );
        assert_eq!(entry_path("minecraft:chat_type", "custom:chat"), None);
        assert_eq!(entry_path("custom:things", "minecraft:chat"), None);
        assert_eq!(entry_path("minecraft:..", "minecraft:chat"), None);
        assert_eq!(entry_path("minecraft:chat_type", "minecraft:../x"), None);
    }

    #[test]
    fn json_becomes_the_nbt_a_server_would_send() {
        let value = serde_json::json!({
            "height": 384, "min_y": -64, "ambient_light": 0.5, "has_skylight": true,
            "seed": 9_000_000_000i64, "list": ["a"], "none": null
        });
        let tag = nbt(&value).unwrap();
        assert_eq!(tag.get("height"), Some(&Nbt::Int(384)));
        assert_eq!(tag.get("min_y"), Some(&Nbt::Int(-64)));
        assert_eq!(tag.get("ambient_light"), Some(&Nbt::Double(0.5)));
        assert_eq!(tag.get("has_skylight"), Some(&Nbt::Byte(1)));
        assert_eq!(tag.get("seed"), Some(&Nbt::Long(9_000_000_000)));
        assert_eq!(
            tag.get("list"),
            Some(&Nbt::List(vec![Nbt::String("a".into())]))
        );
        assert_eq!(tag.get("none"), None);
    }
}
