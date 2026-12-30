//! The launcher's changelog: the notes of all releases, from our own server, so the text never goes stale. They are
//! kept next to the preferences; an offline start shows the kept copy.

use std::fs;
use std::io::Read;
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use mako_auth::MAKO_API;
use serde::{Deserialize, Serialize};

const USER_AGENT: &str = concat!("MakoLauncher/", env!("MAKO_RELEASE_VERSION"));
const CACHE: &str = "releases.json";
/// The copy of one release that older launchers kept.
const OLD_CACHE: &str = "release-notes.json";
/// Release notes are a few KB each; anything far larger is not a list of them.
const MAX_BODY: u64 = 1024 * 1024;
const MAX_NOTES: usize = 40;
/// How long a kept copy that knows this launcher's version is used without asking again.
const FRESH: Duration = Duration::from_secs(6 * 60 * 60);

/// One line of the notes: a section heading ("Fixes") or an entry under it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub text: String,
    pub heading: bool,
}

/// The notes of one release and when it was published ("2026-12-15T17:00:36Z").
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    pub published: Option<String>,
    pub notes: Vec<Note>,
}

/// The server's answer, newest first. It is kept as it came, but only with the fields used here.
#[derive(Serialize, Deserialize)]
struct Answer {
    releases: Vec<Published>,
}

#[derive(Serialize, Deserialize)]
struct Published {
    version: String,
    #[serde(default)]
    published_at: Option<String>,
    /// Markdown.
    #[serde(default)]
    notes: String,
}

/// What kind of change a highlight is, from its section ("### Fixes") or, without one, from its words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    New,
    Fix,
    Faster,
    /// The Dev build's preview of the next game version.
    Preview,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Self::New => "New",
            Self::Fix => "Fix",
            Self::Faster => "Faster",
            Self::Preview => "Preview",
        }
    }

    /// The kind a section heading names, or `None` for a heading by topic ("Game", "Launcher").
    pub fn of_heading(heading: &str) -> Option<Self> {
        let heading = heading.to_lowercase();
        let has = |words: &[&str]| words.iter().any(|word| heading.contains(word));
        if has(&["preview", "dev build", "experimental"]) {
            Some(Self::Preview)
        } else if has(&["fix", "bug"]) {
            Some(Self::Fix)
        } else if has(&["perf", "faster", "speed"]) {
            Some(Self::Faster)
        } else if has(&["new", "added", "feature"]) {
            Some(Self::New)
        } else {
            None
        }
    }

    fn of_entry(text: &str) -> Self {
        let text = text.to_lowercase();
        let has = |words: &[&str]| words.iter().any(|word| text.contains(word));
        if has(&[
            "faster",
            "cheaper",
            "quicker",
            "stutter",
            "less memory",
            "performance",
        ]) {
            Self::Faster
        } else if has(&[
            "fix ",
            "fixes",
            "fixed a",
            "no longer",
            "now work",
            "now pass",
            "crash",
            "instead of",
            "no more",
        ]) {
            Self::Fix
        } else {
            Self::New
        }
    }
}

/// One entry of the Play page's "What's new": a few words, an optional short line under them, and its kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Highlight {
    pub kind: Kind,
    pub title: String,
    pub detail: String,
}

/// Up to `count` entries for "What's new". A "Highlights" section wins; otherwise the sections take turns, so one
/// long section does not fill the card, and the Dev build's preview comes last.
pub fn highlights(notes: &[Note], count: usize) -> Vec<Highlight> {
    struct Section<'a> {
        heading: &'a str,
        entries: Vec<&'a str>,
    }
    let mut sections: Vec<Section> = Vec::new();
    for note in notes {
        if note.heading {
            sections.push(Section {
                heading: &note.text,
                entries: Vec::new(),
            });
        } else {
            if sections.is_empty() {
                sections.push(Section {
                    heading: "",
                    entries: Vec::new(),
                });
            }
            if let Some(last) = sections.last_mut() {
                last.entries.push(&note.text);
            }
        }
    }
    let make = |kind: Option<Kind>, text: &str| {
        let (title, detail) = shorten(text);
        Highlight {
            kind: kind.unwrap_or_else(|| Kind::of_entry(text)),
            title,
            detail,
        }
    };
    if let Some(section) = sections
        .iter()
        .find(|section| section.heading.to_lowercase().contains("highlight"))
    {
        return section
            .entries
            .iter()
            .take(count)
            .map(|text| make(None, text))
            .collect();
    }
    let mut chosen = Vec::with_capacity(count);
    for preview in [false, true] {
        let turn: Vec<&Section> = sections
            .iter()
            .filter(|section| (Kind::of_heading(section.heading) == Some(Kind::Preview)) == preview)
            .collect();
        let longest = turn.iter().map(|section| section.entries.len()).max();
        for index in 0..longest.unwrap_or(0) {
            for section in &turn {
                if chosen.len() == count {
                    return chosen;
                }
                if let Some(text) = section.entries.get(index) {
                    chosen.push(make(Kind::of_heading(section.heading), text));
                }
            }
        }
    }
    chosen
}

/// "Riding: a leash no longer mounts you, and getting off works" becomes "Riding" over "A leash no longer mounts
/// you". Without a colon the title is the entry's subject ("Item icons in inventories … keep their resolution"
/// becomes "Item icons") and the rest is the short line. The short line is cut at a word to fit one line.
fn shorten(text: &str) -> (String, String) {
    let text = text.trim().trim_end_matches('.');
    if let Some((lead, rest)) = lead(text) {
        return (lead.to_owned(), one_line(first_clause(rest)));
    }
    // A short entry or first clause ("Chat hover and click events") is its own title.
    let clause = first_clause(text);
    if clause.split_whitespace().count() <= TITLE_WORDS + 1 {
        let rest = text[clause.len()..].trim_start_matches([',', ';', ' ']);
        let rest = rest.strip_prefix("and ").unwrap_or(rest);
        return (clause.to_owned(), one_line(rest));
    }
    let title = subject(text);
    let mut rest = text[title.len()..].trim_start_matches([',', ';', ' ']);
    // "Boats are solid" reads "Boats" over "Solid".
    for be in ["is ", "are ", "was ", "were "] {
        if let Some(after) = rest.strip_prefix(be) {
            rest = after;
            break;
        }
    }
    (title.to_owned(), one_line(rest))
}

/// A title has at most this many words.
const TITLE_WORDS: usize = 4;
/// The short line under a title is cut after about this many characters, at a word.
const DETAIL_CHARS: usize = 44;

/// Words that end the subject of a sentence: verbs and the words that start a clause.
const SUBJECT_ENDS: &[&str] = &[
    "is", "are", "was", "were", "be", "has", "have", "can", "will", "now", "no", "not", "keep",
    "keeps", "work", "works", "move", "moves", "end", "ends", "show", "shows", "run", "runs",
    "get", "gets", "stay", "stays", "use", "uses", "load", "loads", "open", "opens", "start",
    "starts", "pass", "passes", "sit", "sits", "skip", "skips", "wait", "waits", "turn", "turns",
    "go", "goes", "look", "looks", "follow", "follows", "steer", "steers", "appear", "appears",
    "drop", "drops", "come", "comes", "need", "needs", "that", "which", "who", "when", "so", "but",
    "while", "because",
];
/// Words a short title does not end on, and the prepositions a long subject is cut before.
const PREPOSITIONS: &[&str] = &[
    "in", "on", "with", "for", "from", "at", "to", "into", "during", "after", "by",
];
const JOINERS: &[&str] = &["and", "or", "the", "a", "an", "of"];

/// The words of `text` with their byte ranges, and each word lowercased without punctuation around it.
fn words(text: &str) -> Vec<(usize, usize, String)> {
    let mut out = Vec::new();
    let mut start = None;
    for (at, c) in text.char_indices().chain([(text.len(), ' ')]) {
        match (c.is_whitespace(), start) {
            (true, Some(from)) => {
                let word: &str = &text[from..at];
                let bare = word
                    .trim_matches(|c: char| !c.is_alphanumeric())
                    .to_lowercase();
                out.push((from, at, bare));
                start = None;
            }
            (false, None) => start = Some(at),
            _ => {}
        }
    }
    out
}

/// The first noun phrase of `text`, at most `TITLE_WORDS` words: up to the first verb, clause word, bracket or
/// comma that is not inside a list ("held, worn and dropped items" stays one phrase).
fn subject(text: &str) -> &str {
    let words = words(text);
    let mut end = words.len();
    for index in 1..words.len() {
        let (from, _, bare) = &words[index];
        let previous = &text[words[index - 1].0..words[index - 1].1];
        let comma = previous.ends_with(',') || previous.ends_with(';');
        // After a list comma come a word or two and then "and", "or" or another comma.
        let list = comma
            && previous.ends_with(',')
            && words[index..]
                .iter()
                .take(3)
                .enumerate()
                .any(|(n, (f, t, w))| {
                    n > 0 && (w == "and" || w == "or") || text[*f..*t].ends_with(',')
                });
        if SUBJECT_ENDS.contains(&bare.as_str())
            || text[*from..].starts_with('(')
            || (comma && !list)
        {
            end = index;
            break;
        }
    }
    let mut take = end.min(TITLE_WORDS);
    if end > TITLE_WORDS {
        // A long subject is cut before its first preposition ("Item icons | in inventories, in hand …").
        if let Some(at) = (1..=TITLE_WORDS).find(|&i| PREPOSITIONS.contains(&words[i].2.as_str())) {
            take = at;
        }
    }
    // A comma inside the kept words ends the title there.
    if let Some(at) = (0..take).find(|&i| text[words[i].0..words[i].1].ends_with(',')) {
        take = at + 1;
    }
    while take > 1
        && (JOINERS.contains(&words[take - 1].2.as_str())
            || PREPOSITIONS.contains(&words[take - 1].2.as_str()))
    {
        take -= 1;
    }
    text[..words[take - 1].1].trim_end_matches([',', ';'])
}

/// `text` capitalised and, when long, cut after a word with an ellipsis.
fn one_line(text: &str) -> String {
    let text = text.trim().trim_end_matches('.');
    if text.chars().count() <= DETAIL_CHARS {
        return capitalised(text);
    }
    let cut = text
        .char_indices()
        .take_while(|&(at, _)| at <= DETAIL_CHARS)
        .filter(|&(_, c)| c == ' ')
        .map(|(at, _)| at)
        .last()
        .unwrap_or(text.len());
    let kept = text[..cut].trim_end_matches([',', ';', ' ']);
    let kept = words(kept)
        .iter()
        .rev()
        .find(|(_, _, bare)| {
            !JOINERS.contains(&bare.as_str()) && !PREPOSITIONS.contains(&bare.as_str())
        })
        .map_or(kept, |(_, end, _)| {
            kept[..*end].trim_end_matches([',', ';'])
        });
    format!("{}…", capitalised(kept))
}

/// The short topic before a colon ("Riding" in "Riding: a leash no longer mounts you") and the rest.
pub fn lead(text: &str) -> Option<(&str, &str)> {
    let (lead, rest) = text.split_once(": ")?;
    let (lead, rest) = (lead.trim(), rest.trim());
    (!lead.is_empty() && lead.split_whitespace().count() <= 4 && !rest.is_empty())
        .then_some((lead, rest))
}

/// The text up to the first clear break: "; ", ", and ", ", so ", " (", " - " or the end of a sentence. A plain
/// comma is not a break: it is often a list ("held, worn and dropped items").
fn first_clause(text: &str) -> &str {
    let end = [
        "; ", ", and ", ", so ", ", but ", " (", " - ", " – ", " — ", ". ",
    ]
    .iter()
    .filter_map(|mark| text.find(mark))
    .filter(|&at| at > 0)
    .min()
    .unwrap_or(text.len());
    text[..end].trim()
}

fn capitalised(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// When a release came out, said the way a person would: "Today", "2 days ago", "3 weeks ago". `published` is
/// GitHub's time ("2026-12-15T17:00:36Z"); `today` is days since 1970-01-01 (UTC). `None` for a date that cannot
/// be read or lies in the future.
pub fn ago(published: &str, today: i64) -> Option<String> {
    let day = days_from_date(published.get(..10)?)?;
    let days = today.checked_sub(day)?;
    let (count, unit) = match days {
        ..0 => return None,
        0 => return Some("Today".into()),
        1 => return Some("Yesterday".into()),
        2..14 => (days, "day"),
        14..60 => (days / 7, "week"),
        60..365 => (days / 30, "month"),
        _ => (days / 365, "year"),
    };
    Some(format!(
        "{count} {unit}{} ago",
        if count == 1 { "" } else { "s" }
    ))
}

/// Days since 1970-01-01 of "YYYY-MM-DD" (proleptic Gregorian).
fn days_from_date(date: &str) -> Option<i64> {
    let mut parts = date.split('-');
    let year: i64 = parts.next()?.parse().ok()?;
    let month: i64 = parts.next()?.parse().ok()?;
    let day: i64 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let day_of_year = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    Some(era * 146_097 + day_of_era - 719_468)
}

/// Today as days since 1970-01-01 (UTC).
pub fn today() -> i64 {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    i64::try_from(seconds / 86_400).unwrap_or(0)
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

fn is_version(text: &str) -> bool {
    (1..=32).contains(&text.len())
        && text
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b".-+".contains(&c))
}

fn releases(answer: Answer) -> Vec<Release> {
    answer
        .releases
        .into_iter()
        .filter(|published| is_version(&published.version))
        .map(|published| Release {
            notes: parse(&published.notes),
            version: published.version,
            published: published.published_at,
        })
        .collect()
}

/// The kept releases, newest first; none before the first answer.
pub fn kept(dir: &Path) -> Vec<Release> {
    fs::read(dir.join(CACHE))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .map(releases)
        .unwrap_or_default()
}

/// Whether to ask the server: the kept copy is old, or it does not know this launcher yet.
pub fn is_stale(dir: &Path, kept: &[Release], version: &str) -> bool {
    let age = fs::metadata(dir.join(CACHE))
        .and_then(|file| file.modified())
        .ok()
        .and_then(|at| at.elapsed().ok());
    age.is_none_or(|age| age > FRESH) || !kept.iter().any(|release| release.version == version)
}

/// Which release is the one of `version`; the newest for a build that is not in the list.
pub fn index_of(releases: &[Release], version: &str) -> usize {
    releases
        .iter()
        .position(|release| release.version == version)
        .unwrap_or(0)
}

/// Reads an answer up to the size limit and never more of a longer one.
fn read_body(answer: impl Read) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    answer
        .take(MAX_BODY + 1)
        .read_to_end(&mut bytes)
        .context("Could not read the release notes.")?;
    if bytes.len() as u64 > MAX_BODY {
        bail!("The release notes are too large.");
    }
    Ok(bytes)
}

/// Asks our server for all releases and keeps them in `dir`.
pub fn fetch(dir: &Path) -> Result<Vec<Release>> {
    fetch_from(MAKO_API, dir)
}

fn fetch_from(server: &str, dir: &Path) -> Result<Vec<Release>> {
    let http = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(15))
        .user_agent(USER_AGENT)
        .build()
        .context("Could not start the download client.")?;
    let response = http
        .get(format!("{server}/v1/releases"))
        .send()
        .context("The Mako server did not answer.")?;
    if !response.status().is_success() {
        bail!("The Mako server answered {}.", response.status());
    }
    let answer: Answer = serde_json::from_slice(&read_body(response)?)
        .context("The release notes could not be read.")?;
    if let Ok(json) = serde_json::to_vec(&answer) {
        let _ = fs::create_dir_all(dir);
        let _ = fs::write(dir.join(CACHE), json);
        let _ = fs::remove_file(dir.join(OLD_CACHE));
    }
    Ok(releases(answer))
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

    #[test]
    fn an_endless_answer_is_read_only_up_to_the_limit() {
        struct Endless(u64);
        impl Read for Endless {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                assert!(self.0 <= MAX_BODY, "read past the limit");
                buf.fill(b' ');
                self.0 += buf.len() as u64;
                Ok(buf.len())
            }
        }
        assert!(read_body(Endless(0)).is_err());
        let full = vec![b' '; MAX_BODY as usize];
        assert!(read_body(full.as_slice()).is_ok_and(|body| body == full));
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

    const ANSWER: &str = r####"{"releases":[
        {"version":"0.1.35","published_at":"2026-12-23T21:08:43Z","notes":"### Fixes\n- A (#1)."},
        {"version":"<b>","notes":"- Not a version"},
        {"version":"0.1.34","published_at":null,"notes":"","new_field":1}
    ]}"####;

    fn serve(answers: &'static [(u16, &'static str)]) -> String {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for (status, body) in answers {
                let (mut stream, _) = listener.accept().unwrap();
                let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
                let line = lines.next().unwrap().unwrap();
                assert_eq!(line, "GET /v1/releases HTTP/1.1");
                while !lines.next().unwrap().unwrap().is_empty() {}
                let length = body.len();
                write!(
                    stream,
                    "HTTP/1.1 {status} Mock\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{body}"
                )
                .unwrap();
            }
        });
        base
    }

    #[test]
    fn all_releases_come_from_our_server_and_are_kept_for_offline() {
        let dir = tempfile::tempdir().unwrap();
        assert!(kept(dir.path()).is_empty());
        assert!(is_stale(dir.path(), &[], "0.1.35"));
        fs::write(dir.path().join(OLD_CACHE), "{}").unwrap();
        let server = serve(&[(200, ANSWER), (404, "{}"), (200, "[]")]);
        let fetched = fetch_from(&server, dir.path()).unwrap();
        assert_eq!(
            fetched,
            [
                Release {
                    version: "0.1.35".into(),
                    published: Some("2026-12-23T21:08:43Z".into()),
                    notes: vec![heading("Fixes"), entry("A.")],
                },
                Release {
                    version: "0.1.34".into(),
                    published: None,
                    notes: Vec::new(),
                },
            ]
        );
        assert_eq!(kept(dir.path()), fetched);
        assert!(!dir.path().join(OLD_CACHE).exists());
        assert!(!is_stale(dir.path(), &fetched, "0.1.35"));
        assert!(is_stale(dir.path(), &fetched, "0.1.36"), "a new launcher");
        for _ in 0..2 {
            assert!(fetch_from(&server, dir.path()).is_err());
            assert_eq!(kept(dir.path()), fetched, "a bad answer keeps the copy");
        }
    }

    #[test]
    fn a_build_that_is_not_released_shows_the_newest_release() {
        let release = |version: &str| Release {
            version: version.into(),
            ..Release::default()
        };
        let all = [release("0.1.35"), release("0.1.34")];
        assert_eq!(index_of(&all, "0.1.34"), 1);
        assert_eq!(index_of(&all, "0.1.99"), 0);
        assert_eq!(index_of(&[], "0.1.99"), 0);
    }

    fn pick(body: &str) -> Vec<(Kind, String, String)> {
        highlights(&parse(body), 3)
            .into_iter()
            .map(|h| (h.kind, h.title, h.detail))
            .collect()
    }

    #[test]
    fn highlights_are_short_and_take_their_kind_from_the_section() {
        let body = "### Fixes\n- Item icons keep their full resolution with HD resource packs (#307).\n- Riding: a leash no longer mounts you, and getting off works when the vehicle disappears (#298).\n\n### 1.21.11 preview (Dev build)\n- Boats: only the first passenger steers, the server's corrections are accepted (#298).\n- Chat hover and click events (#308).";
        assert_eq!(
            pick(body),
            [
                (
                    Kind::Fix,
                    "Item icons".into(),
                    "Keep their full resolution with HD resource…".into()
                ),
                (
                    Kind::Fix,
                    "Riding".into(),
                    "A leash no longer mounts you".into()
                ),
                (
                    Kind::Preview,
                    "Boats".into(),
                    "Only the first passenger steers…".into()
                ),
            ]
        );
    }

    #[test]
    fn sections_take_turns_and_a_highlights_section_wins() {
        let body = "### Joining servers\n- Servers with SRV records now work (#206).\n- Kick reasons are shown.\n### Game\n- Faster chunk streaming, startup and rendering (#178).\n### Launcher\n- Versions in a fixed order; picking one closes the list.";
        assert_eq!(
            pick(body),
            [
                (
                    Kind::Fix,
                    "Servers with SRV records".into(),
                    "Now work".into()
                ),
                (
                    Kind::Faster,
                    "Faster chunk streaming".into(),
                    "Startup and rendering".into()
                ),
                (
                    Kind::New,
                    "Versions in a fixed order".into(),
                    "Picking one closes the list".into()
                ),
            ]
        );
        let body =
            "### Fixes\n- A\n### Highlights\n- Custom sky: three built-in skies\n### New\n- B";
        assert_eq!(
            pick(body),
            [(
                Kind::New,
                "Custom sky".into(),
                "Three built-in skies".into()
            )]
        );
        assert!(pick("").is_empty());
    }

    #[test]
    fn release_dates_read_as_days_ago() {
        let today = days_from_date("2026-12-17").unwrap();
        assert_eq!(days_from_date("1970-01-01"), Some(0));
        assert_eq!(days_from_date("2000-03-01"), Some(11_017));
        let ago = |date: &str| ago(date, today);
        assert_eq!(ago("2026-12-17T08:00:00Z").as_deref(), Some("Today"));
        assert_eq!(ago("2026-12-16T08:00:00Z").as_deref(), Some("Yesterday"));
        assert_eq!(ago("2026-12-15T17:00:36Z").as_deref(), Some("2 days ago"));
        assert_eq!(ago("2026-12-02T00:00:00Z").as_deref(), Some("2 weeks ago"));
        assert_eq!(ago("2026-09-01T00:00:00Z").as_deref(), Some("3 months ago"));
        assert_eq!(ago("2025-12-17T00:00:00Z").as_deref(), Some("1 year ago"));
        assert_eq!(ago("2026-12-18T00:00:00Z"), None);
        assert_eq!(ago("soon"), None);
    }

    #[test]
    fn a_sentence_without_a_colon_becomes_its_subject() {
        let short = |text: &str| shorten(text);
        assert_eq!(
            short(
                "Item icons in inventories, in hand and on the ground keep their full resolution with HD resource packs."
            ),
            (
                "Item icons".into(),
                "In inventories, in hand and on the ground…".into()
            )
        );
        assert_eq!(
            short(
                "Enchantment glint on held, worn and dropped items now moves and layers like vanilla"
            ),
            (
                "Enchantment glint".into(),
                "On held, worn and dropped items now moves…".into()
            )
        );
        assert_eq!(
            short("Other players no longer flicker in and out during fights"),
            (
                "Other players".into(),
                "No longer flicker in and out during fights".into()
            )
        );
        assert_eq!(
            short("Join checks that seat you on a boat now pass (StrafePvP and others)"),
            (
                "Join checks".into(),
                "That seat you on a boat now pass (StrafePvP…".into()
            )
        );
        assert_eq!(
            short("Boats are solid, eating or drinking while riding keeps full steering"),
            (
                "Boats".into(),
                "Solid, eating or drinking while riding keeps…".into()
            )
        );
        assert_eq!(
            short("Chat hover and click events"),
            ("Chat hover and click events".into(), String::new())
        );
        let (text, _) = short(
            "A double-tap sprint ends after 600 ticks and spectator clicks send what vanilla sends",
        );
        assert!(text.split_whitespace().count() <= TITLE_WORDS, "{text}");
    }
}
