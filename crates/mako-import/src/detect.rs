use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde_json::Value;

use crate::env::Env;
use crate::reader::{read_text, valid_name};
use crate::report::{Client, Install, Support};

const LEGACY_VERSION: &str = "1.8.9";

struct DawnProfile {
    id: String,
    version: Option<String>,
    modified: Option<SystemTime>,
}

pub fn detect(env: &Env) -> Vec<Install> {
    let mut found = Vec::new();
    found.extend(lunar(env));
    found.extend(dawn(env));
    found.extend(badlion(env));
    found.extend(labymod(env));
    found.extend(vanilla(env));
    found
}

fn install(client: Client, game_dir: PathBuf) -> Install {
    Install {
        client,
        game_dir,
        shared_dir: None,
        profile: None,
        minecraft_version: None,
        support: Support::Supported,
    }
}

fn lunar(env: &Env) -> Option<Install> {
    let root = env.home.as_ref()?.join(".lunarclient");
    if !root.is_dir() {
        return None;
    }
    let mut found = install(Client::Lunar, root);
    found.shared_dir = env.vanilla_minecraft();
    Some(found)
}

fn dawn_profiles(profiles: &Path) -> Vec<DawnProfile> {
    let Ok(entries) = std::fs::read_dir(profiles) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for entry in entries.flatten() {
        let Some(id) = entry.file_name().to_str().map(str::to_string) else {
            continue;
        };
        if !valid_name(&id) {
            continue;
        }
        let file = entry.path().join("profile.json");
        let Ok(text) = read_text(&file) else {
            continue;
        };
        let version = serde_json::from_str::<Value>(&text).ok().and_then(|value| {
            value
                .pointer("/profile/minecraftVersion")
                .or_else(|| value.get("minecraftVersion"))?
                .as_str()
                .map(str::to_string)
        });
        let modified = std::fs::metadata(&file)
            .and_then(|meta| meta.modified())
            .ok();
        found.push(DawnProfile {
            id,
            version,
            modified,
        });
    }
    found
}

fn dawn(env: &Env) -> Option<Install> {
    let profiles = env.config_base()?.join(".dawn").join("profiles");
    let all = dawn_profiles(&profiles);
    let legacy: Vec<&DawnProfile> = all
        .iter()
        .filter(|profile| profile.version.as_deref() == Some(LEGACY_VERSION))
        .collect();
    let pool = if legacy.is_empty() {
        all.iter().collect()
    } else {
        legacy
    };
    let best = pool
        .into_iter()
        .max_by(|a, b| a.modified.cmp(&b.modified).then_with(|| a.id.cmp(&b.id)))?;
    let mut found = install(Client::Dawn, profiles.join(&best.id).join(".minecraft"));
    found.profile = Some(best.id.clone());
    found.minecraft_version = best.version.clone();
    Some(found)
}

fn badlion(env: &Env) -> Option<Install> {
    let game_dir = env.vanilla_minecraft()?;
    let markers = [
        env.config_base().map(|base| base.join(".badlion")),
        env.config_base().map(|base| base.join("Badlion Client")),
        Some(game_dir.join("bac")),
    ];
    markers
        .into_iter()
        .flatten()
        .any(|path| path.is_dir())
        .then(|| install(Client::Badlion, game_dir))
}

fn labymod(env: &Env) -> Option<Install> {
    let game_dir = env.vanilla_minecraft()?;
    let found = ["LabyMod", "labymod-neo"]
        .iter()
        .any(|name| game_dir.join(name).is_dir());
    found.then(|| install(Client::Labymod, game_dir))
}

fn vanilla(env: &Env) -> Option<Install> {
    let dir = env.vanilla_minecraft()?;
    dir.join("options.txt")
        .is_file()
        .then(|| install(Client::Vanilla, dir))
}
