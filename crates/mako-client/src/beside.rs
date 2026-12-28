//! Work that runs beside the caller's own where the machine has room for it.

use std::thread::{Builder, Scope, ScopedJoinHandle};

/// A piece of work: done already, or on its way on a thread of its own.
pub enum Beside<'scope, T> {
    Done(T),
    Running(ScopedJoinHandle<'scope, T>),
}

impl<'scope, T: Send + 'scope> Beside<'scope, T> {
    /// Does the work right here when `split` is off or no thread can be started.
    pub fn start<'env>(
        scope: &'scope Scope<'scope, 'env>,
        split: bool,
        work: impl FnOnce() -> T + Copy + Send + 'scope,
    ) -> Self {
        if split
            && let Ok(thread) = Builder::new()
                .name("mako-assets".into())
                .spawn_scoped(scope, work)
        {
            return Self::Running(thread);
        }
        Self::Done(work())
    }

    pub fn finish(self) -> T {
        match self {
            Self::Done(result) => result,
            Self::Running(thread) => thread
                .join()
                .unwrap_or_else(|panic| std::panic::resume_unwind(panic)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_result_is_the_same_with_and_without_a_thread() {
        let text = String::from("grass");
        for split in [false, true] {
            let (own, beside) = std::thread::scope(|scope| {
                let work = Beside::start(scope, split, || text.len());
                assert_eq!(matches!(work, Beside::Done(_)), !split);
                (text.to_uppercase(), work.finish())
            });
            assert_eq!((own.as_str(), beside), ("GRASS", 5));
        }
    }
}
