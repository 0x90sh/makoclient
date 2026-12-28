use std::ops::Range;

#[derive(Debug)]
pub struct FreeList {
    free: Vec<(u32, u32)>,
    capacity: u32,
    used: u32,
    /// No free block is longer than this, so a longer request fails without a search.
    largest: u32,
}

impl FreeList {
    pub fn new(capacity: u32) -> Self {
        Self {
            free: if capacity == 0 {
                Vec::new()
            } else {
                vec![(0, capacity)]
            },
            capacity,
            used: 0,
            largest: capacity,
        }
    }

    pub fn alloc(&mut self, len: u32) -> Option<u32> {
        if len == 0 || len > self.largest {
            return None;
        }
        let mut longest = 0;
        let mut found = None;
        for (i, &(_, l)) in self.free.iter().enumerate() {
            if l >= len {
                found = Some(i);
                break;
            }
            longest = longest.max(l);
        }
        let Some(i) = found else {
            self.largest = longest;
            return None;
        };
        let (start, l) = self.free[i];
        if l == len {
            self.free.remove(i);
        } else {
            self.free[i] = (start + len, l - len);
        }
        self.used += len;
        Some(start)
    }

    pub fn free(&mut self, start: u32, len: u32) {
        if len == 0 {
            return;
        }
        self.used -= len;
        self.insert(start, len);
    }

    fn insert(&mut self, start: u32, len: u32) {
        let mut i = self.free.partition_point(|&(s, _)| s < start);
        self.free.insert(i, (start, len));
        if i + 1 < self.free.len() && self.free[i].0 + self.free[i].1 == self.free[i + 1].0 {
            self.free[i].1 += self.free[i + 1].1;
            self.free.remove(i + 1);
        }
        if i > 0 && self.free[i - 1].0 + self.free[i - 1].1 == self.free[i].0 {
            self.free[i - 1].1 += self.free[i].1;
            self.free.remove(i);
            i -= 1;
        }
        self.largest = self.largest.max(self.free[i].1);
    }

    /// Adds free room at the end. A smaller capacity changes nothing.
    pub fn grow(&mut self, capacity: u32) {
        if capacity > self.capacity {
            let added = capacity - self.capacity;
            self.insert(self.capacity, added);
            self.capacity = capacity;
        }
    }

    pub fn capacity(&self) -> u32 {
        self.capacity
    }

    pub fn free_total(&self) -> u32 {
        self.capacity - self.used
    }

    pub fn used(&self) -> u32 {
        self.used
    }
}

/// Ranges of a buffer that changed since they were last written.
#[derive(Debug, Default)]
pub struct Dirty {
    ranges: Vec<(u32, u32)>,
}

impl Dirty {
    pub fn mark(&mut self, start: u32, len: u32) {
        if len == 0 {
            return;
        }
        match self.ranges.last_mut() {
            Some(last) if last.1 == start => last.1 += len,
            _ => self.ranges.push((start, start + len)),
        }
    }

    pub fn mark_all(&mut self, len: u32) {
        self.ranges.clear();
        self.mark(0, len);
    }

    pub fn is_empty(&self) -> bool {
        self.ranges.is_empty()
    }

    /// Hands out the marked ranges in order and forgets them. Ranges at most `gap` apart come as
    /// one, so many small changes need few buffer writes.
    pub fn drain(&mut self, gap: u32, mut write: impl FnMut(Range<u32>)) {
        self.ranges.sort_unstable();
        let mut open: Option<(u32, u32)> = None;
        for &(start, end) in &self.ranges {
            open = match open {
                Some((from, to)) if start <= to.saturating_add(gap) => Some((from, to.max(end))),
                Some((from, to)) => {
                    write(from..to);
                    Some((start, end))
                }
                None => Some((start, end)),
            };
        }
        if let Some((from, to)) = open {
            write(from..to);
        }
        self.ranges.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allocates_sequentially_and_exhausts() {
        let mut f = FreeList::new(100);
        assert_eq!(f.alloc(40), Some(0));
        assert_eq!(f.alloc(60), Some(40));
        assert_eq!(f.alloc(1), None);
        assert_eq!(f.used(), 100);
    }

    #[test]
    fn freed_blocks_coalesce() {
        let mut f = FreeList::new(100);
        let a = f.alloc(30).unwrap();
        let b = f.alloc(30).unwrap();
        let c = f.alloc(30).unwrap();
        f.free(a, 30);
        f.free(c, 30);
        f.free(b, 30);
        assert_eq!(f.free, vec![(0, 100)]);
        assert_eq!(f.alloc(100), Some(0));
    }

    #[test]
    fn reuses_holes_first_fit() {
        let mut f = FreeList::new(100);
        let a = f.alloc(10).unwrap();
        let _b = f.alloc(10).unwrap();
        f.free(a, 10);
        assert_eq!(f.alloc(5), Some(0));
        assert_eq!(f.alloc(5), Some(5));
        assert_eq!(f.alloc(5), Some(20));
        assert_eq!(f.alloc(0), None);
    }

    #[test]
    fn a_request_longer_than_every_hole_fails_until_room_is_freed() {
        let mut f = FreeList::new(100);
        let a = f.alloc(40).unwrap();
        let b = f.alloc(40).unwrap();
        assert_eq!(f.alloc(30), None);
        assert_eq!(f.largest, 20);
        f.free(a, 40);
        assert_eq!(f.alloc(50), None);
        assert_eq!(f.alloc(30), Some(0));
        f.free(b, 40);
        assert_eq!(f.alloc(60), Some(30));
        assert_eq!(f.used(), 90);
        assert_eq!(f.free_total(), 10);
    }

    #[test]
    fn growing_adds_room_at_the_end() {
        let mut f = FreeList::new(10);
        assert_eq!(f.alloc(8), Some(0));
        assert_eq!(f.alloc(4), None);
        f.grow(20);
        assert_eq!(f.capacity(), 20);
        assert_eq!(f.alloc(12), Some(8));
        assert_eq!(f.used(), 20);
        f.grow(5);
        assert_eq!(f.capacity(), 20);
        f.free(0, 8);
        f.free(8, 12);
        assert_eq!(f.free, vec![(0, 20)]);
        assert_eq!(FreeList::new(0).alloc(1), None);
    }

    fn drained(dirty: &mut Dirty, gap: u32) -> Vec<(u32, u32)> {
        let mut out = Vec::new();
        dirty.drain(gap, |range| out.push((range.start, range.end)));
        out
    }

    #[test]
    fn dirty_ranges_come_out_sorted_and_joined() {
        let mut dirty = Dirty::default();
        for at in [9, 3, 4, 5, 4, 30] {
            dirty.mark(at, 1);
        }
        assert_eq!(drained(&mut dirty, 0), [(3, 6), (9, 10), (30, 31)]);
        assert!(dirty.is_empty());
        assert!(drained(&mut dirty, 0).is_empty());
        dirty.mark(9, 1);
        dirty.mark(3, 3);
        dirty.mark(7, 0);
        assert_eq!(drained(&mut dirty, 3), [(3, 10)]);
        dirty.mark(5, 2);
        dirty.mark_all(4);
        assert_eq!(drained(&mut dirty, 0), [(0, 4)]);
    }
}
