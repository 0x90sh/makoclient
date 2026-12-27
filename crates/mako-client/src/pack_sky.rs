//! The sky layers of the player's resource packs, read in the background the first time they are shown.

use std::sync::mpsc::{Receiver, TryRecvError, channel};

use mako_assets::ResourcePack;
use mako_render::custom_sky::{CustomSkyLook, PackLayer, SkySource, load_pack_layers};

#[derive(Debug)]
enum State {
    Unread(Vec<ResourcePack>),
    Reading(Receiver<Vec<PackLayer>>),
    Done,
}

/// Sky pictures are large, so nobody waits for them and they cost nothing while no sky shows them.
#[derive(Debug)]
pub struct PackSky(State);

impl PackSky {
    pub fn new(packs: Vec<ResourcePack>) -> Self {
        Self(if packs.is_empty() {
            State::Done
        } else {
            State::Unread(packs)
        })
    }

    /// Starts reading once a sky is `wanted`, and gives the layers out once when they are there.
    pub fn poll(&mut self, wanted: bool) -> Option<Vec<PackLayer>> {
        match &mut self.0 {
            State::Unread(packs) if wanted => {
                let packs = std::mem::take(packs);
                self.0 = read(packs).map_or(State::Done, State::Reading);
                None
            }
            State::Reading(layers) => match layers.try_recv() {
                Ok(layers) => {
                    self.0 = State::Done;
                    Some(layers)
                }
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => {
                    self.0 = State::Done;
                    None
                }
            },
            State::Unread(_) | State::Done => None,
        }
    }
}

pub fn shows_pack(look: Option<&CustomSkyLook>) -> bool {
    look.is_some_and(|look| look.source == SkySource::Pack)
}

fn read(packs: Vec<ResourcePack>) -> Option<Receiver<Vec<PackLayer>>> {
    let (send, layers) = channel();
    std::thread::Builder::new()
        .name("mako-pack-sky".into())
        .spawn(move || match crate::app::version(packs) {
            Ok(mut jar) => {
                let _ = send.send(load_pack_layers(|path| jar.read(path).ok()));
            }
            Err(error) => log::warn!("cannot read the sky of the resource packs: {error}"),
        })
        .inspect_err(|error| log::warn!("cannot read the sky of the resource packs: {error}"))
        .ok()?;
    Some(layers)
}
