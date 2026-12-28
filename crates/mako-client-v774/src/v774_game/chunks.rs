//! Decodes the 1.21.11 chunks on a thread of their own, so that loading them does not hold up the
//! frames.
//!
//! A chunk keeps its place among the packets: the decoder and the game get the same slot. The
//! game decodes a chunk itself when it comes to it before the decoder does, and waits for one the
//! decoder is busy with.

use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use mako_protocol::v774::chunk::ChunkData;
use mako_protocol::v774::session::PlayEvent;
use mako_world_v774::{DecodedChunk, Dimension, WorldError};

use super::NetMessage;

/// What the network thread sends the game.
pub enum GameMessage {
    Net(NetMessage),
    Chunk(PendingChunk),
}

enum Slot {
    Raw(Box<ChunkData>, Dimension),
    Done(Result<DecodedChunk, WorldError>),
}

/// A chunk on its way to the game. The slot is empty once the game has it.
#[derive(Clone)]
pub struct PendingChunk {
    pub x: i32,
    pub z: i32,
    slot: Arc<Mutex<Option<Slot>>>,
}

impl PendingChunk {
    fn new(chunk: Box<ChunkData>, dimension: Dimension) -> Self {
        Self {
            x: chunk.x,
            z: chunk.z,
            slot: Arc::new(Mutex::new(Some(Slot::Raw(chunk, dimension)))),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Option<Slot>> {
        self.slot.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn decode(&self) {
        let mut slot = self.lock();
        *slot = match slot.take() {
            Some(Slot::Raw(chunk, dimension)) => {
                Some(Slot::Done(DecodedChunk::decode_owned(*chunk, dimension)))
            }
            other => other,
        };
    }

    /// The decoded chunk, `None` when it was taken before.
    pub fn take(&self) -> Option<Result<DecodedChunk, WorldError>> {
        let slot = self.lock().take()?;
        Some(match slot {
            Slot::Raw(chunk, dimension) => DecodedChunk::decode_owned(*chunk, dimension),
            Slot::Done(decoded) => decoded,
        })
    }
}

pub struct ChunkDecoder {
    queue: Sender<PendingChunk>,
    /// The dimension the game's world has when it comes to the next message.
    dimension: Option<Dimension>,
}

impl ChunkDecoder {
    /// `None` when the thread could not be started. It ends with the decoder.
    pub fn start() -> Option<Self> {
        let (queue, waiting) = mpsc::channel::<PendingChunk>();
        let spawned = std::thread::Builder::new()
            .name("mako-chunks".into())
            .spawn(move || waiting.iter().for_each(|chunk| chunk.decode()));
        if let Err(error) = spawned {
            log::warn!("could not start the chunk decoder: {error}");
            return None;
        }
        Some(Self {
            queue,
            dimension: None,
        })
    }

    /// Queues a chunk; every other message goes on as it is.
    pub fn pass(&mut self, message: NetMessage) -> GameMessage {
        match message {
            NetMessage::Dimension(dimension) => {
                self.dimension = Some(dimension);
                GameMessage::Net(message)
            }
            NetMessage::Event(event) if matches!(*event, PlayEvent::Chunk(_)) => {
                match (*event, self.dimension) {
                    (PlayEvent::Chunk(chunk), Some(dimension)) => {
                        let chunk = PendingChunk::new(chunk, dimension);
                        // Without the thread the game decodes it.
                        self.queue.send(chunk.clone()).ok();
                        GameMessage::Chunk(chunk)
                    }
                    (event, _) => GameMessage::Net(NetMessage::Event(Box::new(event))),
                }
            }
            message => GameMessage::Net(message),
        }
    }
}

#[cfg(test)]
mod tests {
    use mako_protocol::v774::chunk::LightData;

    use super::*;

    /// A chunk of air. A section of one block and one biome is six bytes.
    fn air(x: i32, z: i32) -> Box<ChunkData> {
        Box::new(ChunkData {
            x,
            z,
            heightmaps: Vec::new(),
            data: vec![0; 6 * Dimension::OVERWORLD.sections()],
            block_entities: Vec::new(),
            light: LightData::default(),
        })
    }

    #[test]
    fn a_chunk_is_the_same_whoever_decodes_it() {
        let [here, there] = [(); 2].map(|()| PendingChunk::new(air(1, 2), Dimension::OVERWORLD));
        there.decode();
        assert!(matches!(&*there.lock(), Some(Slot::Done(Ok(_)))));
        let decoded = there.take().unwrap().unwrap();
        assert_eq!((decoded.x, decoded.z), (1, 2));
        assert_eq!(here.take().unwrap().unwrap(), decoded);
        here.decode();
        assert!(here.take().is_none());
    }

    #[test]
    fn a_broken_chunk_is_an_error_for_the_game() {
        let mut chunk = air(0, 0);
        chunk.data.pop();
        let chunk = PendingChunk::new(chunk, Dimension::OVERWORLD);
        chunk.decode();
        assert!(matches!(chunk.take(), Some(Err(WorldError::Sections(_)))));
    }

    #[test]
    fn chunks_are_queued_once_the_dimension_is_known() {
        let mut decoder = ChunkDecoder::start().unwrap();
        let event = || NetMessage::Event(Box::new(PlayEvent::Chunk(air(3, 4))));
        assert!(matches!(
            decoder.pass(event()),
            GameMessage::Net(NetMessage::Event(_))
        ));
        let dimension = NetMessage::Dimension(Dimension::OVERWORLD);
        assert!(matches!(
            decoder.pass(dimension),
            GameMessage::Net(NetMessage::Dimension(_))
        ));
        let GameMessage::Chunk(chunk) = decoder.pass(event()) else {
            panic!("the chunk was not queued");
        };
        let decoded = chunk.take().unwrap().unwrap();
        assert_eq!((decoded.x, decoded.z), (3, 4));
    }
}
