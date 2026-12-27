//! Chunk Batch Received: how many chunks a tick the client says it can take.
//!
//! The rule is fitted to the real client's answers (`chunk_*` in `scenarios/1.21.11-network`, Oracle
//! traces runs 52113185383 and 52114080323): it keeps a mean of the time a chunk takes, from the
//! start of a batch to its end, and asks for what fits into 7 ms.

use std::time::Instant;

const BUDGET_NANOS: f64 = 7_000_000.0;
/// The mean before the first batch, which counts like one batch.
const START_NANOS: f64 = 2_000_000.0;
/// One batch counts at most this much more or less than the mean.
const FAR: f64 = 3.0;
/// The mean weighs as many batches as came before, but no more than this.
const MAX_WEIGHT: i32 = 49;

#[derive(Debug, Clone, Copy)]
pub struct ChunkRate {
    nanos_per_chunk: f64,
    weight: i32,
    batch_started: Instant,
}

impl ChunkRate {
    pub fn new(now: Instant) -> Self {
        Self {
            nanos_per_chunk: START_NANOS,
            weight: 1,
            batch_started: now,
        }
    }

    pub fn start_batch(&mut self, now: Instant) {
        self.batch_started = now;
    }

    /// The end of a batch of `chunks`; gives the chunks a tick to ask for. A batch that never
    /// started counts from the last one that did, an empty one does not count.
    pub fn finish_batch(&mut self, chunks: i32, now: Instant) -> f32 {
        if chunks > 0 {
            let took = now.saturating_duration_since(self.batch_started).as_nanos() as f64;
            let sample = (took / f64::from(chunks))
                .clamp(self.nanos_per_chunk / FAR, self.nanos_per_chunk * FAR);
            let weight = f64::from(self.weight);
            self.nanos_per_chunk = (self.nanos_per_chunk * weight + sample) / (weight + 1.0);
            self.weight = (self.weight + 1).min(MAX_WEIGHT);
        }
        (BUDGET_NANOS / self.nanos_per_chunk) as f32
    }
}
