use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
pub struct Flag(pub AtomicBool);
impl std::ops::Deref for Flag {
    type Target = bool;
    fn deref(&self) -> &bool {
        if self.0.load(Relaxed) { &true } else { &false }
    }
}
pub static ON: Flag = Flag(AtomicBool::new(true));
pub static HARM: Flag = Flag(AtomicBool::new(true));
pub static TIMES: Flag = Flag(AtomicBool::new(false));
pub static T: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];
pub struct Part(usize, std::time::Instant);
impl Drop for Part {
    fn drop(&mut self) {
        T[self.0].fetch_add(self.1.elapsed().as_nanos() as u64, Relaxed);
    }
}
pub fn part(n: usize) -> Option<Part> {
    TIMES.then(|| Part(n, std::time::Instant::now()))
}
pub fn count(n: usize, by: u64) {
    if *TIMES {
        T[n].fetch_add(by, Relaxed);
    }
}
