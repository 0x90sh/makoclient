//! What the player can still unlock and how far they are, linking Discord for it, and what they just got.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use mako_auth::{LinkError, Unlock, UnlockStep, Unlocks};

use crate::cosmetics::{CapeChoice, item_label};

/// How often the progress is read while the player looks at it.
pub const LOOK_EVERY: Duration = Duration::from_secs(20);
/// A page that was not drawn for this long is closed.
const LOOKED_AWAY: Duration = Duration::from_secs(1);
const SEEN_FILE: &str = "owned.json";
const MAX_SEEN_BYTES: u64 = 1024 * 1024;
const MAX_NEWS: usize = 8;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Link {
    Idle,
    Requested,
    /// The player answers in the browser.
    Waiting,
    Failed(String),
}

/// An item the player got without a click of their own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct News {
    pub name: Arc<str>,
    pub cape: Option<CapeChoice>,
}

struct State {
    known: Option<HashMap<String, Arc<Unlock>>>,
    discord: bool,
    looked: Option<Instant>,
    link: Link,
    attempt: u32,
    news: VecDeque<String>,
}

static STATE: Mutex<State> = Mutex::new(State::new());

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(PoisonError::into_inner)
}

impl State {
    const fn new() -> Self {
        Self {
            known: None,
            discord: false,
            looked: None,
            link: Link::Idle,
            attempt: 0,
            news: VecDeque::new(),
        }
    }

    fn set(&mut self, unlocks: Unlocks) {
        self.discord = unlocks.discord;
        let entries = unlocks.unlocks.into_iter();
        self.known = Some(
            entries
                .map(|unlock| (unlock.item.clone(), Arc::new(unlock)))
                .collect(),
        );
    }

    fn looking(&self, now: Instant) -> bool {
        self.looked
            .is_some_and(|at| now.saturating_duration_since(at) < LOOKED_AWAY)
    }

    fn ask_link(&mut self) {
        if !matches!(self.link, Link::Requested | Link::Waiting) {
            self.link = Link::Requested;
        }
    }

    /// Starts the attempt the player asked for and gives its number.
    fn start_link(&mut self) -> Option<u32> {
        if self.link != Link::Requested {
            return None;
        }
        self.link = Link::Waiting;
        self.attempt = self.attempt.wrapping_add(1);
        Some(self.attempt)
    }

    fn waits_for(&self, attempt: u32) -> bool {
        self.link == Link::Waiting && self.attempt == attempt
    }

    /// `true` when the account is linked now. An attempt the player gave up says nothing.
    fn finish_link(&mut self, attempt: u32, answer: Result<(), LinkError>) -> bool {
        if !self.waits_for(attempt) {
            return answer.is_ok();
        }
        self.link = match answer {
            Ok(()) | Err(LinkError::MinecraftLinked) => {
                self.discord = true;
                Link::Idle
            }
            Err(error) => Link::Failed(error.to_string()),
        };
        self.link == Link::Idle
    }

    fn next_news(&mut self, name: impl Fn(&str) -> Option<Arc<str>>) -> Option<(String, Arc<str>)> {
        let known = |(at, item): (usize, &String)| Some((at, name(item)?));
        let (at, name) = self.news.iter().enumerate().find_map(known)?;
        Some((self.news.remove(at)?, name))
    }
}

pub fn reset() {
    *state() = State::new();
}

pub fn set(unlocks: Unlocks) {
    state().set(unlocks);
}

/// Whether the server told what the player can unlock.
pub fn known() -> bool {
    state().known.is_some()
}

pub fn of(item: &str) -> Option<Arc<Unlock>> {
    state().known.as_ref()?.get(item).cloned()
}

pub fn discord_linked() -> bool {
    state().discord
}

/// Called with every frame of a page that shows progress.
pub fn look(now: Instant) {
    state().looked = Some(now);
}

pub fn looking(now: Instant) -> bool {
    state().looking(now)
}

pub fn link() -> Link {
    state().link.clone()
}

pub fn request_link() {
    state().ask_link();
}

pub fn cancel_link() {
    state().link = Link::Idle;
}

pub fn fail_link(text: &str) {
    state().link = Link::Failed(text.to_string());
}

pub fn start_link() -> Option<u32> {
    state().start_link()
}

pub fn waits_for(attempt: u32) -> bool {
    state().waits_for(attempt)
}

pub fn finish_link(attempt: u32, answer: Result<(), LinkError>) -> bool {
    state().finish_link(attempt, answer)
}

pub fn push_news(item: String) {
    let news = &mut state().news;
    if news.len() < MAX_NEWS && !news.contains(&item) {
        news.push_back(item);
    }
}

fn label(item: &str) -> Option<Arc<str>> {
    item_label(item).or_else(|| crate::model_cosmetics::get(item).map(|hat| hat.label.clone()))
}

/// The next item to tell the player about.
pub fn take_news() -> Option<News> {
    let (item, name) = state().next_news(label)?;
    let cape = CapeChoice::from_item(&item).filter(|cape| cape.known());
    Some(News { name, cape })
}

fn is_about_friends(step: &UnlockStep) -> bool {
    step.kind.starts_with("invites")
}

/// The step about invited friends, if this item has one.
pub fn friends(unlock: &Unlock) -> Option<&UnlockStep> {
    unlock.steps.iter().find(|step| is_about_friends(step))
}

/// Whether the player has to link Discord before anything counts.
pub fn needs_discord(unlock: &Unlock) -> bool {
    unlock
        .steps
        .iter()
        .any(|step| is_about_friends(step) || step.kind == "discord_linked")
}

/// How much of everything is done, from 0 to 1.
pub fn share(unlock: &Unlock) -> f32 {
    if unlock.checking {
        return 1.0;
    }
    let done = unlock.steps.iter();
    let done: f32 = done.map(|step| step.have as f32 / step.need as f32).sum();
    done / unlock.steps.len().max(1) as f32
}

fn hours(minutes: u32) -> String {
    match (minutes / 60, minutes % 60) {
        (0, minutes) => format!("{minutes} min"),
        (hours, 0) => format!("{hours} h"),
        (hours, minutes) => format!("{hours} h {minutes} min"),
    }
}

/// `7 of 10`, or a play time in hours.
pub fn count(step: &UnlockStep) -> String {
    if step.kind == "playtime_minutes" {
        return format!("{} of {}", hours(step.have), hours(step.need));
    }
    let label = |number: u32| crate::coins::label(u64::from(number));
    format!("{} of {}", label(step.have), label(step.need))
}

/// The progress in a few words, for a card.
pub fn short(unlock: &Unlock) -> String {
    match &unlock.steps[..] {
        _ if unlock.checking => "Being checked".into(),
        [] => "Secret".into(),
        [step] if is_about_friends(step) => format!("{} friends", count(step)),
        [step] if step.need > 1 => count(step),
        _ => format!("{}% done", (share(unlock) * 100.0).floor()),
    }
}

fn seen_path() -> Option<PathBuf> {
    Some(mako_mods::config_dir()?.join("cosmetics").join(SEEN_FILE))
}

/// The items of this account that are new since the game last ran. The first time there are none.
pub fn new_items(uuid: &str, items: &[String]) -> Vec<String> {
    seen_path().map_or_else(Vec::new, |path| new_items_in(&path, uuid, items))
}

fn new_items_in(path: &Path, uuid: &str, items: &[String]) -> Vec<String> {
    let small = std::fs::metadata(path).is_ok_and(|file| file.len() <= MAX_SEEN_BYTES);
    let mut seen: BTreeMap<String, BTreeSet<String>> = small
        .then(|| std::fs::read(path).ok())
        .flatten()
        .and_then(|raw| serde_json::from_slice(&raw).ok())
        .unwrap_or_default();
    let now: BTreeSet<String> = items.iter().cloned().collect();
    let new = match seen.get(uuid) {
        Some(before) if *before == now => return Vec::new(),
        Some(before) => now.difference(before).cloned().collect(),
        None => Vec::new(),
    };
    seen.insert(uuid.to_string(), now);
    if let Err(error) = save(path, &seen) {
        log::warn!("cannot remember the owned items: {error}");
    }
    new
}

fn save(path: &Path, seen: &BTreeMap<String, BTreeSet<String>>) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let part = path.with_extension("part");
    std::fs::write(&part, serde_json::to_vec(seen)?)?;
    std::fs::rename(part, path)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn an_item_without_a_known_name_waits_and_holds_nobody_up() {
        let mut state = State::new();
        state.news = ["later", "cape"].map(String::from).into();
        let cape = |item: &str| (item == "cape").then(|| Arc::from("Cape"));
        assert_eq!(state.next_news(cape), Some(("cape".into(), "Cape".into())));
        assert_eq!(state.next_news(cape), None);
        let later = state.next_news(|_| Some("Later".into()));
        assert_eq!(later, Some(("later".into(), "Later".into())));
        assert!(state.news.is_empty());
    }

    fn step(kind: &str, have: u32, need: u32) -> UnlockStep {
        UnlockStep {
            kind: kind.into(),
            text: "Text".into(),
            have,
            need,
            ..UnlockStep::default()
        }
    }

    fn unlock(steps: &[UnlockStep]) -> Unlock {
        Unlock {
            item: "some_cape".into(),
            steps: steps.to_vec(),
            ..Unlock::default()
        }
    }

    #[test]
    fn a_card_says_how_far_the_player_is() {
        let friends = step("invites_linked", 7, 10);
        assert_eq!(
            short(&unlock(std::slice::from_ref(&friends))),
            "7 of 10 friends"
        );
        assert_eq!(short(&unlock(&[step("play_days", 3, 14)])), "3 of 14");
        let time = step("playtime_minutes", 90, 900);
        assert_eq!(
            short(&unlock(std::slice::from_ref(&time))),
            "1 h 30 min of 15 h"
        );
        assert_eq!(short(&unlock(&[friends, time])), "40% done");
        assert_eq!(short(&unlock(&[step("discord_linked", 0, 1)])), "0% done");
        assert_eq!(short(&unlock(&[])), "Secret");
        let mut done = unlock(&[step("play_days", 14, 14)]);
        done.checking = true;
        assert_eq!(short(&done), "Being checked");
        assert_eq!(share(&done), 1.0);
    }

    #[test]
    fn only_steps_about_friends_and_discord_need_a_link() {
        assert!(needs_discord(&unlock(&[step("invites", 0, 3)])));
        assert!(needs_discord(&unlock(&[step("discord_linked", 0, 1)])));
        assert!(!needs_discord(&unlock(&[step("play_days", 0, 3)])));
        assert!(friends(&unlock(&[step("play_days", 0, 3)])).is_none());
    }

    #[test]
    fn a_page_that_is_no_longer_drawn_is_not_looked_at() {
        let mut state = State::new();
        let now = Instant::now();
        assert!(!state.looking(now));
        state.looked = Some(now);
        assert!(state.looking(now));
        assert!(!state.looking(now + LOOKED_AWAY));
    }

    #[test]
    fn linking_can_be_given_up_and_started_again() {
        let mut state = State::new();
        assert_eq!(state.start_link(), None);
        state.ask_link();
        let first = state.start_link().unwrap();
        assert_eq!(state.start_link(), None);
        assert!(state.waits_for(first));
        state.link = Link::Idle;
        state.ask_link();
        let second = state.start_link().unwrap();
        assert!(!state.waits_for(first));
        assert!(!state.finish_link(first, Err(LinkError::Refused)));
        assert_eq!(state.link, Link::Waiting);
        assert!(!state.finish_link(second, Err(LinkError::Declined)));
        assert!(matches!(&state.link, Link::Failed(_)));
        assert!(!state.discord);
        state.ask_link();
        let third = state.start_link().unwrap();
        assert!(state.finish_link(third, Err(LinkError::MinecraftLinked)));
        assert!(state.discord);
        assert_eq!(state.link, Link::Idle);
    }

    #[test]
    fn new_items_are_told_once_and_never_on_the_first_start() {
        let dir = std::env::temp_dir().join(format!("mako-seen-{}", std::process::id()));
        let path = dir.join("cosmetics").join(SEEN_FILE);
        let new = |uuid: &str, items: &[&str]| {
            let items: Vec<String> = items.iter().map(|item| (*item).to_string()).collect();
            new_items_in(&path, uuid, &items)
        };
        assert!(new("a", &["one"]).is_empty());
        assert_eq!(new("a", &["one", "two"]), ["two"]);
        assert!(new("a", &["one", "two"]).is_empty());
        assert!(new("b", &["two"]).is_empty());
        assert!(new("a", &["one"]).is_empty());
        assert_eq!(new("a", &["one", "two"]), ["two"]);
        std::fs::write(&path, "broken").unwrap();
        assert!(new("a", &["one", "three"]).is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
