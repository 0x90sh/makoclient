//! The lists of waiting ticks, one for blocks and one for fluids (`1.21.11-block-base`, `1.21.11-block-order`).

use std::cmp::Reverse;
use std::collections::{BinaryHeap, VecDeque};
use std::hash::Hash;

use rustc_hash::{FxHashMap, FxHashSet};

use super::Cell;

/// So many of a list run in one game tick; the others stay for the next (`flood`, `flood_fluid`).
pub(super) const MOST_AT_ONCE: usize = 65_536;
/// Ours, for the memory: nothing that is asked for beyond this is taken.
const MOST_WAITING: usize = 1_000_000;

/// The first runs first when several are due.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[allow(
    dead_code,
    reason = "for the families of the packages that build on this"
)]
pub(in crate::v774) enum Priority {
    ExtremelyHigh,
    VeryHigh,
    High,
    Normal,
}

/// A tick is asked for one of the four; each waits apart from the others.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[allow(
    dead_code,
    reason = "for the families of the packages that build on this"
)]
pub(in crate::v774) enum Fluid {
    Water,
    FlowingWater,
    Lava,
    FlowingLava,
}

/// Compared from the first field on, which is the order inside a chunk. No two have the same `asked`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Wait<K> {
    due: i64,
    priority: Priority,
    asked: u64,
    at: Cell,
    what: K,
}

type Chunk = (i32, i32);

/// What waits, by chunk, and what was taken for the present tick.
#[derive(Debug)]
pub(super) struct Waiting<K> {
    chunks: FxHashMap<Chunk, BinaryHeap<Reverse<Wait<K>>>>,
    known: FxHashSet<(Cell, K)>,
    /// Nothing is due before.
    earliest: i64,
    asked: u64,
    taken: VecDeque<(Cell, K)>,
    /// The same as `taken`, to look one up.
    running: FxHashSet<(Cell, K)>,
}

impl<K> Default for Waiting<K> {
    fn default() -> Self {
        Self {
            chunks: FxHashMap::default(),
            known: FxHashSet::default(),
            earliest: i64::MAX,
            asked: 0,
            taken: VecDeque::new(),
            running: FxHashSet::default(),
        }
    }
}

fn chunk_of((x, _, z): Cell) -> Chunk {
    (x >> 4, z >> 4)
}

impl<K: Copy + Ord + Hash> Waiting<K> {
    /// Whoever asks again while one waits gets nothing: the first stays, with its time and its priority.
    pub(super) fn ask(&mut self, at: Cell, what: K, due: i64, priority: Priority) {
        if self.known.len() >= MOST_WAITING || !self.known.insert((at, what)) {
            return;
        }
        self.asked += 1;
        self.earliest = self.earliest.min(due);
        let asked = self.asked;
        let wait = Wait {
            due,
            priority,
            asked,
            at,
            what,
        };
        let list = self.chunks.entry(chunk_of(at)).or_default();
        list.push(Reverse(wait));
    }

    /// One was asked for and has not been taken yet.
    pub(super) fn waits(&self, at: Cell, what: K) -> bool {
        self.known.contains(&(at, what))
    }

    /// One was taken for this tick and has not run yet.
    pub(super) fn runs_now(&self, at: Cell, what: K) -> bool {
        self.running.contains(&(at, what))
    }

    pub(super) fn is_empty(&self) -> bool {
        self.known.is_empty()
    }

    pub(super) fn has_chunk(&self, chunk: Chunk) -> bool {
        self.chunks.contains_key(&chunk)
    }

    /// Takes what is due, before the first of it runs. A chunk shows only its first wait, and of these the one
    /// with the best priority goes, then the one that was asked for first; due times of different chunks are not
    /// compared (`leftover_chunks`).
    pub(super) fn take_due(&mut self, now: i64, ticking: &dyn Fn(Chunk) -> bool) {
        if self.earliest > now {
            return;
        }
        let first_due = |list: &BinaryHeap<Reverse<Wait<K>>>| {
            let Reverse(wait) = list.peek()?;
            (wait.due <= now).then_some((wait.priority, wait.asked))
        };
        let mut firsts: BinaryHeap<_> = self
            .chunks
            .iter()
            .filter(|(chunk, _)| ticking(**chunk))
            .filter_map(|(chunk, list)| Some(Reverse((first_due(list)?, *chunk))))
            .collect();
        while self.taken.len() < MOST_AT_ONCE {
            let Some(Reverse((_, chunk))) = firsts.pop() else {
                break;
            };
            let Some(list) = self.chunks.get_mut(&chunk) else {
                continue;
            };
            if let Some(Reverse(wait)) = list.pop() {
                let key = (wait.at, wait.what);
                self.known.remove(&key);
                self.running.insert(key);
                self.taken.push_back(key);
            }
            if let Some(first) = first_due(list) {
                firsts.push(Reverse((first, chunk)));
            } else if list.is_empty() {
                self.chunks.remove(&chunk);
            }
        }
        let firsts = self.chunks.values().filter_map(BinaryHeap::peek);
        let due = firsts.map(|Reverse(wait)| wait.due).min();
        self.earliest = due.unwrap_or(i64::MAX);
    }

    /// The next one that was taken.
    pub(super) fn next(&mut self) -> Option<(Cell, K)> {
        let next = self.taken.pop_front()?;
        self.running.remove(&next);
        Some(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(list: &mut Waiting<Fluid>, now: i64) -> Vec<Cell> {
        list.take_due(now, &|_| true);
        std::iter::from_fn(|| list.next())
            .map(|(at, _)| at)
            .collect()
    }

    /// The seventeen of `leftover_chunks`, tick 8, in the order in which they were asked for, and the recorded
    /// order in which they ran.
    #[test]
    fn what_is_left_over_runs_as_in_the_real_game() {
        use Priority::{High, Normal};
        let asked = [
            ((-5, 4), 8, Normal),
            ((5, 4), 8, Normal),
            ((0, 6), 7, Normal),
            ((-1, 6), 7, Normal),
            ((1, 6), 7, Normal),
            ((-2, 6), 7, Normal),
            ((2, 6), 7, Normal),
            ((-3, 6), 7, Normal),
            ((3, 6), 7, Normal),
            ((-4, 6), 7, Normal),
            ((4, 6), 7, Normal),
            ((-5, 6), 7, Normal),
            ((6, 6), 8, Normal),
            ((-6, 6), 8, Normal),
            ((6, 4), 8, High),
            ((-7, 4), 8, High),
            ((17, 4), 8, High),
        ];
        let ran = [
            (17, 4),
            (0, 6),
            (-1, 6),
            (1, 6),
            (-2, 6),
            (2, 6),
            (-3, 6),
            (3, 6),
            (-4, 6),
            (4, 6),
            (6, 4),
            (5, 4),
            (-5, 6),
            (-7, 4),
            (-5, 4),
            (6, 6),
            (-6, 6),
        ];
        let mut list = Waiting::default();
        for ((x, y), due, priority) in asked {
            list.ask((x, y, 7), Fluid::Water, due, priority);
        }
        assert_eq!(run(&mut list, 6), []);
        assert_eq!(run(&mut list, 8), ran.map(|(x, y)| (x, y, 7)));
        assert!(list.is_empty() && list.chunks.is_empty());
    }

    #[test]
    fn no_more_than_the_limit_runs_at_once() {
        let mut list = Waiting::default();
        let cell = |index: i32| (index % 256, 0, index / 256);
        let all = MOST_AT_ONCE as i32 + 10;
        for index in 0..all {
            list.ask(cell(index), Fluid::Lava, 5, Priority::Normal);
        }
        let most = MOST_AT_ONCE as i32;
        assert_eq!(run(&mut list, 5), (0..most).map(cell).collect::<Vec<_>>());
        list.ask(cell(0), Fluid::Lava, 6, Priority::Normal);
        let rest: Vec<Cell> = (most..all).chain([0]).map(cell).collect();
        let mut ran = run(&mut list, 6);
        ran.sort_unstable();
        let mut wanted = rest;
        wanted.sort_unstable();
        assert_eq!(ran, wanted);
    }

    /// Four kinds of fluid wait apart, and what was taken can be asked for again before it runs.
    #[test]
    fn a_wait_is_for_one_thing_at_one_place() {
        let mut list = Waiting::default();
        let at = (-1, 5, -1);
        for (fluid, due) in [
            (Fluid::Water, 3),
            (Fluid::FlowingWater, 2),
            (Fluid::Water, 1),
        ] {
            list.ask(at, fluid, due, Priority::Normal);
        }
        list.take_due(1, &|_| true);
        assert_eq!(list.next(), None, "the first stays, with its time");
        list.take_due(3, &|_| true);
        assert!(!list.waits(at, Fluid::Water) && list.runs_now(at, Fluid::Water));
        list.ask(at, Fluid::Water, 4, Priority::Normal);
        assert_eq!(list.next(), Some((at, Fluid::FlowingWater)));
        assert_eq!(list.next(), Some((at, Fluid::Water)));
        assert!(list.waits(at, Fluid::Water) && !list.runs_now(at, Fluid::Water));
        assert_eq!(run(&mut list, 4), [at]);
    }

    /// Farther away the time goes on, and they run as soon as the chunk is near enough.
    #[test]
    fn a_chunk_that_does_not_tick_keeps_what_waits() {
        let mut list = Waiting::default();
        list.ask((0, 0, 0), Fluid::Water, 1, Priority::Normal);
        list.ask((40, 0, 0), Fluid::Water, 1, Priority::Normal);
        list.take_due(1, &|chunk| chunk == (0, 0));
        assert_eq!(list.next(), Some(((0, 0, 0), Fluid::Water)));
        assert_eq!(list.next(), None);
        assert!(list.has_chunk((2, 0)) && !list.has_chunk((0, 0)));
        assert_eq!(run(&mut list, 60), [(40, 0, 0)]);
    }
}
