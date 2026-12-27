use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

const MAX_CPUS: usize = 64;
const SAMPLE_EVERY: u32 = 16;
const NONE: u32 = u32::MAX;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameThread {
    Main,
    Encode,
    Render,
}

impl FrameThread {
    pub const ALL: [Self; 3] = [Self::Main, Self::Encode, Self::Render];

    pub fn name(self) -> &'static str {
        match self {
            Self::Main => "main",
            Self::Encode => "encode",
            Self::Render => "render",
        }
    }

    fn trace(self) -> &'static Trace {
        &TRACES[self as usize]
    }
}

#[repr(align(128))]
struct Trace {
    ticks: AtomicU32,
    last: AtomicU32,
    moves: AtomicU64,
    sleeps: AtomicU64,
    cpus: [AtomicU64; MAX_CPUS],
}

impl Trace {
    const fn new() -> Self {
        Self {
            ticks: AtomicU32::new(0),
            last: AtomicU32::new(NONE),
            moves: AtomicU64::new(0),
            sleeps: AtomicU64::new(0),
            cpus: [const { AtomicU64::new(0) }; MAX_CPUS],
        }
    }

    fn reset(&self) {
        self.ticks.store(0, Ordering::Relaxed);
        self.last.store(NONE, Ordering::Relaxed);
        self.moves.store(0, Ordering::Relaxed);
        self.sleeps.store(0, Ordering::Relaxed);
        for count in &self.cpus {
            count.store(0, Ordering::Relaxed);
        }
    }
}

static TRACES: [Trace; 3] = [Trace::new(), Trace::new(), Trace::new()];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ThreadUse {
    pub samples: u64,
    pub moves: u64,
    pub sleeps: u64,
    pub cpus: Vec<(u32, u64)>,
}

/// Every frame thread calls this once per frame, on itself.
pub fn sample(thread: FrameThread) {
    let trace = thread.trace();
    let tick = trace.ticks.fetch_add(1, Ordering::Relaxed);
    #[cfg(target_os = "macos")]
    if tick == 0
        && let Err(error) = crate::os::raise_frame_thread()
    {
        log::warn!("cannot raise the {} thread: {error}", thread.name());
    }
    if !tick.is_multiple_of(SAMPLE_EVERY) {
        return;
    }
    let Some(cpu) = crate::os::current_cpu() else {
        return;
    };
    if let Some(count) = trace.cpus.get(cpu as usize) {
        count.fetch_add(1, Ordering::Relaxed);
    }
    let last = trace.last.swap(cpu, Ordering::Relaxed);
    if last != NONE && last != cpu {
        trace.moves.fetch_add(1, Ordering::Relaxed);
    }
    crate::cache_groups::keep_frame_thread();
}

pub fn slept(thread: FrameThread) {
    thread.trace().sleeps.fetch_add(1, Ordering::Relaxed);
}

pub fn reset() {
    for trace in &TRACES {
        trace.reset();
    }
}

pub fn usage(thread: FrameThread) -> ThreadUse {
    let trace = thread.trace();
    let cpus: Vec<(u32, u64)> = trace
        .cpus
        .iter()
        .enumerate()
        .filter_map(|(cpu, count)| {
            let count = count.load(Ordering::Relaxed);
            (count > 0).then_some((cpu as u32, count))
        })
        .collect();
    ThreadUse {
        samples: cpus.iter().map(|&(_, count)| count).sum(),
        moves: trace.moves.load(Ordering::Relaxed),
        sleeps: trace.sleeps.load(Ordering::Relaxed),
        cpus,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_and_sleeps_are_counted_until_reset() {
        for _ in 0..SAMPLE_EVERY * 4 {
            sample(FrameThread::Encode);
        }
        slept(FrameThread::Render);
        slept(FrameThread::Render);
        assert_eq!(usage(FrameThread::Render).sleeps, 2);
        if cfg!(any(windows, target_os = "linux")) {
            let encode = usage(FrameThread::Encode);
            assert!(encode.samples >= 1);
        }
        reset();
        assert_eq!(usage(FrameThread::Render), ThreadUse::default());
        assert_eq!(usage(FrameThread::Encode), ThreadUse::default());
    }
}
