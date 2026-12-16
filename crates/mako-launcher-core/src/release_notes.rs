//! The launcher's changelog: the notes of this version's GitHub release, so the text never goes stale. They are
//! fetched once per version and kept next to the preferences; an offline start shows the kept copy.

use std::fs;
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

const RELEASES: &str = "https://api.github.com/repos/makoclient/makoclient/releases/tags/v";
pub const RELEASES_PAGE: &str = "https://github.com/makoclient/makoclient/releases";
const USER_AGENT: &str = concat!("MakoLauncher/", env!("MAKO_RELEASE_VERSION"));
const CACHE: &str = "release-notes.json";
/// Release notes are a few KB; anything far larger is not a release body.
const MAX_BODY: usize = 256 * 1024;
const MAX_NOTES: usize = 40;

/// One line of the notes: a section heading ("Fixes") or an entry under it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Note {
    pub text: String,
    pub heading: bool,
}

#[derive(Serialize, Deserialize)]
struct Cached {
    version: String,
    notes: Vec<Note>,
}

#[derive(Deserialize)]
struct Release {
    #[serde(default)]
    body: Option<String>,
}

/// Turns a release body (GitHub Markdown) into headings and entries. Only `#` headings and `-`/`*` list items are
/// kept; bold and code marks are dropped, links keep their text, and the trailing pull request numbers ("(#307)") are dropped.
pub fn parse(body: &str) -> Vec<Note> {
    let mut notes = Vec::new();
    for line in body.lines() {
        let line = line.trim();
        let (text, heading) = if let Some(rest) = line.strip_prefix('#') {
            (rest.trim_start_matches('#'), true)
        } else if let Some(rest) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
            (rest, false)
        } else {
            continue;
        };
        let text = plain(text);
        if !text.is_empty() {
            notes.push(Note { text, heading });
        }
        if notes.len() >= MAX_NOTES {
            break;
        }
    }
    // A heading with no entries under it says nothing.
    let mut kept: Vec<Note> = Vec::with_capacity(notes.len());
    for note in notes {
        if note.heading && kept.last().is_some_and(|last| last.heading) {
            kept.pop();
        }
        kept.push(note);
    }
    if kept.last().is_some_and(|last| last.heading) {
        kept.pop();
    }
    kept
}

fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '*' | '`' | '[' => {}
            ']' if chars.peek() == Some(&'(') => {
                // Skips the link target.
                for skipped in chars.by_ref() {
                    if skipped == ')' {
                        break;
                    }
                }
            }
            _ => out.push(c),
        }
    }
    let text = out.trim();
    let dot = text.ends_with('.');
    let mut text = text.trim_end_matches('.').to_owned();
    // "(#307)", "(#298, #300)" at the end.
    if text.ends_with(')')
        && let Some(open) = text.rfind(" (#")
    {
        text.truncate(open);
    }
    let mut text = text.trim().trim_end_matches(':').trim().to_owned();
    if dot && !text.is_empty() {
        text.push('.');
    }
    text
}

/// Opens the releases page in the browser.
pub fn open_releases_page() -> std::io::Result<()> {
    crate::crash::spawn_opener(std::ffi::OsStr::new(RELEASES_PAGE))
}

/// The kept notes when they belong to `version`.
pub fn cached(dir: &Path, version: &str) -> Option<Vec<Note>> {
    let bytes = fs::read(dir.join(CACHE)).ok()?;
    let cached: Cached = serde_json::from_slice(&bytes).ok()?;
    (cached.version == version).then_some(cached.notes)
}

/// Fetches the notes of `version` from GitHub and keeps them in `dir`.
pub fn fetch(dir: &Path, version: &str) -> Result<Vec<Note>> {
    if version.is_empty()
        || !version
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || ".-+".contains(c))
    {
        bail!("This build has no release version.");
    }
    let http = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(15))
        .user_agent(USER_AGENT)
        .build()
        .context("Could not start the download client.")?;
    let response = http
        .get(format!("{RELEASES}{version}"))
        .header("Accept", "application/vnd.github+json")
        .send()
        .context("Could not reach GitHub.")?;
    if !response.status().is_success() {
        bail!("GitHub has no release {version}.");
    }
    let bytes = response
        .bytes()
        .context("Could not read the release notes.")?;
    if bytes.len() > MAX_BODY {
        bail!("The release notes are too large.");
    }
    let release: Release =
        serde_json::from_slice(&bytes).context("The release notes could not be read.")?;
    let notes = parse(release.body.as_deref().unwrap_or_default());
    let cached = Cached {
        version: version.to_owned(),
        notes: notes.clone(),
    };
    if let Ok(json) = serde_json::to_vec(&cached) {
        let _ = fs::create_dir_all(dir);
        let _ = fs::write(dir.join(CACHE), json);
    }
    Ok(notes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(text: &str) -> Note {
        Note {
            text: text.into(),
            heading: false,
        }
    }

    fn heading(text: &str) -> Note {
        Note {
            text: text.into(),
            heading: true,
        }
    }

    #[test]
    fn a_release_body_becomes_headings_and_entries() {
        let body = "### Fixes\r\n- Item icons keep their **full** resolution (#307).\r\n- Riding: a leash no longer mounts you (#298, #300)\r\n\r\n### 1.21.11 preview (Dev build)\r\n* Chat hover and [click events](https://example.com/x) (#308).\r\nPlain text is left out.\r\n### Empty\r\n";
        assert_eq!(
            parse(body),
            [
                heading("Fixes"),
                entry("Item icons keep their full resolution."),
                entry("Riding: a leash no longer mounts you"),
                heading("1.21.11 preview (Dev build)"),
                entry("Chat hover and click events."),
            ]
        );
    }

    #[test]
    fn names_with_underscores_stay_whole() {
        assert_eq!(
            parse("- Uses `render_distance` now"),
            [entry("Uses render_distance now")]
        );
        assert!(parse("").is_empty());
        assert!(parse("## Only a heading").is_empty());
    }

    #[test]
    fn the_cache_is_for_one_version() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(cached(dir.path(), "0.1.31"), None);
        let json = serde_json::to_vec(&Cached {
            version: "0.1.31".into(),
            notes: vec![entry("A")],
        })
        .unwrap();
        fs::write(dir.path().join(CACHE), json).unwrap();
        assert_eq!(cached(dir.path(), "0.1.31"), Some(vec![entry("A")]));
        assert_eq!(cached(dir.path(), "0.1.32"), None);
        assert!(fetch(dir.path(), "../x").is_err());
    }
}
