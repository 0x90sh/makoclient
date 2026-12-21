use std::ops::Deref;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

type Build<T> = Box<dyn FnOnce() -> T + Send>;
type Job = Box<dyn FnOnce() + Send>;

/// Jobs held back until the first frame is drawn, `None` from then on.
static AFTER_FIRST_FRAME: Mutex<Option<Vec<Job>>> = Mutex::new(Some(Vec::new()));

/// A value built on a background thread. The first use waits for it, or builds it on the spot
/// when the background thread has not started yet.
pub struct Deferred<T>(Arc<LazyLock<T, Build<T>>>);

impl<T: Send + Sync + 'static> Deferred<T> {
    /// Starts building now: for what the title screen draws.
    pub fn now(build: impl FnOnce() -> T + Send + 'static) -> Self {
        let value = Self::lazy(build);
        rayon::spawn(value.job());
        value
    }

    /// Starts building after the first frame: for what only a world draws. Building everything at
    /// once slows the start down.
    pub fn after_first_frame(build: impl FnOnce() -> T + Send + 'static) -> Self {
        let value = Self::lazy(build);
        let mut waiting = AFTER_FIRST_FRAME
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        match waiting.as_mut() {
            Some(jobs) => jobs.push(Box::new(value.job())),
            None => rayon::spawn(value.job()),
        }
        value
    }

    fn lazy(build: impl FnOnce() -> T + Send + 'static) -> Self {
        Self(Arc::new(LazyLock::new(Box::new(build) as Build<T>)))
    }

    fn job(&self) -> impl FnOnce() + Send + 'static {
        let value = Arc::clone(&self.0);
        move || {
            LazyLock::force(&value);
        }
    }
}

pub fn first_frame_drawn() {
    let jobs = AFTER_FIRST_FRAME
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take();
    for job in jobs.into_iter().flatten() {
        rayon::spawn(job);
    }
}

impl<T> Clone for Deferred<T> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}

impl<T> Deref for Deferred<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::{Barrier, mpsc};
    use std::time::Duration;

    use super::*;

    #[test]
    fn concurrent_uses_share_one_build() {
        let builds = Arc::new(AtomicU32::new(0));
        let counted = Arc::clone(&builds);
        let value = Deferred::now(move || counted.fetch_add(1, Ordering::Relaxed) + 7);
        let together = Barrier::new(4);
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    together.wait();
                    assert_eq!(*value, 7);
                });
            }
        });
        assert_eq!(builds.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn held_back_values_work_before_and_after_the_first_frame() {
        let early = Deferred::after_first_frame(|| 1);
        assert_eq!(*early, 1);
        let (sender, built) = mpsc::channel();
        let _unused = Deferred::after_first_frame(move || sender.send(2));
        first_frame_drawn();
        assert_eq!(built.recv_timeout(Duration::from_secs(10)), Ok(2));
    }
}
