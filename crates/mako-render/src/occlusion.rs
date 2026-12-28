use std::cmp::Ordering;
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use std::time::{Duration, Instant};

use glam::Vec3;
use mako_world::SectionPos;

const ROWS: usize = 256;

#[derive(Default, Clone, Copy)]
pub struct CoordHasher(u64);

impl Hasher for CoordHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0.rotate_left(5) ^ u64::from(b)).wrapping_mul(0x517C_C1B7_2722_0A95);
        }
    }

    fn write_i32(&mut self, v: i32) {
        self.0 = (self.0.rotate_left(5) ^ u64::from(v as u32)).wrapping_mul(0x517C_C1B7_2722_0A95);
    }
}

pub type CoordBuild = BuildHasherDefault<CoordHasher>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Connectivity([u8; 6]);

impl Connectivity {
    pub const OPEN: Self = Self([0x3E, 0x3D, 0x3B, 0x37, 0x2F, 0x1F]);
    pub const CLOSED: Self = Self([0; 6]);

    pub fn connects(self, a: usize, b: usize) -> bool {
        self.0[a] >> b & 1 != 0
    }

    pub fn is_open(self) -> bool {
        self == Self::OPEN
    }

    pub fn is_closed(self) -> bool {
        self == Self::CLOSED
    }

    /// One bit per pair of faces that do not connect, in the order of [`plane`].
    fn closed_pairs(self) -> u16 {
        let open = (0..5).fold(0u16, |out, a| {
            out | (u16::from(self.0[a]) >> (a + 1)) << plane(a, a + 1)
        });
        !open & ((1 << PAIRS) - 1)
    }

    fn link(&mut self, faces: u8) {
        for (a, slot) in self.0.iter_mut().enumerate() {
            if faces >> a & 1 != 0 {
                *slot |= faces & !(1 << a);
            }
        }
    }

    pub fn from_open_rows(rows: &[u16; ROWS], stack: &mut Vec<u16>) -> Self {
        let mut open = *rows;
        let mut seeds = [0u16; ROWS];
        let mut conn = Self::CLOSED;
        for first in 0..ROWS {
            while open[first] != 0 {
                seeds[first] = open[first] & open[first].wrapping_neg();
                stack.clear();
                stack.push(first as u16);
                let mut faces = 0u8;
                while let Some(row) = stack.pop() {
                    let row = usize::from(row);
                    let reached = fill_runs(open[row], std::mem::take(&mut seeds[row]));
                    open[row] &= !reached;
                    if reached & 1 != 0 {
                        faces |= 1 << WEST;
                    }
                    if reached >> 15 != 0 {
                        faces |= 1 << EAST;
                    }
                    let mut visit = |next: usize| {
                        let enter = reached & open[next];
                        if enter != 0 {
                            if seeds[next] == 0 {
                                stack.push(next as u16);
                            }
                            seeds[next] |= enter;
                        }
                    };
                    let (y, z) = (row >> 4, row & 15);
                    if z == 0 {
                        faces |= 1 << NORTH;
                    } else {
                        visit(row - 1);
                    }
                    if z == 15 {
                        faces |= 1 << SOUTH;
                    } else {
                        visit(row + 1);
                    }
                    if y == 0 {
                        faces |= 1 << DOWN;
                    } else {
                        visit(row - 16);
                    }
                    if y == 15 {
                        faces |= 1 << UP;
                    } else {
                        visit(row + 16);
                    }
                }
                conn.link(faces);
                if conn.is_open() {
                    return conn;
                }
            }
        }
        conn
    }
}

/// The runs of `open` that hold at least one bit of `seeds`, which lie in `open`.
fn fill_runs(open: u16, seeds: u16) -> u16 {
    let (mut up, mut down) = (seeds, seeds);
    let (mut pass_up, mut pass_down) = (open, open);
    for shift in [1, 2, 4, 8] {
        up |= pass_up & (up << shift);
        pass_up &= pass_up << shift;
        down |= pass_down & (down >> shift);
        pass_down &= pass_down >> shift;
    }
    up | down
}

const UP: usize = 0;
const DOWN: usize = 1;
const NORTH: usize = 2;
const SOUTH: usize = 3;
const EAST: usize = 4;
const WEST: usize = 5;
const PAIRS: usize = 15;

/// Where the bits for "faces `a` and `b` connect" are kept, for two different faces.
const fn plane(a: usize, b: usize) -> usize {
    let (low, high) = if a < b { (a, b) } else { (b, a) };
    low * (11 - low) / 2 + high - low - 1
}

/// The bits of word `word` at `bit` and above.
fn bits_from(bit: usize, word: usize) -> u64 {
    match (bit / 64).cmp(&word) {
        Ordering::Less => u64::MAX,
        Ordering::Equal => u64::MAX << (bit % 64),
        Ordering::Greater => 0,
    }
}

/// Floods outwards from the start section in one pass. Paths never turn back towards the start,
/// so a section is entered only from its neighbours on the start's side, and rows taken in order
/// of their distance need one visit each. A row along x is a set of bits: steps along y and z are
/// ANDs with the connectivity planes, and a run along x is the carry of an addition.
#[derive(Default)]
struct Sweep {
    planes: Vec<u64>,
    words: usize,
    start: [usize; 3],
    /// Per z, the exits of the level done last towards the next one.
    up: Vec<u64>,
    down: Vec<u64>,
    /// The exits of the row done last towards the next one.
    north: Vec<u64>,
    south: Vec<u64>,
    y_in: Vec<u64>,
    z_in: Vec<u64>,
    east_in: Vec<u64>,
    west_in: Vec<u64>,
}

impl Sweep {
    fn reset(&mut self, dims: [usize; 3], words: usize, start: [usize; 3]) {
        self.words = words;
        self.start = start;
        self.planes.clear();
        self.planes
            .resize(dims[1] * dims[2] * PAIRS * words, u64::MAX);
        for level in [&mut self.up, &mut self.down] {
            level.resize(dims[2] * words, 0);
        }
        for row in [
            &mut self.north,
            &mut self.south,
            &mut self.y_in,
            &mut self.z_in,
            &mut self.east_in,
            &mut self.west_in,
        ] {
            row.resize(words, 0);
        }
    }

    fn close(&mut self, row: usize, x: usize, conn: Connectivity) {
        let base = row * PAIRS * self.words + x / 64;
        let keep = !(1u64 << (x % 64));
        let mut closed = conn.closed_pairs();
        while closed != 0 {
            let pair = closed.trailing_zeros() as usize;
            self.planes[base + pair * self.words] &= keep;
            closed &= closed - 1;
        }
    }

    fn run(&mut self, seen: &mut [u64], dims: [usize; 3]) {
        let y = self.start[1];
        self.level(seen, y, dims[2], None);
        for y in y + 1..dims[1] {
            self.level(seen, y, dims[2], Some(DOWN));
        }
        for y in (0..y).rev() {
            self.level(seen, y, dims[2], Some(UP));
        }
    }

    fn level(&mut self, seen: &mut [u64], y: usize, rows: usize, from_y: Option<usize>) {
        let z = self.start[2];
        self.row(seen, y * rows + z, z, from_y, None);
        for z in z + 1..rows {
            self.row(seen, y * rows + z, z, from_y, Some(NORTH));
        }
        for z in (0..z).rev() {
            self.row(seen, y * rows + z, z, from_y, Some(SOUTH));
        }
    }

    /// `from_y` and `from_z` are the faces through which this row is entered, `None` on the
    /// start's own level or row.
    fn row(
        &mut self,
        seen: &mut [u64],
        row: usize,
        z: usize,
        from_y: Option<usize>,
        from_z: Option<usize>,
    ) {
        let words = self.words;
        let column = z * words;
        for w in 0..words {
            self.y_in[w] = match from_y {
                None => 0,
                Some(DOWN) => self.up[column + w],
                Some(_) => self.down[column + w],
            };
            self.z_in[w] = match from_z {
                None => 0,
                Some(NORTH) => self.south[w],
                Some(_) => self.north[w],
            };
        }
        let x = self.start[0];
        let holds_start = from_y.is_none() && from_z.is_none();
        let start = |w: usize| {
            if holds_start && w == x / 64 {
                1u64 << (x % 64)
            } else {
                0
            }
        };
        let planes = &self.planes[row * PAIRS * words..(row + 1) * PAIRS * words];
        let open = |from: usize, to: usize, w: usize| planes[plane(from, to) * words + w];
        let across = |to: usize, w: usize| {
            let mut out = start(w);
            if let Some(from) = from_y {
                out |= self.y_in[w] & open(from, to, w);
            }
            if let Some(from) = from_z {
                out |= self.z_in[w] & open(from, to, w);
            }
            out
        };
        let mut carry = 0u64;
        for (w, east_in) in self.east_in.iter_mut().enumerate().take(words) {
            let enter = across(EAST, w) & bits_from(x, w);
            let pass = open(WEST, EAST, w) & bits_from(x + 1, w);
            let either = enter | pass;
            let (sum, over) = either.overflowing_add(enter);
            let (sum, more) = sum.overflowing_add(carry);
            *east_in = sum ^ either ^ enter;
            carry = u64::from(over | more);
        }
        let mut carry = 0u64;
        for w in (0..words).rev() {
            let mut pass = open(EAST, WEST, w) & !bits_from(x, w);
            let mut leave = (across(WEST, w) & !bits_from(x + 1, w)) | (pass & (carry << 63));
            for shift in [1, 2, 4, 8, 16, 32] {
                leave |= pass & (leave >> shift);
                pass &= pass >> shift;
            }
            self.west_in[w] = (leave >> 1) | (carry << 63);
            carry = leave & 1;
        }
        let exits = |to: usize, w: usize| {
            across(to, w)
                | (self.east_in[w] & open(WEST, to, w))
                | (self.west_in[w] & open(EAST, to, w))
        };
        for w in 0..words {
            seen[row * words + w] =
                start(w) | self.y_in[w] | self.z_in[w] | self.east_in[w] | self.west_in[w];
            if from_y != Some(UP) {
                self.up[column + w] = exits(UP, w);
            }
            if from_y != Some(DOWN) {
                self.down[column + w] = exits(DOWN, w);
            }
            if from_z != Some(NORTH) {
                self.north[w] = exits(NORTH, w);
            }
            if from_z != Some(SOUTH) {
                self.south[w] = exits(SOUTH, w);
            }
        }
    }
}

const REACH_RADIUS: i32 = 40;

pub fn section_of(eye: Vec3) -> SectionPos {
    SectionPos {
        x: (eye.x / 16.0).floor() as i32,
        y: (eye.y / 16.0).floor() as i32,
        z: (eye.z / 16.0).floor() as i32,
    }
}

#[derive(Default)]
pub struct Occlusion {
    graph: HashMap<SectionPos, Connectivity, CoordBuild>,
    bounds: Option<([i32; 3], [i32; 3])>,
    version: u64,
    cache: Reach,
    sweep: Sweep,
    refresh: Duration,
    flooded_at: Option<Instant>,
    recomputes: u32,
    far: i32,
}

#[derive(Default)]
pub struct Reach {
    origin: [i32; 3],
    dims: [usize; 3],
    /// One bit per section, in rows along x of `words` words.
    seen: Vec<u64>,
    words: usize,
    start: Option<SectionPos>,
    version: u64,
}

impl Reach {
    fn cell(&self, p: SectionPos) -> Option<(usize, usize)> {
        let rel = [
            p.x - self.origin[0],
            p.y - self.origin[1],
            p.z - self.origin[2],
        ];
        if rel
            .iter()
            .zip(self.dims)
            .any(|(&r, d)| r < 0 || r as usize >= d)
        {
            return None;
        }
        Some((
            rel[1] as usize * self.dims[2] + rel[2] as usize,
            rel[0] as usize,
        ))
    }

    fn reached(&self, (row, x): (usize, usize)) -> bool {
        self.seen[row * self.words + x / 64] >> (x % 64) & 1 != 0
    }

    pub fn cells(&self) -> usize {
        self.dims.iter().product()
    }

    pub fn contains(&self, p: SectionPos) -> bool {
        self.cell(p).is_some_and(|cell| self.reached(cell))
    }
}

impl Occlusion {
    /// `true` when that is new.
    pub fn record(&mut self, pos: SectionPos, conn: Connectivity) -> bool {
        let before = self.bounds;
        let (lo, hi) = self
            .bounds
            .get_or_insert(([pos.x, 0, pos.z], [pos.x, 15, pos.z]));
        for (i, v) in [pos.x, pos.y, pos.z].into_iter().enumerate() {
            lo[i] = lo[i].min(v);
            hi[i] = hi[i].max(v);
        }
        let grown = before != self.bounds;
        let changed = if conn.is_open() {
            self.graph.remove(&pos).is_some()
        } else {
            self.graph.insert(pos, conn) != Some(conn)
        };
        if grown || changed {
            self.version += 1;
        }
        grown || changed
    }

    pub fn forget(&mut self, pos: SectionPos) {
        if self.graph.remove(&pos).is_some() {
            self.version += 1;
        }
    }

    pub fn clear(&mut self) {
        self.graph = HashMap::default();
        self.sweep = Sweep::default();
        self.bounds = None;
        self.version += 1;
    }

    fn inside_bounds(&self, p: SectionPos) -> bool {
        self.bounds.is_some_and(|(lo, hi)| {
            let near =
                |v: i32, l: i32, h: i32| v >= l.saturating_sub(1) && v <= h.saturating_add(1);
            near(p.x, lo[0], hi[0]) && near(p.y, lo[1], hi[1]) && near(p.z, lo[2], hi[2])
        })
    }

    pub fn set_view_chunks(&mut self, chunks: Option<u32>) {
        let far = chunks.map_or(0, |c| {
            i32::try_from(c).unwrap_or(i32::MAX).saturating_add(1)
        });
        if far != self.far {
            self.far = far;
            self.version += 1;
        }
    }

    pub fn set_refresh(&mut self, refresh: Duration) {
        self.refresh = refresh;
    }

    pub fn is_stale(&self) -> bool {
        self.cache.version != self.version
    }

    pub fn known_hidden(&self, p: SectionPos) -> bool {
        self.cache.start.is_some()
            && self
                .cache
                .cell(p)
                .is_some_and(|cell| !self.cache.reached(cell))
    }

    pub fn recomputes(&self) -> u32 {
        self.recomputes
    }

    pub fn flood(&mut self, eye: Vec3) -> Option<&Reach> {
        let start = section_of(eye);
        if !self.inside_bounds(start) || self.graph.get(&start).is_some_and(|c| c.is_closed()) {
            return None;
        }
        let recent = self
            .flooded_at
            .is_some_and(|at| at.elapsed() < self.refresh);
        if self.cache.start == Some(start) && (self.cache.version == self.version || recent) {
            return Some(&self.cache);
        }
        self.recomputes += 1;
        self.flooded_at = Some(Instant::now());
        let (lo, hi) = self.bounds?;
        let around = [start.x, start.y, start.z];
        let radius = REACH_RADIUS.max(self.far);
        let mut origin = [0i32; 3];
        let mut dims = [0usize; 3];
        for a in 0..3 {
            let low = lo[a]
                .saturating_sub(1)
                .max(around[a].saturating_sub(radius));
            let high = hi[a]
                .saturating_add(1)
                .min(around[a].saturating_add(radius));
            origin[a] = low;
            dims[a] = (i64::from(high) - i64::from(low) + 1).max(0) as usize;
        }
        let reach = &mut self.cache;
        reach.origin = origin;
        reach.dims = dims;
        reach.words = dims[0].div_ceil(64);
        reach.seen.clear();
        reach.seen.resize(dims[1] * dims[2] * reach.words, 0);
        reach.start = Some(start);
        reach.version = self.version;
        let at = std::array::from_fn(|a| (around[a] - origin[a]) as usize);
        self.sweep.reset(dims, reach.words, at);
        for (&p, &conn) in &self.graph {
            if let Some((row, x)) = reach.cell(p) {
                self.sweep.close(row, x, conn);
            }
        }
        self.sweep.run(&mut reach.seen, dims);
        Some(&self.cache)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows_with(mut solid: impl FnMut(usize, usize, usize) -> bool) -> [u16; ROWS] {
        let mut rows = [0u16; ROWS];
        for y in 0..16 {
            for z in 0..16 {
                for x in 0..16 {
                    if !solid(x, y, z) {
                        rows[y * 16 + z] |= 1 << x;
                    }
                }
            }
        }
        rows
    }

    fn conn(solid: impl Fn(usize, usize, usize) -> bool) -> Connectivity {
        Connectivity::from_open_rows(&rows_with(solid), &mut Vec::new())
    }

    #[test]
    fn empty_section_is_open_and_solid_section_is_closed() {
        assert!(conn(|_, _, _| false).is_open());
        assert!(conn(|_, _, _| true).is_closed());
    }

    #[test]
    fn wall_separates_only_the_faces_behind_it() {
        let c = conn(|x, _, _| x == 8);
        assert!(!c.connects(4, 5));
        assert!(!c.connects(5, 4));
        assert!(c.connects(0, 4));
        assert!(c.connects(0, 5));
        assert!(c.connects(0, 1));
        assert!(c.connects(2, 3));
        assert!(c.connects(0, 2));
        assert!(c.connects(1, 5));
        assert!(c.connects(3, 5));
    }

    #[test]
    fn sealed_cavity_and_tunnel() {
        let c =
            conn(|x, y, z| !((5..9).contains(&x) && (5..9).contains(&y) && (5..9).contains(&z)));
        assert!(c.is_closed());
        let tunnel = conn(|_, y, z| !(y == 4 && z == 7));
        assert!(tunnel.connects(4, 5));
        assert!(!tunnel.connects(0, 1));
        assert!(!tunnel.connects(4, 0));
    }

    #[test]
    fn bend_connects_two_faces_only() {
        let c = conn(|x, y, z| !((y == 4 && z == 7 && x <= 7) || (x == 7 && y == 4 && z >= 7)));
        assert!(c.connects(5, 3));
        assert!(c.connects(3, 5));
        assert!(!c.connects(5, 4));
        assert!(!c.connects(5, 0));
    }

    #[test]
    fn runs_are_filled_from_any_cell_inside_them() {
        assert_eq!(
            fill_runs(0b0111_0110_1111_0001, 0b0010_0000_0100_0000),
            0b0111_0000_1111_0000
        );
        assert_eq!(fill_runs(u16::MAX, 1), u16::MAX);
        assert_eq!(fill_runs(u16::MAX, 1 << 15), u16::MAX);
        assert_eq!(fill_runs(0b1010, 0b0010), 0b0010);
        assert_eq!(fill_runs(u16::MAX, 0), 0);
    }

    fn connect_by_cells(rows: &[u16; ROWS]) -> Connectivity {
        let mut open = *rows;
        let mut conn = Connectivity::CLOSED;
        for cell in 0..4096usize {
            let mut stack = vec![[cell & 15, cell >> 8, cell >> 4 & 15]];
            let mut faces = 0u8;
            while let Some([x, y, z]) = stack.pop() {
                if open[y * 16 + z] >> x & 1 == 0 {
                    continue;
                }
                open[y * 16 + z] &= !(1 << x);
                for (at, low, high, axis) in [(x, 5, 4, 0), (y, 1, 0, 1), (z, 2, 3, 2)] {
                    let mut next = [x, y, z];
                    if at == 0 {
                        faces |= 1 << low;
                    } else {
                        next[axis] = at - 1;
                        stack.push(next);
                    }
                    if at == 15 {
                        faces |= 1 << high;
                    } else {
                        next[axis] = at + 1;
                        stack.push(next);
                    }
                }
            }
            conn.link(faces);
        }
        conn
    }

    #[test]
    fn rows_connect_the_same_faces_as_single_cells() {
        let mut state = 0x2545_F491_u32;
        for round in 0..200u32 {
            let solid = [30, 50, 65, 75, 85][round as usize % 5];
            let rows = rows_with(|_, _, _| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                state % 100 < solid
            });
            assert_eq!(
                Connectivity::from_open_rows(&rows, &mut Vec::new()),
                connect_by_cells(&rows),
                "round {round}"
            );
        }
    }

    fn pos(x: i32, y: i32, z: i32) -> SectionPos {
        SectionPos { x, y, z }
    }

    fn eye_in(p: SectionPos) -> Vec3 {
        Vec3::new(
            p.x as f32 * 16.0 + 8.0,
            p.y as f32 * 16.0 + 8.0,
            p.z as f32 * 16.0 + 8.0,
        )
    }

    fn corridor() -> Occlusion {
        let mut o = Occlusion::default();
        for x in -6..=6 {
            for z in -2..=2 {
                o.record(pos(x, 0, z), Connectivity::OPEN);
            }
        }
        o
    }

    #[test]
    fn solid_wall_hides_what_is_behind_it() {
        let mut o = corridor();
        for z in -2..=2 {
            o.record(pos(2, 0, z), Connectivity::CLOSED);
        }
        let seen = o.flood(eye_in(pos(0, 0, 0))).unwrap();
        assert!(seen.contains(pos(1, 0, 0)));
        assert!(seen.contains(pos(2, 0, 0)));
        assert!(!seen.contains(pos(3, 0, 0)));
        assert!(!seen.contains(pos(5, 0, 1)));
        assert!(seen.contains(pos(-5, 0, 0)));
    }

    #[test]
    fn flood_goes_around_a_wall_with_a_gap_but_never_backwards() {
        let mut o = corridor();
        for z in -2..=1 {
            o.record(pos(2, 0, z), Connectivity::CLOSED);
        }
        let seen = o.flood(eye_in(pos(0, 0, 0))).unwrap();
        assert!(seen.contains(pos(3, 0, 2)));
        assert!(!seen.contains(pos(3, 0, 0)));
        assert!(!seen.contains(pos(3, 0, 1)));
        assert!(!seen.contains(pos(3, 0, -2)));
    }

    #[test]
    fn tunnel_sections_only_pass_connected_faces() {
        let mut o = corridor();
        let mut straight = Connectivity::CLOSED;
        straight.link(1 << 5 | 1 << 4);
        for z in -2..=2 {
            o.record(pos(2, 0, z), straight);
        }
        let seen = o.flood(eye_in(pos(0, 0, 0))).unwrap();
        assert!(seen.contains(pos(2, 0, 0)));
        assert!(seen.contains(pos(3, 0, 0)));

        let mut vertical = Connectivity::CLOSED;
        vertical.link(1 << 0 | 1 << 1);
        o.record(pos(2, 0, 0), vertical);
        let seen = o.flood(eye_in(pos(0, 0, 0))).unwrap();
        assert!(seen.contains(pos(2, 0, 0)));
        assert!(!seen.contains(pos(3, 0, 0)));
        assert!(seen.contains(pos(3, 0, 1)));
    }

    fn reached_set(o: &mut Occlusion, from: SectionPos) -> Vec<SectionPos> {
        let reach = o.flood(eye_in(from)).unwrap();
        let mut out = Vec::new();
        for x in -8..=8 {
            for y in -1..=1 {
                for z in -4..=4 {
                    if reach.contains(pos(x, y, z)) {
                        out.push(pos(x, y, z));
                    }
                }
            }
        }
        out
    }

    #[test]
    fn same_camera_section_and_graph_reuse_the_result() {
        let mut o = corridor();
        let first = reached_set(&mut o, pos(0, 0, 0));
        assert_eq!(o.recomputes(), 1);
        let again = reached_set(&mut o, pos(0, 0, 0));
        assert_eq!(first, again);
        assert_eq!(o.recomputes(), 1);
        o.record(pos(3, 0, 0), Connectivity::OPEN);
        o.record(pos(4, 0, 0), Connectivity::OPEN);
        reached_set(&mut o, pos(0, 0, 0));
        assert_eq!(o.recomputes(), 1);
    }

    #[test]
    fn cache_is_invalidated_by_camera_section_graph_and_bounds_changes() {
        let mut o = corridor();
        reached_set(&mut o, pos(0, 0, 0));
        reached_set(&mut o, pos(1, 0, 0));
        assert_eq!(o.recomputes(), 2);

        o.record(pos(3, 0, 0), Connectivity::CLOSED);
        let blocked = reached_set(&mut o, pos(1, 0, 0));
        assert_eq!(o.recomputes(), 3);
        assert!(!blocked.contains(&pos(4, 0, 0)));

        o.forget(pos(3, 0, 0));
        let open = reached_set(&mut o, pos(1, 0, 0));
        assert_eq!(o.recomputes(), 4);
        assert!(open.contains(&pos(4, 0, 0)));

        o.record(pos(7, 0, 0), Connectivity::OPEN);
        reached_set(&mut o, pos(1, 0, 0));
        assert_eq!(o.recomputes(), 5);

        o.clear();
        o.record(pos(0, 0, 0), Connectivity::OPEN);
        let fresh = reached_set(&mut o, pos(0, 0, 0));
        assert_eq!(o.recomputes(), 6);
        assert!(fresh.contains(&pos(0, 0, 0)));
        assert!(!fresh.contains(&pos(5, 0, 0)));
    }

    fn walled() -> Occlusion {
        let mut o = corridor();
        for z in -2..=1 {
            o.record(pos(2, 0, z), Connectivity::CLOSED);
        }
        o
    }

    #[test]
    fn cached_result_equals_a_fresh_flood() {
        let mut cached = walled();
        for from in [
            pos(0, 0, 0),
            pos(-3, 0, 1),
            pos(0, 0, 0),
            pos(5, 0, -2),
            pos(0, 0, 0),
        ] {
            assert_eq!(
                reached_set(&mut cached, from),
                reached_set(&mut walled(), from)
            );
        }
    }

    /// Follows single paths, one face to the next.
    fn flood_by_paths(o: &Occlusion, start: SectionPos) -> Vec<SectionPos> {
        let step = [
            [0, 1, 0],
            [0, -1, 0],
            [0, 0, -1],
            [0, 0, 1],
            [1, 0, 0],
            [-1, 0, 0],
        ];
        let conn = |p: SectionPos| o.graph.get(&p).copied().unwrap_or(Connectivity::OPEN);
        let mut entered: HashMap<SectionPos, u8> = HashMap::from([(start, 0x3F)]);
        let mut queue: Vec<(SectionPos, Option<usize>)> = vec![(start, None)];
        while let Some((p, from)) = queue.pop() {
            for (face, step) in step.iter().enumerate() {
                let back = (p.x - start.x) * step[0] < 0
                    || (p.y - start.y) * step[1] < 0
                    || (p.z - start.z) * step[2] < 0;
                if back || from.is_some_and(|from| !conn(p).connects(from, face)) {
                    continue;
                }
                let q = pos(p.x + step[0], p.y + step[1], p.z + step[2]);
                let into = face ^ 1;
                let faces = entered.entry(q).or_insert(0);
                if o.cache.cell(q).is_some() && *faces >> into & 1 == 0 {
                    *faces |= 1 << into;
                    queue.push((q, Some(into)));
                }
            }
        }
        entered
            .into_iter()
            .filter(|(p, faces)| *faces != 0 && o.cache.cell(*p).is_some())
            .map(|(p, _)| p)
            .collect()
    }

    #[test]
    fn the_sweep_reaches_exactly_what_single_paths_reach() {
        let mut state = 0x9E37_79B9_u32;
        let mut random = |below: u32| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state % below
        };
        for round in 0..24 {
            let mut o = Occlusion::default();
            let wide = if round % 2 == 0 { 9 } else { 70 };
            o.set_view_chunks(Some(80));
            for x in -wide..=wide {
                for z in -5..=5 {
                    for y in 0..5 {
                        let conn = match random(4) {
                            0 => Connectivity::OPEN,
                            1 => Connectivity::CLOSED,
                            _ => {
                                let mut conn = Connectivity::CLOSED;
                                conn.link(random(64) as u8);
                                conn.link(random(64) as u8);
                                conn
                            }
                        };
                        o.record(pos(x, y, z), conn);
                    }
                }
            }
            let start = pos(
                random(2 * wide as u32 + 1) as i32 - wide,
                random(5) as i32,
                random(11) as i32 - 5,
            );
            o.record(start, Connectivity::OPEN);
            assert!(o.flood(eye_in(start)).is_some());
            let expected = flood_by_paths(&o, start);
            let missing = expected.iter().find(|p| !o.cache.contains(**p));
            assert_eq!(missing, None, "round {round} from {start:?}");
            let [dx, dy, dz] = o.cache.dims;
            let [ox, oy, oz] = o.cache.origin;
            let mut reached = 0;
            for y in 0..dy as i32 {
                for z in 0..dz as i32 {
                    for x in 0..dx as i32 {
                        reached += usize::from(o.cache.contains(pos(ox + x, oy + y, oz + z)));
                    }
                }
            }
            assert_eq!(reached, expected.len(), "round {round} from {start:?}");
        }
    }

    #[test]
    fn every_pair_of_faces_has_its_own_plane() {
        let mut used = [false; PAIRS];
        for a in 0..6 {
            for b in a + 1..6 {
                assert_eq!(plane(a, b), plane(b, a));
                assert!(!std::mem::replace(&mut used[plane(a, b)], true));
                let mut conn = Connectivity::CLOSED;
                conn.link(1 << a | 1 << b);
                assert_eq!(
                    conn.closed_pairs(),
                    ((1 << PAIRS) - 1) & !(1 << plane(a, b))
                );
            }
        }
        assert_eq!(used, [true; PAIRS]);
        assert_eq!(Connectivity::OPEN.closed_pairs(), 0);
    }

    const MAX_CELLS: usize = (2 * REACH_RADIUS as usize + 1).pow(3);

    #[test]
    fn far_apart_sections_give_a_small_box_and_the_neighbours_are_reached() {
        let mut o = Occlusion::default();
        o.record(pos(0, 0, 0), Connectivity::OPEN);
        o.record(pos(100_000, 0, 0), Connectivity::OPEN);
        let reach = o.flood(eye_in(pos(0, 0, 0))).unwrap();
        assert!(reach.cells() <= MAX_CELLS);
        assert!(reach.contains(pos(1, 0, 0)));
        assert!(reach.contains(pos(-1, 0, 1)));
        assert!(!reach.contains(pos(REACH_RADIUS + 1, 0, 0)));
    }

    #[test]
    fn a_far_camera_is_not_affected_by_an_old_area() {
        let mut old = corridor();
        for z in -2..=2 {
            old.record(pos(2, 0, z), Connectivity::CLOSED);
        }
        let shift = 50_000;
        for x in shift - 3..=shift + 3 {
            for z in -2..=2 {
                old.record(pos(x, 0, z), Connectivity::OPEN);
            }
        }
        old.record(pos(shift + 2, 0, 0), Connectivity::CLOSED);
        let mut fresh = Occlusion::default();
        for x in shift - 3..=shift + 3 {
            for z in -2..=2 {
                fresh.record(pos(x, 0, z), Connectivity::OPEN);
            }
        }
        fresh.record(pos(shift + 2, 0, 0), Connectivity::CLOSED);
        let from = pos(shift, 0, 0);
        let a = old.flood(eye_in(from)).unwrap();
        assert!(a.cells() <= MAX_CELLS);
        let mut seen_old = Vec::new();
        for x in shift - 3..=shift + 3 {
            for z in -2..=2 {
                seen_old.push(a.contains(pos(x, 0, z)));
            }
        }
        let b = fresh.flood(eye_in(from)).unwrap();
        let mut seen_fresh = Vec::new();
        for x in shift - 3..=shift + 3 {
            for z in -2..=2 {
                seen_fresh.push(b.contains(pos(x, 0, z)));
            }
        }
        assert_eq!(seen_old, seen_fresh);
        assert!(
            !old.flood(eye_in(from))
                .unwrap()
                .contains(pos(shift + 3, 0, 0))
        );
    }

    #[test]
    fn extreme_coordinates_neither_overflow_nor_allocate_much() {
        let mut o = Occlusion::default();
        o.record(pos(i32::MAX, 0, i32::MAX), Connectivity::OPEN);
        o.record(pos(i32::MIN, 0, i32::MIN), Connectivity::OPEN);
        o.record(pos(i32::MAX - 1, 0, i32::MAX), Connectivity::OPEN);
        let reach = o
            .flood(Vec3::new(
                i32::MAX as f32 * 16.0,
                8.0,
                i32::MAX as f32 * 16.0,
            ))
            .unwrap();
        assert!(reach.cells() <= MAX_CELLS);
        let reach = o
            .flood(Vec3::new(
                i32::MIN as f32 * 16.0,
                8.0,
                i32::MIN as f32 * 16.0,
            ))
            .unwrap();
        assert!(reach.cells() <= MAX_CELLS);
    }

    #[test]
    fn camera_inside_solid_or_outside_the_world_falls_back() {
        let mut o = corridor();
        o.record(pos(0, 0, 0), Connectivity::CLOSED);
        assert!(o.flood(eye_in(pos(0, 0, 0))).is_none());
        assert!(o.flood(eye_in(pos(1, 0, 0))).is_some());
        assert!(o.flood(Vec3::new(5000.0, 40.0, 0.0)).is_none());
        assert!(o.flood(Vec3::new(0.0, 3000.0, 0.0)).is_none());
        assert!(o.flood(Vec3::new(-7.0, 8.0, -20.0)).is_some());
        let mut empty = Occlusion::default();
        assert!(empty.flood(Vec3::ZERO).is_none());
    }

    #[test]
    #[ignore = "measurement, run with --release --ignored --nocapture"]
    fn flood_cost_at_render_distance_64() {
        let mut o = Occlusion::default();
        o.set_view_chunks(Some(64));
        let mut tunnel = Connectivity::CLOSED;
        tunnel.link(1 << 4 | 1 << 5 | 1 << 0);
        for x in -64..=64 {
            for z in -64..=64 {
                for y in 0..16 {
                    let conn = match y {
                        0..4 => Connectivity::CLOSED,
                        4..6 => tunnel,
                        _ => Connectivity::OPEN,
                    };
                    o.record(pos(x, y, z), conn);
                }
            }
        }
        let started = std::time::Instant::now();
        let rounds = 20;
        for i in 0..rounds {
            o.forget(pos(100, 0, 0));
            o.record(pos(100, 0, 0), Connectivity::CLOSED);
            assert!(o.flood(eye_in(pos(i % 2, 6, 0))).is_some());
        }
        println!(
            "flood over {} cells: {:.2} ms",
            o.cache.cells(),
            started.elapsed().as_secs_f64() * 1e3 / f64::from(rounds)
        );
    }

    #[test]
    fn a_refresh_interval_delays_graph_changes_but_not_camera_moves() {
        let mut o = corridor();
        o.set_refresh(Duration::from_secs(3600));
        reached_set(&mut o, pos(0, 0, 0));
        for z in -2..=2 {
            o.record(pos(2, 0, z), Connectivity::CLOSED);
        }
        let stale = reached_set(&mut o, pos(0, 0, 0));
        assert_eq!(o.recomputes(), 1);
        assert!(o.is_stale());
        assert!(stale.contains(&pos(3, 0, 0)));
        let moved = reached_set(&mut o, pos(1, 0, 0));
        assert_eq!(o.recomputes(), 2);
        assert!(!o.is_stale());
        assert!(!moved.contains(&pos(3, 0, 0)));
    }

    #[test]
    fn camera_far_from_any_player_uses_only_its_own_position() {
        let mut o = corridor();
        for z in -2..=2 {
            o.record(pos(2, 0, z), Connectivity::CLOSED);
        }
        let seen = o.flood(eye_in(pos(5, 0, 0))).unwrap();
        assert!(seen.contains(pos(3, 0, 0)));
        assert!(!seen.contains(pos(1, 0, 0)));
    }
}
