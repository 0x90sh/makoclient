//! Bakes the models of items on a thread of its own: reading one from the jar takes longer than a
//! frame may, and a wall of item frames brings many at once.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::Duration;

use mako_assets::{FINEST, HeldSprite, MinecraftDir, ResourcePack, VersionJar};

use super::VERSION_ID;

/// What an item is baked from.
pub enum Source {
    Item,
    /// A block model by its path (`block/hopper`).
    Model(String),
    /// A block state: its short name, its properties and which of its random models.
    State(String, Arc<[(Box<str>, Box<str>)]>, usize),
}

/// Bakes it for the world: `jar` has the resource packs on top, and textures keep their size.
pub fn bake(jar: &mut VersionJar, name: &str, source: &Source) -> Option<HeldSprite> {
    match source {
        Source::Item => crate::v774_special_items::held_item(jar, name, FINEST),
        Source::Model(model) => jar.held_model_v774(model, FINEST),
        Source::State(short, properties, choice) => {
            if let Some(look) = crate::v774_special_items::displayed_look(short, properties) {
                return crate::v774_special_items::held_item(jar, &look, FINEST);
            }
            let pairs: Vec<(&str, &str)> = properties
                .iter()
                .map(|(key, value)| (key.as_ref(), value.as_ref()))
                .collect();
            super::block_entity_sprite(jar, short, properties)
                .or_else(|| jar.held_choice_v774(short, &pairs, *choice, FINEST))
                .or_else(|| jar.held_model_v774(&format!("block/{short}"), FINEST))
        }
    }
}

type Baked = (String, Option<HeldSprite>);

struct Worker {
    jobs: Sender<(String, Source)>,
    done: Receiver<Baked>,
}

#[derive(Default)]
pub struct ItemBaker {
    worker: Option<Worker>,
    waiting: usize,
    packs: Arc<[ResourcePack]>,
}

/// More is asked for later: a server that shows ever new blocks fills no queue.
const LONGEST_QUEUE: usize = 256;
/// How long the jar stays open after the last item. Opening it reads the names of its 28,000
/// files, which take several megabytes.
const KEEP_OPEN: Duration = Duration::from_secs(5);

impl ItemBaker {
    /// A baker for the assets with `packs`. What an older one still bakes is lost.
    pub fn with_packs(packs: Arc<[ResourcePack]>) -> Self {
        Self {
            packs,
            ..Self::default()
        }
    }

    /// Orders an item; false when that has to wait.
    pub fn ask(&mut self, name: &str, source: Source) -> bool {
        if self.waiting >= LONGEST_QUEUE {
            return false;
        }
        if self.worker.is_none() {
            let packs = Arc::clone(&self.packs);
            self.worker = start(KEEP_OPEN, move || {
                let jar = MinecraftDir::locate().ok()?.version(VERSION_ID).ok()?;
                Some(jar.with_packs(packs.to_vec()))
            });
        }
        let Some(worker) = &self.worker else {
            return false;
        };
        if worker.jobs.send((name.to_string(), source)).is_err() {
            self.worker = None;
            self.waiting = 0;
            return false;
        }
        self.waiting += 1;
        true
    }

    /// The next finished item, if there is one; `wait` for it while any is on its way.
    pub fn next(&mut self, wait: bool) -> Option<Baked> {
        let worker = self.worker.as_ref().filter(|_| self.waiting > 0)?;
        let baked = if wait {
            worker.done.recv().map_err(|_| TryRecvError::Disconnected)
        } else {
            worker.done.try_recv()
        };
        match baked {
            Ok(baked) => {
                self.waiting -= 1;
                Some(baked)
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                self.worker = None;
                self.waiting = 0;
                None
            }
        }
    }

    pub fn is_idle(&self) -> bool {
        self.waiting == 0
    }
}

fn start(
    keep: Duration,
    mut open: impl FnMut() -> Option<VersionJar> + Send + 'static,
) -> Option<Worker> {
    let (jobs, orders) = channel::<(String, Source)>();
    let (finished, done) = channel();
    let spawned = std::thread::Builder::new()
        .name("item baker".into())
        .spawn(move || {
            mako_sysmem::background::lower_current_thread();
            while let Ok(first) = orders.recv() {
                let mut jar = open();
                let mut order = Some(first);
                while let Some((name, source)) = order {
                    let sprite = jar.as_mut().and_then(|jar| bake(jar, &name, &source));
                    if finished.send((name, sprite)).is_err() {
                        return;
                    }
                    order = orders.recv_timeout(keep).ok();
                }
            }
        });
    match spawned {
        Ok(_) => Some(Worker { jobs, done }),
        Err(error) => {
            log::warn!("no thread for the models of items: {error}");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    #[test]
    fn the_jar_stays_open_for_a_while_after_the_last_item() {
        let opened = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&opened);
        let keep = Duration::from_millis(400);
        let worker = start(keep, move || {
            count.fetch_add(1, Ordering::Relaxed);
            None
        })
        .unwrap();
        let bake = || {
            worker.jobs.send(("apple".into(), Source::Item)).unwrap();
            assert_eq!(worker.done.recv().unwrap().0, "apple");
            opened.load(Ordering::Relaxed)
        };
        assert_eq!(bake(), 1);
        std::thread::sleep(keep / 8);
        assert_eq!(bake(), 1);
        std::thread::sleep(keep * 3);
        assert_eq!(bake(), 2);
    }
}
