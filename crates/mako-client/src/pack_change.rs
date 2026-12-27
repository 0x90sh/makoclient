//! Changes of the resource packs in use. Their textures load on a thread of their own while the old ones stay in use,
//! one change after the other, so the last one asked for is the one that stays.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use mako_assets::ResourcePack;

#[derive(Clone, Debug)]
pub enum ServerPack {
    Downloaded(ResourcePack),
    /// The `resources.zip` of a world on this computer.
    Level(PathBuf),
}

#[derive(Clone, Debug)]
pub enum PackChange {
    /// The options name other packs.
    Selected(Vec<String>),
    /// "Done" in the pack menu: the names for the options and the packs they stand for.
    Menu {
        names: Vec<String>,
        packs: Vec<ResourcePack>,
    },
    /// A server wants its pack on top of the player's.
    Server { hash: String, pack: ServerPack },
    /// The server and its pack are gone.
    LeaveServer,
    /// No packs at all, when the player's own ones cannot be loaded any more.
    Defaults,
}

impl PackChange {
    fn is_choice(&self) -> bool {
        matches!(self, Self::Selected(_) | Self::Menu { .. })
    }

    fn is_server(&self) -> bool {
        matches!(self, Self::Server { .. })
    }
}

/// The changes still to come, and the one that `T` is being loaded for.
pub struct PackChanges<T> {
    waiting: VecDeque<PackChange>,
    running: Option<(PackChange, Receiver<T>)>,
}

impl<T> Default for PackChanges<T> {
    fn default() -> Self {
        Self {
            waiting: VecDeque::new(),
            running: None,
        }
    }
}

impl<T: Send + 'static> PackChanges<T> {
    /// Adds a change. A new choice of the player's own packs takes the place of one that has not started yet.
    pub fn push(&mut self, change: PackChange) {
        if change.is_choice() {
            self.waiting.retain(|waiting| !waiting.is_choice());
        }
        self.waiting.push_back(change);
    }

    pub fn push_first(&mut self, change: PackChange) {
        self.waiting.push_front(change);
    }

    /// Starts the next change unless one is loading. `loader` gets the change and returns what its thread runs.
    pub fn start<L>(&mut self, loader: impl FnOnce(&PackChange) -> L)
    where
        L: FnOnce() -> T + Send + 'static,
    {
        if self.running.is_some() {
            return;
        }
        let Some(change) = self.waiting.pop_front() else {
            return;
        };
        let load = loader(&change);
        let (sender, receiver) = channel();
        let spawned = std::thread::Builder::new()
            .name("mako-pack-change".into())
            .spawn(move || {
                let _ = sender.send(load());
            });
        if let Err(error) = spawned {
            log::warn!("cannot start the resource pack loader: {error}");
        }
        self.running = Some((change, receiver));
    }

    /// The change whose loader ended, with nothing when the loader broke.
    pub fn poll(&mut self) -> Option<(PackChange, Option<T>)> {
        let loaded = match self.running.as_ref()?.1.try_recv() {
            Ok(loaded) => Some(loaded),
            Err(TryRecvError::Disconnected) => None,
            Err(TryRecvError::Empty) => return None,
        };
        self.running.take().map(|(change, _)| (change, loaded))
    }

    /// Drops what the server that was left still wanted.
    pub fn forget_server(&mut self) {
        self.waiting.retain(|change| !change.is_server());
        if self
            .running
            .as_ref()
            .is_some_and(|(change, _)| change.is_server())
        {
            self.running = None;
        }
    }

    pub fn busy(&self) -> bool {
        self.all().next().is_some()
    }

    /// `true` until the packs of the pack menu are in use or have failed.
    pub fn menu_waits(&self) -> bool {
        self.all()
            .any(|change| matches!(change, PackChange::Menu { .. }))
    }

    /// `true` when the player has chosen again since the change that is loading.
    pub fn choice_waits(&self) -> bool {
        self.waiting.iter().any(PackChange::is_choice)
    }

    pub fn server_packs(&self) -> usize {
        self.all().filter(|change| change.is_server()).count()
    }

    /// `true` while a downloaded pack is on its way to the screen.
    pub fn downloaded_pack(&self) -> bool {
        self.all().any(|change| {
            matches!(
                change,
                PackChange::Server {
                    pack: ServerPack::Downloaded(_),
                    ..
                }
            )
        })
    }

    fn all(&self) -> impl Iterator<Item = &PackChange> {
        self.running
            .iter()
            .map(|(change, _)| change)
            .chain(&self.waiting)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    fn selected(name: &str) -> PackChange {
        PackChange::Selected(vec![name.into()])
    }

    fn level(hash: &str) -> PackChange {
        PackChange::Server {
            hash: hash.into(),
            pack: ServerPack::Level(PathBuf::from("resources.zip")),
        }
    }

    fn name(change: &PackChange) -> String {
        match change {
            PackChange::Selected(names) => names.join(","),
            PackChange::Menu { names, .. } => format!("menu {}", names.join(",")),
            PackChange::Server { hash, .. } => format!("server {hash}"),
            PackChange::LeaveServer => "leave".into(),
            PackChange::Defaults => "defaults".into(),
        }
    }

    fn finished(changes: &mut PackChanges<String>) -> (String, Option<String>) {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some((change, loaded)) = changes.poll() {
                return (name(&change), loaded);
            }
            assert!(Instant::now() < deadline, "the loader never ended");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn run_all(changes: &mut PackChanges<String>) -> Vec<String> {
        let mut done = Vec::new();
        while changes.busy() {
            changes.start(|change| {
                let name = name(change);
                move || name
            });
            let (change, loaded) = finished(changes);
            assert_eq!(loaded.as_ref(), Some(&change));
            done.push(change);
        }
        done
    }

    #[test]
    fn only_the_newest_choice_that_has_not_started_is_kept() {
        let mut changes = PackChanges::default();
        changes.push(selected("a"));
        let (go, wait) = channel::<()>();
        changes.start(|_| {
            move || {
                let _ = wait.recv();
                "a".to_owned()
            }
        });
        assert!(!changes.choice_waits());
        changes.push(selected("b"));
        changes.push(PackChange::Menu {
            names: vec!["c".into()],
            packs: Vec::new(),
        });
        assert!(changes.choice_waits() && changes.menu_waits());
        changes.start(|_| || "too early".to_owned());
        assert!(changes.poll().is_none(), "one change loads at a time");
        go.send(()).unwrap();
        assert_eq!(finished(&mut changes).0, "a");
        assert_eq!(run_all(&mut changes), ["menu c"]);
        assert!(!changes.busy());
    }

    #[test]
    fn changes_run_in_the_order_they_came() {
        let mut changes = PackChanges::default();
        changes.push(level("one"));
        changes.push(selected("a"));
        changes.push(level("two"));
        assert_eq!(changes.server_packs(), 2);
        assert!(!changes.downloaded_pack());
        changes.push_first(PackChange::Defaults);
        assert_eq!(
            run_all(&mut changes),
            ["defaults", "server one", "a", "server two"]
        );
    }

    #[test]
    fn leaving_a_server_drops_its_packs_even_while_one_loads() {
        let mut changes = PackChanges::default();
        changes.push(level("one"));
        changes.push(selected("a"));
        changes.push(level("two"));
        changes.start(|_| || "one".to_owned());
        changes.forget_server();
        changes.push(PackChange::LeaveServer);
        assert_eq!(changes.server_packs(), 0);
        assert_eq!(run_all(&mut changes), ["a", "leave"]);
    }

    #[test]
    fn a_change_of_the_player_goes_on_when_a_server_is_left() {
        let mut changes = PackChanges::default();
        changes.push(selected("a"));
        changes.start(|_| || "a".to_owned());
        changes.forget_server();
        assert_eq!(finished(&mut changes).0, "a");
    }

    #[test]
    fn a_broken_loader_ends_its_change_without_a_result() {
        let mut changes = PackChanges::<String>::default();
        changes.push(selected("a"));
        changes.start(|_| || -> String { std::panic::resume_unwind(Box::new("broken")) });
        assert_eq!(finished(&mut changes), ("a".into(), None));
        assert!(!changes.busy());
    }

    #[test]
    fn a_downloaded_pack_shows_until_it_is_in_use() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("resources.zip");
        std::fs::write(&path, include_bytes!("../tests/fixtures/resource-pack.zip")).unwrap();
        let mut changes = PackChanges::default();
        changes.push(PackChange::Server {
            hash: "one".into(),
            pack: ServerPack::Downloaded(crate::packs::load_level(&path).unwrap()),
        });
        assert!(changes.downloaded_pack());
        assert_eq!(run_all(&mut changes), ["server one"]);
        assert!(!changes.downloaded_pack());
    }
}
