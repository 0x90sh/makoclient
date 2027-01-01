use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use mako_mods::{MAX_SERVERS, MAX_SERVERS_FILE_BYTES};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

const PING_TIMEOUT: Duration = Duration::from_secs(3);
const MAX_ADDRESS: usize = 255;
const MAX_NAME: usize = 64;
const MAX_ICON: usize = 64 * 1024;
const ICON_PREFIX: &str = "data:image/png;base64,";
const DEFAULT_PORT: u16 = 25565;
const MAX_SAVED_NAME: usize = 32;
const MAX_SAVED_ADDRESS: usize = 128;
const SERVERS_FILE: &str = "servers.json";
const TEMP_FILE: &str = "servers.json.launcher.tmp";

#[derive(Deserialize)]
struct Entry {
    name: String,
    address: String,
    #[serde(default)]
    icon: Option<String>,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    pub index: usize,
    pub name: String,
    pub address: String,
    pub icon: Option<String>,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reach {
    pub online: Option<i32>,
    pub max: Option<i32>,
    pub latency_ms: Option<u64>,
}

pub fn game_config_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("MAKO_CONFIG_DIR").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    if cfg!(windows) {
        return std::env::var_os("APPDATA").map(|p| PathBuf::from(p).join("mako-client"));
    }
    let home = std::env::var_os("HOME").map(PathBuf::from);
    if cfg!(target_os = "macos") {
        return home.map(|h| h.join("Library/Application Support/mako-client"));
    }
    std::env::var_os("XDG_CONFIG_HOME")
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .or_else(|| home.map(|h| h.join(".config")))
        .map(|d| d.join("mako-client"))
}

pub fn load(dir: Option<&Path>) -> Vec<Saved> {
    let Some(text) = dir.and_then(|dir| read_text(&dir.join(SERVERS_FILE)).ok().flatten()) else {
        return Vec::new();
    };
    let Ok(entries) = serde_json::from_str::<Vec<Value>>(&text) else {
        return Vec::new();
    };
    entries
        .into_iter()
        .enumerate()
        .filter_map(|(index, value)| Some((index, serde_json::from_value::<Entry>(value).ok()?)))
        .filter(|(_, entry)| valid_address(&entry.address))
        .map(|(index, entry)| Saved {
            index,
            name: entry.name.chars().take(MAX_NAME).collect(),
            address: entry.address,
            icon: entry.icon.filter(|icon| valid_icon(icon)),
        })
        .collect()
}

pub fn add(dir: &Path, name: &str, address: &str) -> Result<()> {
    let (name, address) = checked(name, address)?;
    let mut entries = read_entries(dir)?;
    if entries.len() >= MAX_SERVERS {
        bail!("You can save up to {MAX_SERVERS} servers.");
    }
    let mut entry = Map::new();
    entry.insert("name".into(), Value::String(name));
    entry.insert("address".into(), Value::String(address));
    entries.push(Value::Object(entry));
    write_entries(dir, &entries)
}

pub fn edit(dir: &Path, index: usize, current: &str, name: &str, address: &str) -> Result<()> {
    let (name, address) = checked(name, address)?;
    let mut entries = read_entries(dir)?;
    let entry = matching(&mut entries, index, current)?;
    entry.insert("name".into(), Value::String(name));
    entry.insert("address".into(), Value::String(address));
    write_entries(dir, &entries)
}

pub fn remove(dir: &Path, index: usize, current: &str) -> Result<()> {
    let mut entries = read_entries(dir)?;
    matching(&mut entries, index, current)?;
    entries.remove(index);
    write_entries(dir, &entries)
}

pub fn valid_address(address: &str) -> bool {
    !address.is_empty()
        && address.len() <= MAX_ADDRESS
        && !address.starts_with('-')
        && address
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ':'))
        && split(address).is_ok()
}

fn checked(name: &str, address: &str) -> Result<(String, String)> {
    let name: String = name.trim().chars().filter(|c| !c.is_control()).collect();
    let address = address.trim();
    if name.is_empty() {
        bail!("Give the server a name.");
    }
    if name.chars().count() > MAX_SAVED_NAME {
        bail!("Keep the server name to {MAX_SAVED_NAME} characters.");
    }
    if address.len() > MAX_SAVED_ADDRESS || !valid_address(address) {
        bail!("That server address is not valid.");
    }
    Ok((name, address.to_string()))
}

fn matching<'a>(
    entries: &'a mut [Value],
    index: usize,
    current: &str,
) -> Result<&'a mut Map<String, Value>> {
    entries
        .get_mut(index)
        .and_then(Value::as_object_mut)
        .filter(|entry| entry.get("address").and_then(Value::as_str) == Some(current))
        .context("The server list changed. Reload it and try again.")
}

fn read_text(path: &Path) -> Result<Option<String>> {
    match std::fs::metadata(path) {
        Ok(meta) if meta.len() > MAX_SERVERS_FILE_BYTES => {
            bail!("The saved server list is too large.")
        }
        Ok(_) => std::fs::read_to_string(path)
            .map(Some)
            .context("The saved server list could not be read."),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).context("The saved server list could not be read."),
    }
}

fn read_entries(dir: &Path) -> Result<Vec<Value>> {
    let Some(text) = read_text(&dir.join(SERVERS_FILE))? else {
        return Ok(Vec::new());
    };
    serde_json::from_str(&text)
        .context("The saved server list is damaged. Fix it in the game first.")
}

fn write_entries(dir: &Path, entries: &[Value]) -> Result<()> {
    std::fs::create_dir_all(dir).context("The game settings folder could not be created.")?;
    let text = serde_json::to_string_pretty(entries)?;
    let temp = dir.join(TEMP_FILE);
    std::fs::write(&temp, text).context("The saved server list could not be written.")?;
    std::fs::rename(&temp, dir.join(SERVERS_FILE)).map_err(|error| {
        std::fs::remove_file(&temp).ok();
        anyhow::Error::new(error).context("The saved server list could not be replaced.")
    })
}

fn valid_icon(icon: &str) -> bool {
    icon.len() <= MAX_ICON
        && icon.strip_prefix(ICON_PREFIX).is_some_and(|payload| {
            !payload.is_empty()
                && payload
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='))
        })
}

fn split(address: &str) -> Result<(&str, u16)> {
    let (host, port) = match address.rsplit_once(':') {
        Some((host, port)) => (host, port.parse().context("invalid port")?),
        None => (address, DEFAULT_PORT),
    };
    if host.is_empty() || host.contains(':') {
        bail!("invalid server address");
    }
    Ok((host, port))
}

pub fn ping(address: &str) -> Result<Reach> {
    if !valid_address(address) {
        bail!("invalid server address");
    }
    let (host, port) = split(address)?;
    let explicit = address.contains(':');
    let endpoint = mako_protocol::resolve::resolve(host, explicit.then_some(port));
    let status = mako_protocol::status::ping(&endpoint.host, endpoint.port, PING_TIMEOUT)
        .with_context(|| format!("{address} did not answer"))?;
    Ok(Reach {
        online: status.players.as_ref().map(|p| p.online),
        max: status.players.as_ref().map(|p| p.max),
        latency_ms: status
            .latency
            .map(|latency| u64::try_from(latency.as_millis()).unwrap_or(u64::MAX)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(dir: &Path) -> Vec<(usize, String, String)> {
        load(Some(dir))
            .into_iter()
            .map(|s| (s.index, s.name, s.address))
            .collect()
    }

    fn stored(dir: &Path) -> Vec<Value> {
        let text = std::fs::read_to_string(dir.join(SERVERS_FILE)).unwrap_or_default();
        serde_json::from_str(&text).unwrap_or_default()
    }

    #[test]
    fn accepts_only_plain_addresses() {
        assert!(valid_address("mc.hypixel.net"));
        assert!(valid_address("127.0.0.1:25570"));
        assert!(!valid_address(""));
        assert!(!valid_address("--headless"));
        assert!(!valid_address("host:99999"));
        assert!(!valid_address("a b"));
        assert!(!valid_address("::1"));
        assert_eq!(split("example.org").ok(), Some(("example.org", 25565)));
    }

    #[test]
    fn loads_valid_servers_with_their_file_index_and_safe_icons() -> Result<()> {
        let dir = tempfile::tempdir()?;
        std::fs::write(
            dir.path().join(SERVERS_FILE),
            r#"[
                {"name": "Bad", "address": "--connect"},
                {"name": "One", "address": "one.example", "icon": "data:image/png;base64,AAAA"},
                {"name": "Two", "address": "two.example:25570", "icon": "javascript:alert(1)"},
                {"address": "nameless.example"},
                {"name": "Three", "address": "three.example"},
                {"name": "Four", "address": "four.example"}
            ]"#,
        )?;
        let list = load(Some(dir.path()));
        assert_eq!(
            list.iter()
                .map(|s| (s.index, s.name.as_str()))
                .collect::<Vec<_>>(),
            [(1, "One"), (2, "Two"), (4, "Three"), (5, "Four")]
        );
        assert_eq!(list[0].icon.as_deref(), Some("data:image/png;base64,AAAA"));
        assert_eq!(list[1].icon, None);
        assert!(load(None).is_empty());
        Ok(())
    }

    #[test]
    fn adds_to_a_missing_list_and_round_trips() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let config = dir.path().join("mako-client");
        add(&config, "  Hypixel ", " mc.hypixel.net ")?;
        add(&config, "Local", "127.0.0.1:25570")?;
        assert_eq!(
            names(&config),
            [
                (0, "Hypixel".to_string(), "mc.hypixel.net".to_string()),
                (1, "Local".to_string(), "127.0.0.1:25570".to_string()),
            ]
        );
        assert!(!config.join(TEMP_FILE).exists());
        let text = std::fs::read_to_string(config.join(SERVERS_FILE))?;
        let game: Vec<Value> = serde_json::from_str(&text)?;
        assert_eq!(
            game[0],
            serde_json::json!({"name": "Hypixel", "address": "mc.hypixel.net"})
        );
        Ok(())
    }

    #[test]
    fn edits_keep_the_fields_the_game_owns() -> Result<()> {
        let dir = tempfile::tempdir()?;
        std::fs::write(
            dir.path().join(SERVERS_FILE),
            r#"[{"name": "Old", "address": "old.example", "icon": "data:image/png;base64,AAAA", "packs": "Enabled"}]"#,
        )?;
        edit(dir.path(), 0, "old.example", "New", "new.example:25570")?;
        assert_eq!(
            stored(dir.path()),
            [serde_json::json!({
                "name": "New",
                "address": "new.example:25570",
                "icon": "data:image/png;base64,AAAA",
                "packs": "Enabled"
            })]
        );
        Ok(())
    }

    #[test]
    fn removes_only_the_expected_entry() -> Result<()> {
        let dir = tempfile::tempdir()?;
        add(dir.path(), "One", "one.example")?;
        add(dir.path(), "Two", "two.example")?;
        add(dir.path(), "Three", "three.example")?;
        assert!(remove(dir.path(), 1, "three.example").is_err());
        assert!(remove(dir.path(), 9, "two.example").is_err());
        remove(dir.path(), 1, "two.example")?;
        assert_eq!(
            names(dir.path()),
            [
                (0, "One".to_string(), "one.example".to_string()),
                (1, "Three".to_string(), "three.example".to_string()),
            ]
        );
        Ok(())
    }

    #[test]
    fn rejects_bad_input_and_keeps_a_damaged_list() -> Result<()> {
        let dir = tempfile::tempdir()?;
        assert!(add(dir.path(), "", "one.example").is_err());
        assert!(add(dir.path(), "Name", "--connect").is_err());
        assert!(add(dir.path(), "Name", "a b").is_err());
        assert!(add(dir.path(), &"x".repeat(MAX_SAVED_NAME + 1), "one.example").is_err());
        assert!(!dir.path().join(SERVERS_FILE).exists());
        std::fs::write(dir.path().join(SERVERS_FILE), "not json")?;
        assert!(add(dir.path(), "One", "one.example").is_err());
        assert!(edit(dir.path(), 0, "one.example", "One", "two.example").is_err());
        assert_eq!(
            std::fs::read_to_string(dir.path().join(SERVERS_FILE))?,
            "not json"
        );
        Ok(())
    }

    #[test]
    fn a_long_list_is_listed_and_changed_without_losing_entries() -> Result<()> {
        let dir = tempfile::tempdir()?;
        for i in 0..100 {
            add(dir.path(), &format!("S{i}"), &format!("s{i}.example"))?;
        }
        assert_eq!(load(Some(dir.path())).len(), 100);
        remove(dir.path(), 70, "s70.example")?;
        assert_eq!(stored(dir.path()).len(), 99);
        Ok(())
    }

    #[test]
    fn stops_at_the_game_limit() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let full: Vec<Value> = (0..MAX_SERVERS)
            .map(|i| serde_json::json!({"name": format!("S{i}"), "address": format!("s{i}.example")}))
            .collect();
        std::fs::write(dir.path().join(SERVERS_FILE), serde_json::to_string(&full)?)?;
        assert!(add(dir.path(), "More", "more.example").is_err());
        assert_eq!(stored(dir.path()).len(), MAX_SERVERS);
        Ok(())
    }
}
