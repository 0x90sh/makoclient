//! Throwaway switches of a review.
use std::sync::atomic::{AtomicU32, Ordering};
static WRONG: AtomicU32 = AtomicU32::new(0);
pub fn set(n: u32) {
    WRONG.store(n, Ordering::SeqCst);
}
pub fn on(n: u32) -> bool {
    WRONG.load(Ordering::SeqCst) == n
}
