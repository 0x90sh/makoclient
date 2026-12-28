//! Bakes the models of items on a thread of its own: reading one from the jar takes longer than a
//! frame may, and a wall of item frames brings many at once.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};

use mako_assets::{HeldSprite, MinecraftDir, ResourcePack, VersionJar};

use super::VERSION_ID;

/// What an item is baked from.
pub enum Source {
    Item,
    /// A block model by its path (`block/hopper`).
    Model(String),
    /// A block state: its short name, its properties and which of its random models.
    State(String, Arc<[(Box<str>, Box<str>)]>, usize),
}

pub fn bake(jar: &mut VersionJar, name: &str, source: &Source) -> Option<HeldSprite> {
    match source {
        Source::Item => jar.held_item_v774(name),
        Source::Model(model) => jar.held_model_v774(model),
        Source::State(short, properties, choice) => {
            let pairs: Vec<(&str, &str)> = properties
                .iter()
                .map(|(key, value)| (key.as_ref(), value.as_ref()))
                .collect();
            super::block_entity_sprite(jar, short, properties)
                .or_else(|| jar.held_choice_v774(short, &pairs, *choice))
                .or_else(|| jar.held_model_v774(&format!("block/{short}")))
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
    packs: Arc<[ResourcePack]>,
    worker: Option<Worker>,
    waiting: usize,
}

/// More is asked for later: a server that shows ever new blocks fills no queue.
const LONGEST_QUEUE: usize = 256;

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
            self.worker = start(Arc::clone(&self.packs));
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

fn start(packs: Arc<[ResourcePack]>) -> Option<Worker> {
    let (jobs, orders) = channel::<(String, Source)>();
    let (finished, done) = channel();
    let spawned = std::thread::Builder::new()
        .name("item baker".into())
        .spawn(move || {
            // The jar stays open as long as there is work.
            while let Ok(first) = orders.recv() {
                let mut jar = MinecraftDir::locate()
                    .ok()
                    .and_then(|dir| dir.version(VERSION_ID).ok())
                    .map(|jar| jar.with_packs(packs.to_vec()));
                let mut order = Some(first);
                while let Some((name, source)) = order {
                    let sprite = jar.as_mut().and_then(|jar| bake(jar, &name, &source));
                    if finished.send((name, sprite)).is_err() {
                        return;
                    }
                    order = orders.try_recv().ok();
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
