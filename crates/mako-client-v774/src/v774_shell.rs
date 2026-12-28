// The 1.21.11 game inside the title screen's window. The title screen keeps
// the window; this loads the 1.21.11 assets on threads once it is on screen,
// joins servers on a thread so the menu never stalls, and builds the game
// once both are ready.

use std::sync::OnceLock;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::thread::JoinHandle;

use anyhow::Result;

use crate::net_types::Target;
use crate::v774_game::{self, Assets, Game, Net, Start};

enum AssetState {
    /// Not begun: the title screen needs the processor first.
    Waiting,
    Loading(JoinHandle<Result<Assets>>),
    Ready(Box<Assets>),
    Failed(String),
    /// Handed to the running game; it gives them back when it ends.
    Lent,
}

enum Pending {
    Connect(Target, Receiver<Result<Net>>),
    Worlds(Target),
}

pub struct Shell {
    assets: AssetState,
    pending: Option<Pending>,
}

/// What a poll found: a game ready to take the window, or why a start failed.
pub enum Polled {
    Start(Box<Game>),
    Failed(String),
}

static LOAD_GATE: OnceLock<fn()> = OnceLock::new();

/// Sets what a load waits for on its thread before it reads anything, so a small machine can draw the title screen
/// first.
pub fn set_load_gate(gate: fn()) {
    let _ = LOAD_GATE.set(gate);
}

fn load() -> AssetState {
    AssetState::Loading(std::thread::spawn(|| {
        if let Some(gate) = LOAD_GATE.get() {
            gate();
        }
        v774_game::load_assets()
    }))
}

impl Default for Shell {
    fn default() -> Self {
        Self {
            assets: AssetState::Waiting,
            pending: None,
        }
    }
}

impl Shell {
    /// Starts loading the assets, if nobody did yet. Loading takes every core, which would hold up
    /// the first frame of the title screen.
    pub fn load(&mut self) {
        if matches!(self.assets, AssetState::Waiting) {
            self.assets = load();
        }
    }

    pub fn connect(&mut self, target: Target) {
        self.load();
        let (sender, receiver) = channel();
        let join = target.clone();
        std::thread::spawn(move || {
            let _ = sender.send(v774_game::connect_saved(&join));
        });
        self.pending = Some(Pending::Connect(target, receiver));
    }

    pub fn open_worlds(&mut self, player: Target) {
        self.load();
        self.pending = Some(Pending::Worlds(player));
    }

    /// Drops a join in progress; its thread finishes on its own and the
    /// connection closes with it.
    pub fn cancel(&mut self) {
        self.pending = None;
    }

    /// The game ended and returned its assets for the next start.
    pub fn give_back(&mut self, assets: Assets) {
        self.assets = AssetState::Ready(Box::new(assets));
    }

    pub fn poll(&mut self) -> Option<Polled> {
        if matches!(&self.assets, AssetState::Loading(handle) if handle.is_finished())
            && let AssetState::Loading(handle) =
                std::mem::replace(&mut self.assets, AssetState::Lent)
        {
            self.assets = match handle.join() {
                Ok(Ok(assets)) => {
                    log::info!("speed: files loaded, {} frames", SPEED_FRAMES.load(std::sync::atomic::Ordering::Relaxed));
                    AssetState::Ready(Box::new(assets))
                }
                Ok(Err(error)) => AssetState::Failed(format!("{error:#}")),
                Err(_) => AssetState::Failed("loading the 1.21.11 files stopped".into()),
            };
        }
        self.pending.as_ref()?;
        if let AssetState::Failed(reason) = &self.assets {
            let reason = format!("Cannot load Minecraft 1.21.11: {reason}");
            self.pending = None;
            self.assets = load();
            return Some(Polled::Failed(reason));
        }
        if !matches!(self.assets, AssetState::Ready(_)) {
            return None;
        }
        let start = match self.pending.take()? {
            Pending::Worlds(player) => Start::Singleplayer(player),
            Pending::Connect(target, receiver) => match receiver.try_recv() {
                Ok(Ok(net)) => Start::Connected(target, net),
                Ok(Err(error)) => {
                    let address = format!("{}:{}", target.host, target.port);
                    let reason = crate::connect_error::friendly_connect_error(&error, &address)
                        .unwrap_or_else(|| format!("{error:#}"));
                    return Some(Polled::Failed(reason));
                }
                Err(TryRecvError::Empty) => {
                    self.pending = Some(Pending::Connect(target, receiver));
                    return None;
                }
                Err(TryRecvError::Disconnected) => {
                    return Some(Polled::Failed("The join stopped".into()));
                }
            },
        };
        let AssetState::Ready(assets) = std::mem::replace(&mut self.assets, AssetState::Lent)
        else {
            return None;
        };
        let started = std::time::Instant::now();
        match Game::hosted(start, *assets) {
            Ok(game) => {
                log::info!("1.21.11 game built in {} ms", started.elapsed().as_millis());
                Some(Polled::Start(Box::new(game)))
            }
            Err(error) => {
                self.assets = load();
                Some(Polled::Failed(format!("{error:#}")))
            }
        }
    }
}

pub static SPEED_FRAMES: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
