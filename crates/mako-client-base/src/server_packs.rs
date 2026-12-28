//! Server resource packs of the 1.21.11 client: what to answer when the server pushes or pops a
//! pack, in which order, and which packs are on the stack.
//!
//! [`Flow`] is the pure state machine. It takes events (a push, the player's answer, a finished
//! download, a finished reload, a pop) and returns the [`Step`]s to carry out: Resource Pack
//! Response statuses to send, the consent screen to show, the download to start, the reload to
//! run, the disconnect to do. The game and the configuration-state handler carry the steps out;
//! the difftest drives the same flow and compares the statuses with the real client's.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};

use mako_assets::ResourcePack;
use mako_protocol::v774::nbt::Nbt;
use reqwest::Url;

use crate::pack_download::{NoPack, http_url};

/// Resource Pack Response result codes (minecraft.wiki, Java Edition protocol).
pub const LOADED: i32 = 0;
pub const DECLINED: i32 = 1;
pub const FAILED_DOWNLOAD: i32 = 2;
pub const ACCEPTED: i32 = 3;
pub const DOWNLOADED: i32 = 4;
pub const INVALID_URL: i32 = 5;
pub const FAILED_RELOAD: i32 = 6;
pub const DISCARDED: i32 = 7;

/// What the disconnect screen says when the player turns down a pack the server requires.
pub const REQUIRED_DISCONNECT: &str = "This server requires a custom resource pack";

#[derive(Debug, Clone, PartialEq)]
pub struct Offer {
    pub uuid: u128,
    pub url: String,
    pub hash: String,
    pub forced: bool,
    /// The server's message, a text component.
    pub prompt: Option<Nbt>,
}

/// What the player decided for this server so far.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Consent {
    /// Ask on the next push.
    #[default]
    Ask,
    Allowed,
    Denied,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    /// Send a Resource Pack Response.
    Reply(u128, i32),
    /// Show the consent screen for this pack.
    Ask(Offer),
    /// Download this pack (the answer comes back through [`Flow::downloaded`]).
    Download(Offer),
    /// Rebuild the assets with the pack stack as it is now (answer: [`Flow::reloaded`]).
    Reload,
    /// Leave the server with this message.
    Disconnect(String),
}

/// Why there is no pack after a download.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FetchError {
    /// The download failed or is not what the server announced.
    Failed(String),
    /// The file arrived, but it is no pack.
    NoPack,
}

impl From<anyhow::Error> for FetchError {
    fn from(error: anyhow::Error) -> Self {
        if error.is::<NoPack>() {
            Self::NoPack
        } else {
            Self::Failed(format!("{error:#}"))
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Asking,
    Downloading,
    /// This download has ended, others that were asked for with it have not. Without a pack the
    /// file was none.
    Fetched,
    Failed,
    /// Downloaded and waiting for the reload that brings it in.
    Applying,
    Active,
}

#[derive(Debug, Clone)]
struct Entry {
    offer: Offer,
    state: State,
    pack: Option<ResourcePack>,
}

/// The most packs one connection may have at once (waiting, downloading or on the stack).
pub const MAX_PACKS: usize = 64;
/// The most bytes of downloaded packs one connection keeps.
pub const MAX_PACK_BYTES: u64 = 768 * 1024 * 1024;

#[derive(Debug, Clone, Copy)]
struct Running {
    uuid: u128,
    live: bool,
}

#[derive(Debug)]
pub struct Flow {
    consent: Consent,
    entries: Vec<Entry>,
    reloading: bool,
    running: Option<Running>,
    max_packs: usize,
    max_bytes: u64,
}

/// True for an address the client may fetch: http or https with a host and no credentials.
pub fn valid_url(address: &str) -> bool {
    Url::parse(address).ok().is_some_and(|url| http_url(&url))
}

impl Default for Flow {
    fn default() -> Self {
        Self::with_limits(MAX_PACKS, MAX_PACK_BYTES)
    }
}

impl Flow {
    pub fn new() -> Self {
        Self::default()
    }

    fn with_limits(max_packs: usize, max_bytes: u64) -> Self {
        Self {
            consent: Consent::default(),
            entries: Vec::new(),
            reloading: false,
            running: None,
            max_packs,
            max_bytes,
        }
    }

    /// The connection is in play state from now on. A question the configuration state left
    /// unanswered is gone and never answered (recorded: `quick_finish_then_second` in
    /// `traces/1.21.11-server-play/config_packs.json`).
    pub fn enter_play(&mut self) {
        self.entries.retain(|entry| entry.state != State::Asking);
    }

    /// True while the running download belongs to a pack that was removed or replaced, so the
    /// caller can cancel it.
    pub fn download_abandoned(&self) -> bool {
        self.running.is_some_and(|running| !running.live)
    }

    fn start_next(&mut self, steps: &mut Vec<Step>) {
        if self.running.is_some() {
            return;
        }
        let next = self
            .entries
            .iter()
            .find(|entry| entry.state == State::Downloading)
            .map(|entry| entry.offer.clone());
        if let Some(offer) = next {
            self.running = Some(Running {
                uuid: offer.uuid,
                live: true,
            });
            steps.push(Step::Download(offer));
        }
    }

    fn forget(&mut self, entry: &Entry) {
        if entry.state == State::Downloading
            && let Some(running) = &mut self.running
            && running.uuid == entry.offer.uuid
        {
            running.live = false;
        }
    }

    pub fn consent(&self) -> Consent {
        self.consent
    }

    /// The packs that are on the stack, in the order the server pushed them.
    pub fn active(&self) -> Vec<ResourcePack> {
        self.entries
            .iter()
            .filter(|entry| entry.state == State::Active)
            .filter_map(|entry| entry.pack.clone())
            .collect()
    }

    /// How many packs are being downloaded or waiting for it.
    pub fn downloading(&self) -> usize {
        self.entries
            .iter()
            .filter(|entry| entry.state == State::Downloading)
            .count()
    }

    /// The packs on the stack plus the ones a reload is about to bring in.
    pub fn pending_stack(&self) -> Vec<ResourcePack> {
        self.entries
            .iter()
            .filter(|entry| matches!(entry.state, State::Active | State::Applying))
            .filter_map(|entry| entry.pack.clone())
            .collect()
    }

    /// The ids behind [`Self::pending_stack`].
    pub fn pending_ids(&self) -> Vec<u128> {
        self.entries
            .iter()
            .filter(|entry| matches!(entry.state, State::Active | State::Applying))
            .map(|entry| entry.offer.uuid)
            .collect()
    }

    fn position(&self, uuid: u128) -> Option<usize> {
        self.entries
            .iter()
            .position(|entry| entry.offer.uuid == uuid)
    }

    /// The server pushed a pack.
    pub fn push(&mut self, offer: Offer) -> Vec<Step> {
        let mut steps = Vec::new();
        if !valid_url(&offer.url) {
            steps.push(Step::Reply(offer.uuid, INVALID_URL));
            return steps;
        }
        // A push with a known id replaces that pack.
        if let Some(i) = self.position(offer.uuid) {
            let old = self.entries.remove(i);
            self.forget(&old);
            if old.state == State::Active {
                steps.push(Step::Reload);
            } else {
                steps.push(Step::Reply(old.offer.uuid, DISCARDED));
            }
        }
        if self.entries.len() >= self.max_packs {
            steps.push(Step::Reply(offer.uuid, FAILED_DOWNLOAD));
            return steps;
        }
        match self.consent {
            Consent::Allowed => {
                self.accept(offer, &mut steps);
            }
            Consent::Denied if !offer.forced => {
                steps.push(Step::Reply(offer.uuid, DECLINED));
            }
            // A required pack is asked about even after a no (`declined_then_required`
            // in `pack_prompts.json`).
            Consent::Ask | Consent::Denied => {
                self.entries.push(Entry {
                    offer: offer.clone(),
                    state: State::Asking,
                    pack: None,
                });
                steps.push(Step::Ask(offer));
            }
        }
        steps
    }

    fn accept(&mut self, offer: Offer, steps: &mut Vec<Step>) {
        steps.push(Step::Reply(offer.uuid, ACCEPTED));
        match self.position(offer.uuid) {
            Some(i) => self.entries[i].state = State::Downloading,
            None => self.entries.push(Entry {
                offer,
                state: State::Downloading,
                pack: None,
            }),
        }
        self.start_next(steps);
    }

    /// The player answered the consent screen. The answer counts for the rest of the connection.
    ///
    /// One question covers all packs that wait for it, and the last of them decides what it says:
    /// its message, and whether a no leaves the server without a word or declines them all, required
    /// ones too (recorded: `optional_then_required_declined` in `required_packs.json` and
    /// `required_then_optional_declined` in `pack_prompts.json`).
    pub fn answer(&mut self, uuid: u128, accept: bool) -> Vec<Step> {
        let mut steps = Vec::new();
        self.consent = if accept {
            Consent::Allowed
        } else {
            Consent::Denied
        };
        let _ = uuid;
        let asked = |entry: &Entry| entry.state == State::Asking;
        if accept {
            let pending: Vec<Offer> = self
                .entries
                .iter()
                .filter(|entry| asked(entry))
                .map(|entry| entry.offer.clone())
                .collect();
            for offer in pending {
                self.accept(offer, &mut steps);
            }
            return steps;
        }
        let (declined, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.entries)
            .into_iter()
            .partition(asked);
        self.entries = kept;
        if declined.last().is_some_and(|entry| entry.offer.forced) {
            steps.push(Step::Disconnect(REQUIRED_DISCONNECT.into()));
        } else {
            let declined = declined.iter().map(|entry| entry.offer.uuid);
            steps.extend(declined.map(|uuid| Step::Reply(uuid, DECLINED)));
        }
        steps
    }

    /// The download of a pack ended.
    pub fn downloaded(
        &mut self,
        uuid: u128,
        result: Result<ResourcePack, FetchError>,
    ) -> Vec<Step> {
        let mut steps = Vec::new();
        let stale = match self.running {
            Some(running) if running.uuid == uuid => {
                self.running = None;
                !running.live
            }
            _ => false,
        };
        if !stale {
            self.finish_download(uuid, result);
        }
        self.start_next(&mut steps);
        self.reload_when_downloaded(&mut steps);
        steps
    }

    /// Packs asked for together are answered once the last download has ended: all of them are
    /// downloaded, or the failed ones fail and the others are discarded (recorded:
    /// `three_at_once`, `three_middle_bad` and `failed_packs.json`). Packs that are on the stack
    /// already stay, and so does the player, even without a pack the server requires
    /// (`lone_required_bad` in `pack_prompts.json`, `configuration_lone_required_bad` in
    /// `pack_answers.json`). A file that is no pack fails when it is loaded, and with it all packs
    /// of the same question (`unloadable_packs.json`). True when that happened.
    fn settle_downloads(&mut self, steps: &mut Vec<Step>) -> bool {
        let has = |state| self.entries.iter().any(|entry| entry.state == state);
        if has(State::Downloading) {
            return false;
        }
        if !has(State::Failed) {
            let fetched = |entry: &&mut Entry| entry.state == State::Fetched;
            let mut whole = true;
            for entry in self.entries.iter_mut().filter(fetched) {
                steps.push(Step::Reply(entry.offer.uuid, DOWNLOADED));
                whole &= entry.pack.is_some();
            }
            // One that is no pack spoils the loading of all it was asked for with.
            for entry in self.entries.iter_mut().filter(fetched) {
                if whole {
                    entry.state = State::Applying;
                } else {
                    steps.push(Step::Reply(entry.offer.uuid, FAILED_RELOAD));
                }
            }
            self.entries.retain(|entry| entry.state != State::Fetched);
            return !whole;
        }
        let (settled, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.entries)
            .into_iter()
            .partition(|entry| matches!(entry.state, State::Fetched | State::Failed));
        self.entries = kept;
        for entry in settled {
            let status = if entry.state == State::Fetched {
                DISCARDED
            } else {
                FAILED_DOWNLOAD
            };
            steps.push(Step::Reply(entry.offer.uuid, status));
        }
        false
    }

    /// One reload brings in everything that was asked for together: it waits for the last download.
    /// After packs that could not be loaded the ones on the stack are loaded again (recorded:
    /// `packs_after_unloadable.json`).
    fn reload_when_downloaded(&mut self, steps: &mut Vec<Step>) {
        let failed = self.settle_downloads(steps);
        let has = |state| self.entries.iter().any(|entry| entry.state == state);
        let wanted = has(State::Applying) || (failed && has(State::Active));
        if !self.reloading && wanted && !has(State::Downloading) {
            self.reloading = true;
            steps.push(Step::Reload);
        }
    }

    fn finish_download(&mut self, uuid: u128, result: Result<ResourcePack, FetchError>) {
        let Some(i) = self.position(uuid) else {
            return;
        };
        if self.entries[i].state != State::Downloading {
            return;
        }
        let kept: u64 = self
            .entries
            .iter()
            .filter_map(|entry| entry.pack.as_ref())
            .map(ResourcePack::archive_size)
            .sum();
        let result = result.and_then(|pack| {
            if kept.saturating_add(pack.archive_size()) <= self.max_bytes {
                Ok(pack)
            } else {
                Err(FetchError::Failed(
                    "too many resource pack bytes".to_owned(),
                ))
            }
        });
        match result {
            Ok(pack) => {
                self.entries[i].pack = Some(pack);
                self.entries[i].state = State::Fetched;
            }
            Err(FetchError::NoPack) => self.entries[i].state = State::Fetched,
            Err(FetchError::Failed(_)) => self.entries[i].state = State::Failed,
        }
    }

    /// The assets were rebuilt. `ok` is false when the reload failed. After a reload the flow asked
    /// for, the real client reports every pack on the stack as loaded, the ones that already were
    /// too (recorded: `settled_then_second` in `traces/1.21.11-server-play/config_packs.json`).
    pub fn reloaded(&mut self, ok: bool) -> Vec<Step> {
        let mut steps = Vec::new();
        let asked = std::mem::take(&mut self.reloading);
        let loaded: Vec<u128> = self
            .entries
            .iter()
            .filter(|entry| {
                entry.state == State::Applying || (asked && ok && entry.state == State::Active)
            })
            .map(|entry| entry.offer.uuid)
            .collect();
        let failed = !ok && !loaded.is_empty();
        for id in loaded {
            let Some(i) = self.position(id) else { continue };
            if ok {
                self.entries[i].state = State::Active;
                steps.push(Step::Reply(id, LOADED));
            } else {
                // The player stays, even if the server requires the pack.
                self.entries.remove(i);
                steps.push(Step::Reply(id, FAILED_RELOAD));
            }
        }
        // As after a file that is no pack: the packs on the stack are loaded again without them.
        if failed
            && self
                .entries
                .iter()
                .any(|entry| entry.state == State::Active)
        {
            self.reloading = true;
            steps.push(Step::Reload);
        }
        steps
    }

    /// The server removed one pack, or all of them (`None`).
    pub fn pop(&mut self, uuid: Option<u128>) -> Vec<Step> {
        let mut steps = Vec::new();
        let before = self.active().len();
        // A pack that was only offered or still loading is discarded; one that is on the stack
        // leaves it without an answer of its own.
        let (dropped, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.entries)
            .into_iter()
            .partition(|entry| uuid.is_none_or(|id| entry.offer.uuid == id));
        self.entries = kept;
        for entry in dropped {
            self.forget(&entry);
            if entry.state != State::Active {
                steps.push(Step::Reply(entry.offer.uuid, DISCARDED));
            }
        }
        if self.active().len() != before {
            self.reloading = true;
            steps.push(Step::Reload);
        }
        self.reload_when_downloaded(&mut steps);
        steps
    }
}

static ACTIVE: Mutex<Vec<ResourcePack>> = Mutex::new(Vec::new());
static GENERATION: AtomicU64 = AtomicU64::new(0);

/// Publishes the packs the server has on the stack now; the game reads them when it builds its
/// assets.
pub fn publish(packs: Vec<ResourcePack>) {
    let mut active = ACTIVE.lock().unwrap_or_else(PoisonError::into_inner);
    if active.is_empty() && packs.is_empty() {
        return;
    }
    *active = packs;
    GENERATION.fetch_add(1, Ordering::SeqCst);
}

/// The server's packs, bottom to top.
pub fn active() -> Vec<ResourcePack> {
    ACTIVE
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

/// Changes every time [`publish`] puts another stack in place. A server without packs leaves it as
/// it is, so joining one keeps the assets that are loaded.
pub fn generation() -> u64 {
    GENERATION.load(Ordering::SeqCst)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn offer(forced: bool, url: &str) -> Offer {
        Offer {
            uuid: 7,
            url: url.into(),
            hash: String::new(),
            forced,
            prompt: None,
        }
    }

    fn pack() -> ResourcePack {
        ResourcePack::from_zip(
            "p".into(),
            include_bytes!("../tests/fixtures/resource-pack.zip").to_vec(),
        )
        .unwrap()
    }

    fn failed(why: &str) -> FetchError {
        FetchError::Failed(why.into())
    }

    fn replies(steps: &[Step]) -> Vec<i32> {
        steps
            .iter()
            .filter_map(|step| match step {
                Step::Reply(_, status) => Some(*status),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn accept_download_reload_sends_accepted_downloaded_loaded() {
        let mut flow = Flow::new();
        let steps = flow.push(offer(false, "https://example.com/p.zip"));
        assert!(matches!(steps.as_slice(), [Step::Ask(_)]));
        let steps = flow.answer(7, true);
        assert_eq!(replies(&steps), [ACCEPTED]);
        assert!(matches!(steps[1], Step::Download(_)));
        let steps = flow.downloaded(7, Ok(pack()));
        assert_eq!(replies(&steps), [DOWNLOADED]);
        assert!(steps.contains(&Step::Reload));
        assert_eq!(flow.pending_stack().len(), 1);
        assert!(flow.active().is_empty());
        let steps = flow.reloaded(true);
        assert_eq!(replies(&steps), [LOADED]);
        assert_eq!(flow.active().len(), 1);
        // The answer counts for the rest of the connection: the next push is not asked about.
        let mut again = offer(false, "https://example.com/q.zip");
        again.uuid = 8;
        assert_eq!(replies(&flow.push(again)), [ACCEPTED]);
    }

    #[test]
    fn decline_sends_one_status_and_forced_decline_only_leaves() {
        let mut flow = Flow::new();
        flow.push(offer(false, "https://example.com/p.zip"));
        assert_eq!(replies(&flow.answer(7, false)), [DECLINED]);
        let mut flow = Flow::new();
        flow.push(offer(true, "https://example.com/p.zip"));
        let steps = flow.answer(7, false);
        assert_eq!(steps, [Step::Disconnect(REQUIRED_DISCONNECT.into())]);
    }

    #[test]
    fn bad_download_and_bad_urls_are_answered_like_the_real_client() {
        let mut flow = Flow::new();
        flow.push(offer(false, "https://example.com/p.zip"));
        flow.answer(7, true);
        assert_eq!(
            replies(&flow.downloaded(7, Err(failed("hash")))),
            [FAILED_DOWNLOAD]
        );
        let mut flow = Flow::new();
        for url in [
            "not a url",
            "ftp://example.com/p.zip",
            "file:///etc/passwd",
            "",
        ] {
            assert_eq!(
                replies(&flow.push(offer(false, url))),
                [INVALID_URL],
                "{url}"
            );
        }
    }

    #[test]
    fn failed_reload_removes_the_pack_and_pop_clears_the_stack() {
        let mut flow = Flow::new();
        flow.push(offer(false, "https://example.com/p.zip"));
        flow.answer(7, true);
        flow.downloaded(7, Ok(pack()));
        assert_eq!(replies(&flow.reloaded(false)), [FAILED_RELOAD]);
        assert!(flow.pending_stack().is_empty());
        flow.push(offer(false, "https://example.com/p.zip"));
        flow.downloaded(7, Ok(pack()));
        flow.reloaded(true);
        assert_eq!(flow.pop(Some(7)), [Step::Reload]);
        assert!(flow.active().is_empty());
        assert!(flow.pop(None).is_empty());
    }

    /// `required_text_beside_a_good_one` in `unloadable_packs.json`.
    #[test]
    fn a_file_that_is_no_pack_spoils_the_packs_of_its_question() {
        let mut flow = Flow::new();
        flow.push(required(1));
        flow.push(required(2));
        flow.answer(2, true);
        assert!(replies(&flow.downloaded(1, Ok(pack()))).is_empty());
        let steps = flow.downloaded(2, Err(FetchError::NoPack));
        let both = |status| [Step::Reply(1, status), Step::Reply(2, status)];
        assert_eq!(steps, [both(DOWNLOADED), both(FAILED_RELOAD)].concat());
        assert!(flow.pending_ids().is_empty());
        // The player is still there, and the next pack is not asked about.
        assert_eq!(replies(&flow.push(required(3))), [ACCEPTED]);
        assert!(flow.downloaded(3, Ok(pack())).contains(&Step::Reload));
        assert_eq!(flow.reloaded(true), [Step::Reply(3, LOADED)]);
        // `good_then_text_then_good` in `packs_after_unloadable.json`: the one on the stack is
        // loaded again.
        flow.push(numbered(4));
        let steps = flow.downloaded(4, Err(FetchError::NoPack));
        assert_eq!(replies(&steps), [DOWNLOADED, FAILED_RELOAD]);
        assert_eq!(steps.last(), Some(&Step::Reload));
        assert_eq!(flow.reloaded(true), [Step::Reply(3, LOADED)]);
        // One that fails only when the game loads it, and then even the rest does: no third try.
        flow.push(numbered(5));
        flow.downloaded(5, Ok(pack()));
        assert_eq!(
            flow.reloaded(false),
            [Step::Reply(5, FAILED_RELOAD), Step::Reload]
        );
        assert!(flow.reloaded(false).is_empty());
    }

    fn numbered(uuid: u128) -> Offer {
        Offer {
            uuid,
            ..offer(false, "https://example.com/p.zip")
        }
    }

    fn required(uuid: u128) -> Offer {
        Offer {
            forced: true,
            ..numbered(uuid)
        }
    }

    fn allowed(mut flow: Flow) -> Flow {
        flow.push(numbered(1000));
        flow.answer(1000, true);
        flow.downloaded(1000, Err(failed("skipped")));
        flow
    }

    #[test]
    fn the_last_pack_asked_about_decides_what_a_no_means() {
        let leaves = [Step::Disconnect(REQUIRED_DISCONNECT.into())];
        let stays = [Step::Reply(1, DECLINED), Step::Reply(2, DECLINED)];
        for (first, second, steps) in [
            (numbered(1), required(2), &leaves[..]),
            (required(1), required(2), &leaves[..]),
            (required(1), numbered(2), &stays[..]),
            (numbered(1), numbered(2), &stays[..]),
        ] {
            let mut flow = Flow::new();
            flow.push(first);
            flow.push(second);
            assert_eq!(flow.answer(1, false), steps);
        }
    }

    #[test]
    fn a_required_pack_is_asked_about_after_a_no() {
        let mut flow = Flow::new();
        flow.push(numbered(1));
        flow.answer(1, false);
        assert_eq!(flow.push(required(2)), [Step::Ask(required(2))]);
        let steps = flow.answer(2, false);
        assert_eq!(steps, [Step::Disconnect(REQUIRED_DISCONNECT.into())]);
    }

    /// `lone_required_bad_twice` and `required_active_then_bad_then_good`.
    #[test]
    fn nobody_leaves_because_a_required_pack_fails() {
        let mut flow = Flow::new();
        flow.push(required(1));
        flow.answer(1, true);
        for uuid in [1, 2] {
            let steps = flow.downloaded(uuid, Err(failed("hash")));
            assert_eq!(steps, [Step::Reply(uuid, FAILED_DOWNLOAD)]);
            flow.push(required(uuid + 1));
        }
        flow.downloaded(3, Ok(pack()));
        assert_eq!(flow.reloaded(true), [Step::Reply(3, LOADED)]);
    }

    fn downloads(steps: &[Step]) -> Vec<u128> {
        steps
            .iter()
            .filter_map(|step| match step {
                Step::Download(offer) => Some(offer.uuid),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn downloads_run_one_at_a_time_in_push_order() {
        let mut flow = allowed(Flow::new());
        let first = flow.push(numbered(1));
        assert_eq!(replies(&first), [ACCEPTED]);
        assert_eq!(downloads(&first), [1]);
        for id in [2, 3] {
            let steps = flow.push(numbered(id));
            assert_eq!(replies(&steps), [ACCEPTED]);
            assert!(downloads(&steps).is_empty());
        }
        // The answers wait for the last download; one failure discards the others.
        let steps = flow.downloaded(1, Ok(pack()));
        assert!(replies(&steps).is_empty());
        assert_eq!(downloads(&steps), [2]);
        let steps = flow.downloaded(2, Err(failed("x")));
        assert!(replies(&steps).is_empty());
        assert_eq!(downloads(&steps), [3]);
        let steps = flow.downloaded(3, Ok(pack()));
        assert_eq!(replies(&steps), [DISCARDED, FAILED_DOWNLOAD, DISCARDED]);
        assert_eq!(steps.len(), 3);
        assert!(flow.pending_stack().is_empty());
    }

    #[test]
    fn packs_asked_for_together_are_loaded_by_one_reload() {
        let mut flow = allowed(Flow::new());
        flow.push(numbered(1));
        flow.push(numbered(2));
        assert!(!flow.downloaded(1, Ok(pack())).contains(&Step::Reload));
        assert!(flow.downloaded(2, Ok(pack())).contains(&Step::Reload));
        assert_eq!(replies(&flow.reloaded(true)), [LOADED, LOADED]);
        // A reload the player caused answers nothing.
        assert!(flow.reloaded(true).is_empty());
        flow.push(numbered(3));
        flow.push(numbered(4));
        flow.downloaded(3, Ok(pack()));
        assert!(flow.pop(Some(4)).contains(&Step::Reload));
        assert_eq!(replies(&flow.reloaded(true)), [LOADED; 3]);
    }

    #[test]
    fn a_question_left_over_from_configuration_is_dropped() {
        let mut flow = Flow::new();
        flow.push(numbered(1));
        flow.enter_play();
        assert!(matches!(flow.push(numbered(2)).as_slice(), [Step::Ask(_)]));
        assert_eq!(replies(&flow.answer(2, true)), [ACCEPTED]);
    }

    #[test]
    fn a_pack_that_arrives_during_a_reload_shows_in_the_pending_ids() {
        let mut flow = allowed(Flow::new());
        flow.push(numbered(1));
        assert!(flow.downloaded(1, Ok(pack())).contains(&Step::Reload));
        let building = flow.pending_ids();
        flow.push(numbered(2));
        assert!(!flow.downloaded(2, Ok(pack())).contains(&Step::Reload));
        assert_ne!(flow.pending_ids(), building);
        assert_eq!(replies(&flow.reloaded(true)), [LOADED, LOADED]);
        assert!(flow.reloaded(true).is_empty());
    }

    #[test]
    fn a_waiting_pack_that_is_popped_or_replaced_is_never_downloaded() {
        let mut flow = allowed(Flow::new());
        flow.push(numbered(1));
        flow.push(numbered(2));
        flow.push(numbered(3));
        assert_eq!(replies(&flow.pop(Some(2))), [DISCARDED]);
        assert!(!flow.download_abandoned());
        let steps = flow.push(numbered(3));
        assert_eq!(replies(&steps), [DISCARDED, ACCEPTED]);
        assert!(downloads(&steps).is_empty());
        assert_eq!(downloads(&flow.downloaded(1, Ok(pack()))), [3]);
    }

    #[test]
    fn a_running_download_that_is_popped_is_abandoned_and_its_result_dropped() {
        let mut flow = allowed(Flow::new());
        flow.push(numbered(1));
        flow.push(numbered(2));
        assert_eq!(replies(&flow.pop(Some(1))), [DISCARDED]);
        assert!(flow.download_abandoned());
        let steps = flow.downloaded(1, Ok(pack()));
        assert!(replies(&steps).is_empty());
        assert_eq!(downloads(&steps), [2]);
        assert!(!flow.download_abandoned());
        assert!(flow.pending_stack().is_empty());
    }

    #[test]
    fn a_running_download_that_is_replaced_restarts_after_the_old_one_ends() {
        let mut flow = allowed(Flow::new());
        flow.push(numbered(1));
        let steps = flow.push(numbered(1));
        assert_eq!(replies(&steps), [DISCARDED, ACCEPTED]);
        assert!(downloads(&steps).is_empty());
        assert!(flow.download_abandoned());
        let steps = flow.downloaded(1, Err(failed("cancelled")));
        assert!(replies(&steps).is_empty());
        assert_eq!(downloads(&steps), [1]);
        assert!(!flow.download_abandoned());
        assert_eq!(replies(&flow.downloaded(1, Ok(pack()))), [DOWNLOADED]);
    }

    #[test]
    fn the_number_of_packs_is_limited() {
        let mut flow = allowed(Flow::with_limits(3, MAX_PACK_BYTES));
        for id in 1..=3 {
            assert_eq!(replies(&flow.push(numbered(id))), [ACCEPTED]);
        }
        assert_eq!(replies(&flow.push(numbered(4))), [FAILED_DOWNLOAD]);
        assert_eq!(replies(&flow.push(numbered(2))), [DISCARDED, ACCEPTED]);
        assert_eq!(replies(&flow.pop(Some(1))), [DISCARDED]);
        assert_eq!(replies(&flow.push(numbered(4))), [ACCEPTED]);
    }

    #[test]
    fn the_total_size_of_kept_packs_is_limited() {
        let size = pack().archive_size();
        assert!(size > 0);
        let mut flow = allowed(Flow::with_limits(MAX_PACKS, size * 2));
        flow.push(numbered(1));
        flow.push(numbered(2));
        flow.push(numbered(3));
        flow.downloaded(1, Ok(pack()));
        flow.downloaded(2, Ok(pack()));
        assert_eq!(
            replies(&flow.downloaded(3, Ok(pack()))),
            [DISCARDED, DISCARDED, FAILED_DOWNLOAD]
        );
        for id in [1, 2] {
            flow.push(numbered(id));
            assert_eq!(replies(&flow.downloaded(id, Ok(pack()))), [DOWNLOADED]);
        }
        assert_eq!(flow.pending_stack().len(), 2);
        flow.push(numbered(3));
        assert_eq!(replies(&flow.downloaded(3, Ok(pack()))), [FAILED_DOWNLOAD]);

        let mut flow = allowed(Flow::with_limits(MAX_PACKS, size - 1));
        flow.push(numbered(1));
        assert_eq!(replies(&flow.downloaded(1, Ok(pack()))), [FAILED_DOWNLOAD]);
        assert!(flow.pending_stack().is_empty());
    }

    #[test]
    fn publishing_changes_the_generation() {
        publish(Vec::new());
        let before = generation();
        publish(Vec::new());
        assert_eq!(generation(), before);
        publish(vec![pack()]);
        assert_eq!(active().len(), 1);
        let with_pack = generation();
        assert_ne!(with_pack, before);
        publish(Vec::new());
        assert_ne!(generation(), with_pack);
    }
}
