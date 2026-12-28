//! Whole rows of the entity sheet that textures of many sizes take turns in. The rows are split into tiles
//! of 32 x 32 pixels, and a texture takes the rectangle of tiles it covers. When all are taken, textures
//! that are not in use go, the one unused for the longest time first, and then those of what is farther
//! away than the new one. The rows never get more.

use mako_assets::Image;
use mako_render::v774::{CELL_SIZE, SHEET_SIZE, cell_origin};
use rustc_hash::FxHashMap;

use super::sheet::COLUMNS;

/// Added to the rank of whatever is no mob (trims, paintings, ...): a server can send any number of
/// pictures, and none of them may take the body of a mob.
pub const DECORATION: u32 = 1 << 31;

/// Cells of the sheet for the pool.
pub const POOL_CELLS: u16 = POOL_ROWS * COLUMNS;
/// All textures of the mobs together fill five of these; the rest is for the gaps between them.
const POOL_ROWS: u16 = 7;
const TILE: u32 = 32;
/// Tiles along the sheet: as many as a row of the grid has bits.
const ACROSS: u32 = SHEET_SIZE / TILE;
const _: () = assert!(ACROSS == u64::BITS);
/// The largest side of a texture that gets a place.
const LARGEST: u32 = 256;
/// Every eighth tile and so on: where a texture may start that is up to 1, 2, 4 or 8 tiles wide.
const STARTS: [u64; 4] = [
    u64::MAX,
    0x5555_5555_5555_5555,
    0x1111_1111_1111_1111,
    0x0101_0101_0101_0101,
];

#[derive(Debug, Clone, Copy, PartialEq)]
struct Block {
    at: [u32; 2],
    size: [u32; 2],
}

impl Block {
    fn row(&self) -> u64 {
        (u64::MAX >> (ACROSS - self.size[0])) << self.at[0]
    }
}

#[derive(Debug, Clone, Copy)]
struct Held {
    block: Block,
    size: [u32; 2],
    used: u64,
    /// How near its nearest user is in that frame: 0 is the nearest.
    rank: u32,
}

/// A texture on the sheet: the cell it starts in, where in that cell, and its size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    pub slot: u16,
    pub shift: [u32; 2],
    pub size: [u32; 2],
}

pub struct SheetPool {
    first: u16,
    rows: Vec<u64>,
    held: FxHashMap<Box<str>, Held>,
    frame: u64,
}

impl SheetPool {
    /// A pool of `cells` cells from `first` on, which starts a row of the sheet.
    pub fn new(first: u16, cells: u16) -> Self {
        let rows = u32::from(cells / COLUMNS) * CELL_SIZE / TILE;
        Self {
            first,
            rows: vec![0; rows as usize],
            held: FxHashMap::default(),
            frame: 0,
        }
    }

    /// A new frame, in which nothing is in use yet. All that it shows has to be touched before anything
    /// new is inserted, or it may lose its place.
    pub fn begin(&mut self) {
        self.frame += 1;
    }

    pub fn get(&self, key: &str) -> Option<Place> {
        let held = self.held.get(key)?;
        let [x, y] = held.block.at.map(|tile| tile * TILE);
        Some(Place {
            slot: self.first + (y / CELL_SIZE) as u16 * COLUMNS + (x / CELL_SIZE) as u16,
            shift: [x % CELL_SIZE, y % CELL_SIZE],
            size: held.size,
        })
    }

    /// Marks a texture as in use; false when it has no place.
    pub fn touch(&mut self, key: &str, rank: u32) -> bool {
        let Some(held) = self.held.get_mut(key) else {
            return false;
        };
        held.rank = if held.used == self.frame {
            held.rank.min(rank)
        } else {
            rank
        };
        held.used = self.frame;
        true
    }

    /// Gives a texture of `size` a place that is in use in this frame, and says at which pixel of the
    /// sheet it starts. `None` when nearer ones leave no room for it.
    pub fn insert(&mut self, key: &str, size: [u32; 2], rank: u32) -> Option<[u32; 2]> {
        if size.iter().any(|&side| side == 0 || side > LARGEST) {
            return None;
        }
        self.remove(key);
        let tiles = size.map(|side| side.div_ceil(TILE));
        let block = loop {
            if let Some(block) = self.free(tiles) {
                break block;
            }
            let gone = self
                .held
                .iter()
                .filter(|(_, held)| held.used < self.frame || held.rank > rank);
            let (last, _) =
                gone.min_by_key(|(key, held)| (held.used, u32::MAX - held.rank, *key))?;
            let last = last.clone();
            self.remove(&last);
        };
        self.mark(block, true);
        let used = self.frame;
        let held = Held {
            block,
            size,
            used,
            rank,
        };
        self.held.insert(key.into(), held);
        let [x, y] = cell_origin(self.first);
        Some([x + block.at[0] * TILE, y + block.at[1] * TILE])
    }

    pub fn remove(&mut self, key: &str) {
        if let Some(held) = self.held.remove(key) {
            self.mark(held.block, false);
        }
    }

    /// The first free rectangle. It starts at a multiple of its size, and large ones are looked for from
    /// the other end, so that small textures leave whole blocks free for them.
    fn free(&self, size: [u32; 2]) -> Option<Block> {
        let [across, down] = size.map(|side| side.next_power_of_two().min(8));
        let starts = STARTS[across.trailing_zeros() as usize];
        let steps = self.rows.len() / down as usize;
        for step in 0..steps {
            let large = across.max(down) > 2;
            let step = if large { steps - 1 - step } else { step };
            let y = step * down as usize;
            let rows = &self.rows[y..y + size[1] as usize];
            let mut free = !rows.iter().fold(0, |taken, row| taken | row);
            for _ in 1..size[0] {
                free &= free >> 1;
            }
            free &= starts;
            if free != 0 {
                let at = [free.trailing_zeros(), y as u32];
                return Some(Block { at, size });
            }
        }
        None
    }

    fn mark(&mut self, block: Block, taken: bool) {
        let [y, down] = [block.at[1], block.size[1]].map(|v| v as usize);
        for row in &mut self.rows[y..y + down] {
            if taken {
                *row |= block.row();
            } else {
                *row &= !block.row();
            }
        }
    }
}

/// Where a texture goes on the sheet, in pixels.
pub type Upload = ([u32; 2], Image);

#[cfg(test)]
mod tests {
    use super::*;

    fn key(n: usize) -> String {
        n.to_string()
    }

    #[test]
    fn places_never_overlap_and_lie_in_their_cells() {
        let mut pool = SheetPool::new(2 * COLUMNS, 2 * COLUMNS);
        pool.begin();
        let sizes = [
            [64, 32],
            [64, 64],
            [128, 64],
            [48, 48],
            [192, 192],
            [16, 16],
        ];
        let mut placed: Vec<([u32; 2], [u32; 2])> = Vec::new();
        for n in 0..400 {
            let size = sizes[n % sizes.len()];
            let Some(at) = pool.insert(&key(n), size, 0) else {
                continue;
            };
            let place = pool.get(&key(n)).unwrap();
            let [x, y] = cell_origin(place.slot);
            assert_eq!([x + place.shift[0], y + place.shift[1]], at);
            assert!(at[0] + size[0] <= SHEET_SIZE && at[1] >= 2 * CELL_SIZE);
            assert!(at[1] + size[1] <= 4 * CELL_SIZE);
            for (other, far) in &placed {
                let apart =
                    (0..2).any(|i| at[i] + size[i] <= other[i] || other[i] + far[i] <= at[i]);
                assert!(apart, "{at:?} {size:?}, {other:?} {far:?}");
            }
            placed.push((at, size));
        }
        assert!(placed.len() > 100);
    }

    #[test]
    fn what_is_in_use_stays_and_the_oldest_goes() {
        let mut pool = SheetPool::new(0, COLUMNS);
        for n in 0..64 {
            pool.begin();
            assert!(pool.insert(&key(n), [64, 64], 0).is_some());
        }
        pool.begin();
        for n in 1..64 {
            assert!(pool.touch(&key(n), 0));
        }
        assert!(pool.insert(&key(64), [64, 64], 0).is_some());
        assert!(pool.get(&key(0)).is_none());
        // All 64 places are in use now, and stay with who has them.
        assert!(pool.insert(&key(65), [32, 32], 0).is_none());
        assert!((1..65).all(|n| pool.get(&key(n)).is_some()));
        // Two frames later the one touched last is the last to go.
        pool.begin();
        pool.touch(&key(30), 0);
        pool.begin();
        for n in 100..163 {
            assert!(pool.insert(&key(n), [64, 64], 0).is_some());
        }
        assert!(pool.get(&key(30)).is_some());
    }

    #[test]
    fn a_near_one_takes_the_place_of_the_farthest() {
        let mut pool = SheetPool::new(0, COLUMNS);
        pool.begin();
        for n in 0..64 {
            assert!(pool.insert(&key(n), [64, 64], n as u32 + 10).is_some());
        }
        assert!(pool.insert(&key(100), [64, 64], 80).is_none());
        assert!(pool.insert(&key(101), [64, 64], 5).is_some());
        assert!(pool.get(&key(63)).is_none());
        assert!((0..63).all(|n| pool.get(&key(n)).is_some()));
        // One that several use counts for the nearest of them.
        pool.begin();
        for n in (0..63).filter(|&n| n != 7) {
            pool.touch(&key(n), 20);
        }
        pool.touch(&key(101), 90);
        pool.touch(&key(101), 1);
        pool.touch(&key(7), 91);
        pool.touch(&key(7), 30);
        assert!(pool.insert(&key(102), [64, 64], 25).is_some());
        assert!(pool.get(&key(7)).is_none() && pool.get(&key(101)).is_some());
    }

    /// Pictures of a server, larger and nearer than every mob, in every frame new ones.
    #[test]
    fn no_picture_takes_the_body_of_a_mob() {
        let mut pool = SheetPool::new(0, POOL_CELLS);
        let mob = |n: usize| format!("mob {n}");
        for frame in 0..50 {
            pool.begin();
            // Mobs and pictures of the last frame are still in view.
            for n in 0..200 {
                pool.touch(&mob(n), 5000 + n as u32);
                pool.touch(&key(n + frame * 7), DECORATION + n as u32);
            }
            for n in 0..200 {
                pool.insert(&key(n + frame * 7 + 7), [256, 256], DECORATION);
                if !pool.touch(&mob(n), 5000 + n as u32) {
                    assert!(pool.insert(&mob(n), [64, 64], 5000 + n as u32).is_some());
                }
            }
            assert!(
                (0..200).all(|n| pool.get(&mob(n)).is_some()),
                "frame {frame}"
            );
        }
    }

    #[test]
    fn a_size_that_no_texture_should_have_gets_no_place() {
        let mut pool = SheetPool::new(0, 4 * COLUMNS);
        pool.begin();
        assert_eq!(pool.insert("empty", [0, 64], 0), None);
        assert_eq!(pool.insert("huge", [512, 64], 0), None);
        assert!(!pool.touch("huge", 0));
    }
}
