use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const SCHEMA: u32 = 1;
pub const BASE_URL: &str = "https://peakstone.app/api/mako/v1";
pub const MAX_SNAPSHOT_BYTES: usize = 32 * 1024 * 1024;
pub const MAX_PACKAGE_BYTES: u64 = 25 * 1024 * 1024;
/// Highest Mako mod API this launcher can run.
pub const MAKO_API: u32 = 1;
pub const PERMISSIONS: &[&str] = &[
    "hud",
    "input",
    "player_state",
    "config",
    "player_skin_mesh",
    "world_map",
    "world_entities",
    "camera",
];

#[derive(Debug, Error)]
pub enum CatalogError {
    #[error("the snapshot is larger than {MAX_SNAPSHOT_BYTES} bytes")]
    TooLarge,
    #[error("the snapshot is not valid JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("unsupported snapshot schema {0}")]
    Schema(u32),
    #[error("the snapshot cursor {0:?} is not valid")]
    Cursor(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct Snapshot {
    pub schema: u32,
    pub generated: String,
    pub cursor: String,
    #[serde(default)]
    pub projects: Vec<Project>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct Project {
    pub id: String,
    pub content_type: String,
    pub name: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub built_in: bool,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub page: String,
    #[serde(default)]
    pub categories: Vec<String>,
    #[serde(default)]
    pub license: String,
    #[serde(default)]
    pub versions: Vec<Version>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct Version {
    pub version: String,
    pub game_versions: Vec<String>,
    pub mako_api: u32,
    pub content_type: String,
    #[serde(default)]
    pub file: Option<FileRef>,
    #[serde(default)]
    pub signature: Option<String>,
    #[serde(default)]
    pub key_id: Option<String>,
    #[serde(default)]
    pub permissions: Vec<String>,
    #[serde(default)]
    pub released: String,
    #[serde(default)]
    pub changelog: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct FileRef {
    pub url: String,
    pub sha256: String,
    pub size: u64,
}

/// `[a-z0-9-]{2,40}`, no leading, trailing or doubled hyphen.
pub fn valid_id(id: &str) -> bool {
    (2..=40).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !id.starts_with('-')
        && !id.ends_with('-')
        && !id.contains("--")
}

/// The catalog id of a built-in mod: Mako's id (`toggle_sprint`) with `_` written as `-` (`toggle-sprint`).
pub fn catalog_id(builtin_id: &str) -> String {
    builtin_id.replace('_', "-")
}

fn small_number(part: &str) -> bool {
    (1..=4).contains(&part.len())
        && part.bytes().all(|b| b.is_ascii_digit())
        && (part == "0" || !part.starts_with('0'))
}

/// `1.8.9`, `1.21.11`, `26.1` or a whole line `26.x`.
pub fn valid_game_version(v: &str) -> bool {
    let parts: Vec<&str> = v.split('.').collect();
    match parts.as_slice() {
        [major, "x"] => small_number(major),
        [major, minor] => small_number(major) && small_number(minor),
        [major, minor, patch] => small_number(major) && small_number(minor) && small_number(patch),
        _ => false,
    }
}

/// A version string safe to use as a file name: 1 to 64 of `[0-9A-Za-z.+-]`, starting with a digit.
pub fn valid_version(v: &str) -> bool {
    (1..=64).contains(&v.len())
        && v.starts_with(|c: char| c.is_ascii_digit())
        && v.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'+' || b == b'-')
        && !v.contains("..")
}

pub fn parse_cursor(cursor: &str) -> Option<u64> {
    let digits = cursor.strip_prefix("c_")?;
    if digits.is_empty() || digits.len() > 15 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

fn sha256_hex(v: &str) -> bool {
    v.len() == 64
        && v.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn usable_version(v: &Version, built_in: bool) -> bool {
    if !valid_version(&v.version)
        || v.game_versions.is_empty()
        || !v.game_versions.iter().all(|g| valid_game_version(g))
    {
        return false;
    }
    match (&v.file, built_in) {
        (None, true) => true,
        (None, false) => false,
        (Some(f), _) => {
            f.url.starts_with("https://")
                && sha256_hex(&f.sha256)
                && f.size > 0
                && f.size <= MAX_PACKAGE_BYTES
                && v.signature.is_some()
                && v.key_id.is_some()
        }
    }
}

/// Does a version that lists `supported` run on the concrete game version `game`? Exact match, or a line entry
/// (`26.x`) covering every `26.*`.
pub fn supports_game(supported: &[String], game: &str) -> bool {
    let line = game.split('.').next().unwrap_or(game);
    supported
        .iter()
        .any(|g| g == game || g.strip_suffix(".x") == Some(line))
}

#[derive(Deserialize)]
struct Envelope {
    schema: u32,
    generated: String,
    cursor: String,
    #[serde(default)]
    projects: Vec<serde_json::Value>,
}

/// One project, decoded on its own; each version is decoded on its own too, so a malformed version drops only itself.
fn decode_project(mut value: serde_json::Value) -> Option<Project> {
    let versions = match value.as_object_mut()?.remove("versions") {
        Some(serde_json::Value::Array(v)) => v,
        _ => Vec::new(),
    };
    let mut project: Project = serde_json::from_value(value).ok()?;
    if !valid_id(&project.id) {
        return None;
    }
    project.versions = versions
        .into_iter()
        .filter_map(|v| serde_json::from_value::<Version>(v).ok())
        .filter(|v| usable_version(v, project.built_in))
        .collect();
    Some(project)
}

impl Snapshot {
    /// Parses a snapshot. Projects and versions that are malformed or break the contract are dropped one by one, so
    /// one bad entry never hides the rest of the catalog; unknown fields are ignored.
    pub fn parse(body: &[u8]) -> Result<Snapshot, CatalogError> {
        if body.len() > MAX_SNAPSHOT_BYTES {
            return Err(CatalogError::TooLarge);
        }
        let envelope: Envelope = serde_json::from_slice(body)?;
        if envelope.schema != SCHEMA {
            return Err(CatalogError::Schema(envelope.schema));
        }
        if parse_cursor(&envelope.cursor).is_none() {
            return Err(CatalogError::Cursor(envelope.cursor));
        }
        let mut seen = std::collections::HashSet::new();
        let projects = envelope
            .projects
            .into_iter()
            .filter_map(decode_project)
            .filter(|p| seen.insert(p.id.clone()))
            .collect();
        Ok(Snapshot {
            schema: envelope.schema,
            generated: envelope.generated,
            cursor: envelope.cursor,
            projects,
        })
    }

    pub fn cursor_seq(&self) -> u64 {
        parse_cursor(&self.cursor).unwrap_or(0)
    }

    pub fn project(&self, id: &str) -> Option<&Project> {
        self.projects.iter().find(|p| p.id == id)
    }

    pub fn version(&self, id: &str, version: &str) -> Option<(&Project, &Version)> {
        let project = self.project(id)?;
        let v = project.versions.iter().find(|v| v.version == version)?;
        Some((project, v))
    }
}
