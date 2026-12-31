use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

/// How a sound that is followed plays now.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LiveState {
    pub volume: f32,
    pub pitch: f32,
    pub at: [f64; 3],
}

#[derive(Debug)]
pub(crate) struct Live {
    volume: AtomicU32,
    pitch: AtomicU32,
    at: [AtomicU64; 3],
    stopped: AtomicBool,
    ended: AtomicBool,
}

impl Live {
    fn new(state: LiveState) -> Self {
        Self {
            volume: AtomicU32::new(state.volume.to_bits()),
            pitch: AtomicU32::new(state.pitch.to_bits()),
            at: state.at.map(|v| AtomicU64::new(v.to_bits())),
            stopped: AtomicBool::new(false),
            ended: AtomicBool::new(false),
        }
    }

    pub(crate) fn state(&self) -> LiveState {
        LiveState {
            volume: f32::from_bits(self.volume.load(Ordering::Relaxed)),
            pitch: f32::from_bits(self.pitch.load(Ordering::Relaxed)),
            at: std::array::from_fn(|i| f64::from_bits(self.at[i].load(Ordering::Relaxed))),
        }
    }

    pub(crate) fn stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }

    pub(crate) fn ended(&self) -> bool {
        self.ended.load(Ordering::Acquire)
    }

    pub(crate) fn end(&self) {
        self.ended.store(true, Ordering::Release);
    }

    /// Its voice went with the output, and it gets another one.
    pub(crate) fn revive(&self) {
        self.ended.store(false, Ordering::Release);
    }
}

/// A playing sound whose volume, pitch and place can still change. It stops when this is dropped.
#[derive(Debug)]
pub struct LiveSound(Arc<Live>);

impl LiveSound {
    pub(crate) fn new(state: LiveState) -> (Self, Arc<Live>) {
        let live = Arc::new(Live::new(state));
        (Self(live.clone()), live)
    }

    /// The next piece of audio plays like this. The volume glides there, the pitch steps.
    pub fn set(&self, state: LiveState) {
        self.0
            .volume
            .store(state.volume.to_bits(), Ordering::Relaxed);
        self.0.pitch.store(state.pitch.to_bits(), Ordering::Relaxed);
        for (slot, value) in self.0.at.iter().zip(state.at) {
            slot.store(value.to_bits(), Ordering::Relaxed);
        }
    }

    pub fn state(&self) -> LiveState {
        self.0.state()
    }

    /// Whether it no longer plays: it reached its end, was stopped or never got a voice.
    pub fn ended(&self) -> bool {
        self.0.ended()
    }
}

impl Drop for LiveSound {
    fn drop(&mut self) {
        self.0.stopped.store(true, Ordering::Release);
    }
}

/// The voice's end of a followed sound: when the voice goes, whatever the reason, the sound ended.
pub(crate) struct Followed(pub(crate) Arc<Live>);

impl Drop for Followed {
    fn drop(&mut self) {
        self.0.end();
    }
}
