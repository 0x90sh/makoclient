//! The registry entries of the game's own data pack (`data/minecraft/<registry>/<name>.json` in
//! the player's 1.21.11 jar), for servers that send them as names only.

use std::sync::{Arc, Mutex, PoisonError};

use mako_assets::{MinecraftDir, VersionJar};
use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::{KnownData, KnownDataHook};

use crate::v774_game::VERSION_ID;

struct JarData(Mutex<VersionJar>);

impl KnownData for JarData {
    fn entry(&self, registry: &str, id: &str) -> Option<Nbt> {
        let path = entry_path(registry, id)?;
        let mut jar = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let bytes = jar.read(&path).ok()?;
        match serde_json::from_slice(&bytes) {
            Ok(value) => Nbt::from_json(&value),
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
}
