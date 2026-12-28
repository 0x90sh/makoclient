/// Drops a large value, such as a world that was left, on a thread of its own and gives its memory back.
pub fn drop_later<T: Send + 'static>(value: T) {
    let spawned = std::thread::Builder::new()
        .name("mako-teardown".into())
        .spawn(move || {
            drop(value);
            give_back();
        });
    if let Err(error) = spawned {
        log::warn!("cannot start a teardown thread, dropping in place: {error}");
    }
}

/// Returns freed memory to the system now. The allocator does it by itself only while it is busy, so without this what
/// a start or a world freed at its end stays with the game. Takes a few milliseconds: not for the main thread.
pub fn give_back() {
    // The allocator ignores the request on a thread that has not allocated anything yet.
    drop(std::hint::black_box(Box::new(0_u8)));
    mako_sysmem::release_freed_memory();
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{Receiver, Sender, channel};
    use std::time::Duration;

    use super::*;

    struct Slow {
        release: Receiver<()>,
        done: Sender<()>,
    }

    impl Drop for Slow {
        fn drop(&mut self) {
            let _ = self.release.recv_timeout(Duration::from_secs(10));
            let _ = self.done.send(());
        }
    }

    #[test]
    fn drop_later_returns_before_the_slow_drop_finishes() {
        let (release_tx, release) = channel();
        let (done, done_rx) = channel();
        drop_later(Slow { release, done });
        assert!(done_rx.try_recv().is_err());
        release_tx.send(()).expect("release");
        assert!(done_rx.recv_timeout(Duration::from_secs(10)).is_ok());
    }
}
