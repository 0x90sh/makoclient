//! The game's jar, opened once with the assets and kept for everything that needs one more
//! picture or model while playing. Opening it reads the list of its 28,000 files: that takes
//! longer than a frame, and the list several megabytes.

use std::sync::{Arc, Mutex, PoisonError};

use mako_assets::{ResourcePack, VersionJar};

#[derive(Clone)]
pub struct GameFiles {
    /// Empty only while a caller has it.
    jar: Arc<Mutex<Option<VersionJar>>>,
    packs: Arc<[ResourcePack]>,
}

impl GameFiles {
    pub fn new(jar: VersionJar, packs: Vec<ResourcePack>) -> Self {
        // This also drops the list of names the jar may have made for itself.
        let jar = jar.with_packs(Vec::new());
        Self {
            jar: Arc::new(Mutex::new(Some(jar))),
            packs: packs.into(),
        }
    }

    /// What `work` makes of the jar as the game ships it. It must not ask these files again.
    pub fn plain<T>(&self, work: impl FnOnce(&mut VersionJar) -> Option<T>) -> Option<T> {
        self.with(Vec::new(), work)
    }

    /// Like `plain`, with the resource packs of the assets on top of the jar.
    pub fn packed<T>(&self, work: impl FnOnce(&mut VersionJar) -> Option<T>) -> Option<T> {
        self.with(self.packs.to_vec(), work)
    }

    /// The jar with the resource packs of the assets on top, for a thread of its own.
    pub fn copy(&self) -> Option<VersionJar> {
        let held = self.jar.lock().unwrap_or_else(PoisonError::into_inner);
        Some(held.as_ref()?.clone().with_packs(self.packs.to_vec()))
    }

    /// The file at `path` as the game ships it.
    pub fn read(&self, path: &str) -> Option<Vec<u8>> {
        self.plain(|jar| jar.read(path).ok())
    }

    fn with<T>(
        &self,
        packs: Vec<ResourcePack>,
        work: impl FnOnce(&mut VersionJar) -> Option<T>,
    ) -> Option<T> {
        let mut held = self.jar.lock().unwrap_or_else(PoisonError::into_inner);
        let mut jar = held.take()?.with_packs(packs);
        let made = work(&mut jar);
        *held = Some(jar);
        made
    }
}
