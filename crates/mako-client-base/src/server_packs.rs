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
use reqwest::Url;

use crate::pack_download::http_url;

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
pub const REQUIRED_DISCONNECT: &str = "Server requires a custom resource pack";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    pub uuid: u128,
    pub url: String,
    pub hash: String,
    pub forced: bool,
    /// The server's prompt message as plain text.
    pub prompt: Option<String>,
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

#[derive(Debug, Clone, PartialEq, Eq)]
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Asking,
    Downloading,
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

#[derive(Debug, Default)]
pub struct Flow {
    consent: Consent,
    entries: Vec<Entry>,
    reloading: bool,
}

/// True for an address the client may fetch: http or https with a host and no credentials.
pub fn valid_url(address: &str) -> bool {
    Url::parse(address).ok().is_some_and(|url| http_url(&url))
}

impl Flow {
    pub fn new() -> Self {
        Self::default()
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

    /// The packs on the stack plus the ones a reload is about to bring in.
    pub fn pending_stack(&self) -> Vec<ResourcePack> {
        self.entries
            .iter()
            .filter(|entry| matches!(entry.state, State::Active | State::Applying))
            .filter_map(|entry| entry.pack.clone())
            .collect()
    }

    fn position(&self, uuid: u128) -> Option<usize> {
        self.entries.iter().position(|entry| entry.offer.uuid == uuid)
    }

    fn refuse(offer: &Offer, status: i32, steps: &mut Vec<Step>) {
        steps.push(Step::Reply(offer.uuid, status));
        if offer.forced {
            steps.push(Step::Disconnect(REQUIRED_DISCONNECT.into()));
        }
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
            if old.state == State::Active {
                steps.push(Step::Reload);
            }
        }
        match self.consent {
            Consent::Denied => Self::refuse(&offer, DECLINED, &mut steps),
            Consent::Allowed => {
                self.accept(offer, &mut steps);
            }
            Consent::Ask => {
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
        steps.push(Step::Download(offer.clone()));
        match self.position(offer.uuid) {
            Some(i) => self.entries[i].state = State::Downloading,
            None => self.entries.push(Entry {
                offer,
                state: State::Downloading,
                pack: None,
            }),
        }
    }

    /// The player answered the consent screen. The answer counts for the rest of the connection.
    pub fn answer(&mut self, uuid: u128, accept: bool) -> Vec<Step> {
        let mut steps = Vec::new();
        self.consent = if accept {
            Consent::Allowed
        } else {
            Consent::Denied
        };
        let pending: Vec<u128> = self
            .entries
            .iter()
            .filter(|entry| entry.state == State::Asking)
            .map(|entry| entry.offer.uuid)
            .collect();
        for id in pending {
            let Some(i) = self.position(id) else { continue };
            let offer = self.entries[i].offer.clone();
            if accept {
                self.accept(offer, &mut steps);
            } else {
                self.entries.remove(i);
                Self::refuse(&offer, DECLINED, &mut steps);
            }
        }
        let _ = uuid;
        steps
    }

    /// The download of a pack ended.
    pub fn downloaded(&mut self, uuid: u128, result: Result<ResourcePack, String>) -> Vec<Step> {
        let mut steps = Vec::new();
        let Some(i) = self.position(uuid) else {
            return steps;
        };
        if self.entries[i].state != State::Downloading {
            return steps;
        }
        match result {
            Ok(pack) => {
                self.entries[i].pack = Some(pack);
                self.entries[i].state = State::Applying;
                steps.push(Step::Reply(uuid, DOWNLOADED));
                if !self.reloading {
                    self.reloading = true;
                    steps.push(Step::Reload);
                }
            }
            Err(_) => {
                let offer = self.entries.remove(i).offer;
                Self::refuse(&offer, FAILED_DOWNLOAD, &mut steps);
            }
        }
        steps
    }

    /// The assets were rebuilt. `ok` is false when the reload failed.
    pub fn reloaded(&mut self, ok: bool) -> Vec<Step> {
        let mut steps = Vec::new();
        self.reloading = false;
        let applying: Vec<u128> = self
            .entries
            .iter()
            .filter(|entry| entry.state == State::Applying)
            .map(|entry| entry.offer.uuid)
            .collect();
        for id in applying {
            let Some(i) = self.position(id) else { continue };
            if ok {
                self.entries[i].state = State::Active;
                steps.push(Step::Reply(id, LOADED));
            } else {
                let offer = self.entries.remove(i).offer;
                Self::refuse(&offer, FAILED_RELOAD, &mut steps);
            }
        }
        steps
    }

    /// The server removed one pack, or all of them (`None`).
    pub fn pop(&mut self, uuid: Option<u128>) -> Vec<Step> {
        let mut steps = Vec::new();
        let before = self.active().len();
        match uuid {
            Some(id) => self.entries.retain(|entry| entry.offer.uuid != id),
            None => self.entries.clear(),
        }
        if self.active().len() != before {
            steps.push(Step::Reload);
        }
        steps
    }
}

static ACTIVE: Mutex<Vec<ResourcePack>> = Mutex::new(Vec::new());
static GENERATION: AtomicU64 = AtomicU64::new(0);

/// Publishes the packs the server has on the stack now; the game reads them when it builds its
/// assets.
pub fn publish(packs: Vec<ResourcePack>) {
    *ACTIVE.lock().unwrap_or_else(PoisonError::into_inner) = packs;
    GENERATION.fetch_add(1, Ordering::SeqCst);
}

/// The server's packs, bottom to top.
pub fn active() -> Vec<ResourcePack> {
    ACTIVE
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

/// Changes every time [`publish`] runs.
pub fn generation() -> u64 {
    GENERATION.load(Ordering::SeqCst)
}
