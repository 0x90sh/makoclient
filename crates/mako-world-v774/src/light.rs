//! Light after block changes. A vanilla server sends no light for a block placed or broken near
//! the player, so the client works it out, the way `mako_world::light` does for 1.8.9. On top of
//! that 1.21.11 has faces that stop light by their shape, and sky sections the server never sent.

use std::collections::VecDeque;
use std::ops::Range;
use std::sync::OnceLock;

use rustc_hash::FxHashMap;

use crate::light_section::repeat_layer;
use crate::section::SMALL_PALETTE;
use crate::{BlockState, LightSection, Section, World};

const MAX: u8 = 15;
/// The order of the face columns in `data/light.txt`; `dir ^ 1` is the opposite direction.
const DIRS: [[i32; 3]; 6] = [
    [0, -1, 0],
    [0, 1, 0],
    [0, 0, -1],
    [0, 0, 1],
    [-1, 0, 0],
    [1, 0, 0],
];
const DOWN: usize = 0;

/// What one block state does to light.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct LightProfile {
    pub emission: u8,
    pub dampening: u8,
    faces: [u8; 6],
}

pub struct LightTable {
    /// Which cells of a 16 by 16 face each shape covers, a row per entry.
    shapes: Vec<[u16; 16]>,
    profiles: Vec<LightProfile>,
    states: Vec<u8>,
}

impl LightProfile {
    /// Whether a side of the block can stop light by its shape.
    pub fn shaped(&self) -> bool {
        self.faces != [0; 6]
    }
}

impl LightTable {
    pub fn get() -> &'static Self {
        static TABLE: OnceLock<LightTable> = OnceLock::new();
        TABLE.get_or_init(|| Self::parse(include_str!("../data/light.txt")))
    }

    fn parse(text: &str) -> Self {
        let mut table = Self {
            shapes: Vec::new(),
            profiles: Vec::new(),
            states: Vec::new(),
        };
        for line in text.lines() {
            let mut fields = line.split_ascii_whitespace();
            let kind = fields.next();
            if kind == Some("S") {
                let hex = fields.next().unwrap_or("");
                let mut shape = [0; 16];
                for (i, row) in shape.iter_mut().enumerate() {
                    *row = hex
                        .get(i * 4..i * 4 + 4)
                        .and_then(|h| u16::from_str_radix(h, 16).ok())
                        .unwrap_or(0);
                }
                table.shapes.push(shape);
                continue;
            }
            let mut numbers = fields.filter_map(|f| f.parse::<usize>().ok());
            let mut next = || numbers.next().unwrap_or(0);
            match kind {
                Some("P") => table.profiles.push(LightProfile {
                    emission: next() as u8,
                    dampening: next() as u8,
                    faces: std::array::from_fn(|_| next() as u8),
                }),
                Some("R") => {
                    let count = next();
                    let profile = next() as u8;
                    table.states.extend(std::iter::repeat_n(profile, count));
                }
                _ => {}
            }
        }
        table
    }

    pub fn profile(&self, state: BlockState) -> LightProfile {
        self.states
            .get(state as usize)
            .and_then(|&index| self.profiles.get(usize::from(index)))
            .copied()
            .unwrap_or(LightProfile {
                emission: 0,
                dampening: MAX,
                faces: [0; 6],
            })
    }

    /// A table for blocks of another registry: how much light each state takes away. None of them
    /// shines or has a shape.
    pub fn plain(dampening: impl IntoIterator<Item = u8>) -> Self {
        let profile = |dampening| LightProfile {
            emission: 0,
            dampening,
            faces: [0; 6],
        };
        Self {
            shapes: Vec::new(),
            profiles: (0..=MAX).map(profile).collect(),
            states: dampening.into_iter().map(|d| d.min(MAX)).collect(),
        }
    }

    /// Whether a section can hold a lamp; looks at its palette only.
    fn may_shine(&self, section: &Section) -> bool {
        let shines = |state: &BlockState| self.profile(*state).emission > 0;
        match section {
            Section::Uniform(state) => shines(state),
            Section::Palette { palette, .. } => palette.iter().any(shines),
            Section::Direct(_) => true,
        }
    }

    /// From which cell up a place of a column is open to the sky, as in [`OpenSky`]. Above `top`,
    /// counted the same way, there is only air.
    pub fn open_sky(&self, sections: &[Section], x: usize, z: usize, top: usize) -> u16 {
        let mut above = self.profile(crate::AIR);
        for cell in (16..top).rev() {
            let Some(section) = sections.get(cell / 16 - 1) else {
                continue;
            };
            let here = self.profile(section.get(x, cell & 15, z));
            if here.dampening != 0 || self.sealed(above, here, DOWN) {
                return cell as u16 + 1;
            }
            above = here;
        }
        if self.sealed(above, self.profile(crate::AIR), DOWN) {
            return 16;
        }
        0
    }

    /// Whether this is a table for a registry of `count` block states.
    pub fn covers(&self, count: usize) -> bool {
        self.states.len() == count
    }

    /// Whether light stops between `from` and its neighbour `to` in `dir` (down, up, north, south,
    /// west, east) by the shape of the two.
    pub fn seals(&self, from: BlockState, to: BlockState, dir: usize) -> bool {
        self.sealed(self.profile(from), self.profile(to), dir)
    }

    /// Whether the two faces that meet between a cell and its neighbour in `dir` cover the whole
    /// side between them.
    fn sealed(&self, from: LightProfile, to: LightProfile, dir: usize) -> bool {
        let (a, b) = (from.faces[dir], to.faces[dir ^ 1]);
        if a == 0 && b == 0 {
            return false;
        }
        let empty = [0; 16];
        let a = self.shapes.get(usize::from(a)).unwrap_or(&empty);
        let b = self.shapes.get(usize::from(b)).unwrap_or(&empty);
        a.iter().zip(b).all(|(a, b)| a | b == u16::MAX)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Layer {
    Sky,
    Block,
}

const CELLS: usize = 16 * 16 * 16;
/// The level of a cell that holds no light: its column is not loaded, or it is below the light
/// sections.
const NONE: u8 = u8::MAX;

/// One light section while light is worked out in it.
struct Cached {
    /// Section coordinates, `y` counted from the lowest light section.
    key: [i32; 3],
    level: [u8; CELLS],
    first: [u8; CELLS],
}

struct Relight<'a> {
    world: &'a World,
    table: &'static LightTable,
    layer: Layer,
    /// The world's lowest light-holding height.
    bottom: i32,
    sections: Vec<Box<Cached>>,
    /// The blocks of each of `sections`, `None` where there is only air.
    blocks: Vec<Option<&'a Section>>,
    index: FxHashMap<[i32; 3], usize>,
    last: usize,
    queue: VecDeque<[i32; 3]>,
    removal: VecDeque<([i32; 3], u8)>,
}

fn offset(p: [i32; 3], d: [i32; 3]) -> [i32; 3] {
    [p[0] + d[0], p[1] + d[1], p[2] + d[2]]
}

/// The sections whose mesh reads the light of cell `i` of a section: a bit for each of the 27
/// round it, counted z first, then y, then x.
fn reached(i: usize) -> u32 {
    let axis = |v: usize| match v & 15 {
        0 => 0b011u32,
        15 => 0b110,
        _ => 0b010,
    };
    // Each bit of `outer` as a copy of the `width` bits of `inner`.
    let spread = |inner: u32, width: u32, outer: u32| {
        (0..3).fold(0, |bits, at| {
            bits | (((outer >> at) & 1) * inner) << (at * width)
        })
    };
    spread(spread(axis(i >> 4), 3, axis(i >> 8)), 9, axis(i))
}

fn local(p: [i32; 3]) -> usize {
    ((p[1] & 15) as usize) << 8 | ((p[2] & 15) as usize) << 4 | (p[0] & 15) as usize
}

impl<'a> Relight<'a> {
    fn new(world: &'a World, layer: Layer) -> Self {
        Self {
            world,
            table: LightTable::get(),
            layer,
            bottom: world.dimension.min_y - 16,
            sections: Vec::new(),
            blocks: Vec::new(),
            index: FxHashMap::default(),
            last: 0,
            queue: VecDeque::new(),
            removal: VecDeque::new(),
        }
    }

    /// The cached section holding `p`, read from the world on first use, and the cell in it.
    fn cell(&mut self, p: [i32; 3]) -> (usize, usize) {
        let key = [p[0] >> 4, (p[1] - self.bottom) >> 4, p[2] >> 4];
        if self.sections.get(self.last).is_none_or(|c| c.key != key) {
            self.last = match self.index.get(&key) {
                Some(&at) => at,
                None => {
                    self.sections.push(self.load(key));
                    self.blocks.push(self.blocks_of(key));
                    self.index.insert(key, self.sections.len() - 1);
                    self.sections.len() - 1
                }
            };
        }
        (self.last, local(p))
    }

    fn blocks_of(&self, key: [i32; 3]) -> Option<&'a Section> {
        // The lowest light section lies below the lowest one with blocks.
        let section = usize::try_from(key[1] - 1).ok()?;
        if section >= self.world.dimension.sections() {
            return None;
        }
        self.world.column(key[0], key[2])?.sections.get(section)
    }

    fn load(&self, key: [i32; 3]) -> Box<Cached> {
        let mut cached = Box::new(Cached {
            key,
            level: [NONE; CELLS],
            first: [NONE; CELLS],
        });
        let column = self.world.column(key[0], key[2]);
        if let (Some(column), Ok(section)) = (column, usize::try_from(key[1])) {
            let above = section >= self.world.dimension.light_sections();
            let (light, layer) = match self.layer {
                Layer::Sky if above => (None, None),
                Layer::Sky => {
                    let (light, layer) = self.world.sky_source(column, section);
                    (Some(light), layer)
                }
                Layer::Block => (column.block_light.get(section), None),
            };
            let open = if self.layer == Layer::Sky && self.world.has_sky_light {
                MAX
            } else {
                0
            };
            match light {
                Some(light) => {
                    light.levels(&mut cached.level);
                    if let Some(layer) = layer {
                        repeat_layer(&mut cached.level, layer);
                    }
                }
                None => cached.level.fill(open),
            }
            cached.first = cached.level;
        }
        cached
    }

    fn level(&mut self, p: [i32; 3]) -> Option<u8> {
        let (section, i) = self.cell(p);
        Some(self.sections[section].level[i]).filter(|&level| level != NONE)
    }

    /// Writes a level, false when the cell is outside what holds light.
    fn put(&mut self, p: [i32; 3], level: u8) -> bool {
        if self.world.dimension.light_section_index(p[1]).is_none() {
            return false;
        }
        let (section, i) = self.cell(p);
        let slot = &mut self.sections[section].level[i];
        if *slot == NONE {
            return false;
        }
        *slot = level;
        true
    }

    fn profile(&mut self, p: [i32; 3]) -> LightProfile {
        let (section, i) = self.cell(p);
        // Above and below the world there is only air.
        let state = self.blocks[section].map_or(crate::AIR, |blocks| blocks.at(i));
        self.table.profile(state)
    }

    fn run(&mut self, changed: &[[i32; 3]]) {
        for &p in changed {
            let Some(old) = self.level(p) else {
                continue;
            };
            if self.put(p, 0) {
                self.removal.push_back((p, old));
            }
        }
        self.unspread();
        for &p in changed {
            let emission = self.profile(p).emission;
            if self.layer == Layer::Block
                && self.level(p).is_some_and(|old| emission > old)
                && self.put(p, emission)
            {
                self.queue.push_back(p);
            }
        }
        self.spread();
    }

    fn unspread(&mut self) {
        while let Some((p, level)) = self.removal.pop_front() {
            for (dir, d) in DIRS.iter().enumerate() {
                let n = offset(p, *d);
                let Some(current) = self.level(n) else {
                    continue;
                };
                if current == 0 {
                    continue;
                }
                let derived = current < level
                    || (self.layer == Layer::Sky && dir == DOWN && level == MAX && current == MAX);
                if !derived || !self.put(n, 0) {
                    self.queue.push_back(n);
                    continue;
                }
                if self.layer == Layer::Block {
                    let emission = self.profile(n).emission;
                    if emission > 0 && self.put(n, emission) {
                        self.queue.push_back(n);
                    }
                }
                self.removal.push_back((n, current));
            }
        }
    }

    fn spread(&mut self) {
        while let Some(p) = self.queue.pop_front() {
            let Some(level) = self.level(p) else {
                continue;
            };
            if level < 2 {
                continue;
            }
            let from = self.profile(p);
            for (dir, d) in DIRS.iter().enumerate() {
                let n = offset(p, *d);
                let Some(current) = self.level(n) else {
                    continue;
                };
                // Only full sky light falling straight down arrives without losing a level.
                let falls = self.layer == Layer::Sky && dir == DOWN && level == MAX;
                if current >= level || (current + 1 == level && !falls) {
                    continue;
                }
                let to = self.profile(n);
                let free = falls && to.dampening == 0;
                let target = level.saturating_sub(if free { 0 } else { to.dampening.max(1) });
                if target <= current || self.table.sealed(from, to, dir) {
                    continue;
                }
                if self.put(n, target) {
                    self.queue.push_back(n);
                }
            }
        }
    }
}

/// Stores what came out different and lists the sections whose meshes read those cells.
fn store(world: &mut World, layer: Layer, sections: &[Box<Cached>], dirty: &mut Vec<[i32; 3]>) {
    let bottom = world.dimension.min_y - 16;
    let count = world.dimension.light_sections();
    if layer == Layer::Sky {
        // Before any level changes: write down every unsent section that reads a bottom layer
        // about to change.
        for cached in sections {
            let [x, y, z] = cached.key;
            let Ok(section) = usize::try_from(y) else {
                continue;
            };
            if (1..count).contains(&section) && cached.level[..256] != cached.first[..256] {
                world.materialise_sky((x, z), section - 1);
            }
        }
    }
    for cached in sections.iter().filter(|c| c.level != c.first) {
        let [sx, sy, sz] = cached.key;
        let Some(column) = world.columns.get_mut(&(sx, sz)) else {
            continue;
        };
        let lights = match layer {
            Layer::Sky => &mut column.sky_light,
            Layer::Block => &mut column.block_light,
        };
        let Some(light) = usize::try_from(sy).ok().and_then(|y| lights.get_mut(y)) else {
            continue;
        };
        *light = LightSection::from_levels(&cached.level);
        let mut near = 0u32;
        for (i, (level, first)) in cached.level.iter().zip(&cached.first).enumerate() {
            if level != first {
                near |= reached(i);
            }
        }
        for bit in (0..27i32).filter(|&bit| (near >> bit) & 1 == 1) {
            dirty.push([
                sx + bit / 9 - 1,
                (bottom >> 4) + sy + bit / 3 % 3 - 1,
                sz + bit % 3 - 1,
            ]);
        }
    }
}

/// A chunk and its eight neighbours, on each side.
const AREA: usize = 48;
const AREA_LAYER: usize = AREA * AREA;

/// For each place of a column (x first, then z) from which cell up it is open to the sky, counted
/// from the bottom of the lowest light section.
pub type OpenSky = [u16; 256];

/// What gives light to [`ChunkLighter`].
#[derive(Clone, Copy)]
pub enum Lamps<'a> {
    Blocks,
    /// The sky over the nine columns: its light falls down a place without loss until something
    /// stops it, and goes on from there like that of any lamp.
    Sky(&'a [&'a OpenSky; 9]),
}

/// The fewest steps from a row of cells across [`AREA`] to the middle chunk.
fn steps_to_middle(at: usize) -> u8 {
    (16usize.saturating_sub(at)).max(at.saturating_sub(31)) as u8
}

/// Works out the light of whole sections from the blocks alone, for a server: [`Relight`] only
/// follows changes in a world that is lit already. Keeps its memory from one time to the next.
#[derive(Default)]
pub struct ChunkLighter {
    /// The level of each cell of the nine columns, x first, then z, then y from the lowest section
    /// that matters up.
    levels: Vec<u8>,
    /// The cells whose light is still to spread, by its level.
    waiting: [Vec<u32>; MAX as usize + 1],
    /// Which layers of `levels` are asked for.
    wanted: Range<usize>,
}

impl ChunkLighter {
    /// Gives `lit` the number and the levels of every light section of the middle column that is
    /// in `wanted` and not dark, lowest first. The nine columns come x first, then z; light from
    /// farther away does not reach the middle one.
    pub fn light(
        &mut self,
        table: &LightTable,
        columns: &[&[Section]; 9],
        lamps: Lamps,
        wanted: Range<usize>,
        mut lit: impl FnMut(usize, &[u8; CELLS]),
    ) {
        for waiting in &mut self.waiting {
            waiting.clear();
        }
        let sections = columns[4].len() + 2;
        let wanted = wanted.start..wanted.end.min(sections);
        if wanted.is_empty() {
            return;
        }
        // Light from farther up or down is gone before it is there.
        let low = wanted.start.saturating_sub(1);
        let count = (wanted.end + 1).min(sections) - low;
        self.wanted = (wanted.start - low) * 16..(wanted.end - low) * 16;
        match lamps {
            Lamps::Blocks => {
                // The lowest light section has no blocks.
                let blocks = |column: usize| {
                    let sections = columns[column].iter().enumerate();
                    sections
                        .skip(low.saturating_sub(1))
                        .take_while(move |(i, _)| i + 1 < low + count)
                };
                if !(0..9).any(|column| blocks(column).any(|(_, s)| table.may_shine(s))) {
                    return;
                }
                self.levels.clear();
                self.levels.resize(count * 16 * AREA_LAYER, 0);
                for column in 0..9 {
                    let corner = column / 3 * 16 * AREA + column % 3 * 16;
                    for (i, section) in blocks(column) {
                        self.place_lamps(table, section, (i + 1 - low) * 16 * AREA_LAYER + corner);
                    }
                }
            }
            Lamps::Sky(open) => self.open_sky(open, low * 16, count * 16),
        }
        self.spread(table, columns, low);
        let mut levels = [0; CELLS];
        for section in wanted {
            for (row, out) in levels.as_chunks_mut::<16>().0.iter_mut().enumerate() {
                let (y, z) = ((section - low) * 16 + row / 16, 16 + row % 16);
                out.copy_from_slice(&self.levels[y * AREA_LAYER + z * AREA + 16..][..16]);
            }
            if levels != [0; CELLS] {
                lit(section, &levels);
            }
        }
    }

    /// Lights every cell that is open to the sky. Only those beside or above one that is not can
    /// give light on.
    fn open_sky(&mut self, open: &[&OpenSky; 9], bottom: usize, height: usize) {
        let mut from = [0u16; AREA_LAYER];
        for (i, from) in from.iter_mut().enumerate() {
            let (x, z) = (i % AREA, i / AREA);
            let cell = usize::from(open[z / 16 * 3 + x / 16][(z & 15) << 4 | (x & 15)]);
            *from = cell.saturating_sub(bottom).min(height) as u16;
        }
        self.levels.clear();
        for y in 0..height as u16 {
            let layer = from.iter().map(|&from| if y >= from { MAX } else { 0 });
            self.levels.extend(layer);
        }
        for z in 0..AREA {
            for x in 0..AREA {
                let at = z * AREA + x;
                let beside = [
                    (x > 0).then(|| at - 1),
                    (x + 1 < AREA).then_some(at + 1),
                    z.checked_sub(1).map(|_| at - AREA),
                    (z + 1 < AREA).then_some(at + AREA),
                ];
                let highest = beside.into_iter().flatten().map(|at| from[at]).max();
                let first = usize::from(from[at]);
                let end = usize::from(highest.unwrap_or(0)).max(first + 1).min(height);
                for y in first..end {
                    self.raise(y * AREA_LAYER + at, MAX);
                }
            }
        }
    }

    fn place_lamps(&mut self, table: &LightTable, blocks: &Section, first: usize) {
        let emission = |state: BlockState| table.profile(state).emission.min(MAX);
        match blocks {
            Section::Uniform(state) => {
                let level = emission(*state);
                if level > 0 {
                    (0..CELLS).for_each(|i| self.place(first, i, level));
                }
            }
            Section::Palette { palette, cells } => {
                let mut levels = [0; SMALL_PALETTE];
                for (level, state) in levels.iter_mut().zip(palette) {
                    *level = emission(*state);
                }
                if levels == [0; SMALL_PALETTE] {
                    return;
                }
                let mut indices = [0; CELLS];
                cells.unpack(&mut indices);
                for (i, index) in indices.into_iter().enumerate() {
                    self.place(first, i, levels[usize::from(index)]);
                }
            }
            Section::Direct(states) => {
                for (i, state) in states.iter().enumerate() {
                    self.place(first, i, emission(*state));
                }
            }
        }
    }

    /// Lights cell `i` of the section whose first cell is `first`.
    fn place(&mut self, first: usize, i: usize, level: u8) {
        if level > 0 {
            self.raise(
                first + (i >> 8) * AREA_LAYER + (i >> 4 & 15) * AREA + (i & 15),
                level,
            );
        }
    }

    /// Lights a cell, unless its light is gone before the sections that are asked for. So no light
    /// comes to the edge of the nine columns.
    fn raise(&mut self, cell: usize, level: u8) {
        let (x, z, y) = (cell % AREA, cell / AREA % AREA, cell / AREA_LAYER);
        let Range { start, end } = self.wanted;
        let up = start.saturating_sub(y).max((y + 1).saturating_sub(end)) as u8;
        if level > steps_to_middle(x) + steps_to_middle(z) + up {
            self.levels[cell] = level;
            self.waiting[usize::from(level)].push(cell as u32);
        }
    }

    fn spread(&mut self, table: &LightTable, columns: &[&[Section]; 9], low: usize) {
        let profile = |cell: usize| {
            let (x, z, y) = (cell % AREA, cell / AREA % AREA, cell / AREA_LAYER);
            let section = (low + y / 16)
                .checked_sub(1)
                .and_then(|section| columns[z / 16 * 3 + x / 16].get(section));
            // Above and below the world there is only air.
            table.profile(section.map_or(crate::AIR, |section| {
                section.at((y & 15) << 8 | (z & 15) << 4 | (x & 15))
            }))
        };
        // Brightest first: what a cell gets is then never raised again after it has spread.
        for level in (2..=MAX).rev() {
            while let Some(cell) = self.waiting[usize::from(level)].pop() {
                let cell = cell as usize;
                if self.levels[cell] != level {
                    continue;
                }
                let from = profile(cell);
                let next = [
                    cell.checked_sub(AREA_LAYER),
                    Some(cell + AREA_LAYER),
                    Some(cell - AREA),
                    Some(cell + AREA),
                    Some(cell - 1),
                    Some(cell + 1),
                ];
                for (dir, next) in next.into_iter().enumerate() {
                    let Some(next) = next else {
                        continue;
                    };
                    let Some(&current) = self.levels.get(next) else {
                        continue;
                    };
                    if current + 1 >= level {
                        continue;
                    }
                    let to = profile(next);
                    let target = level.saturating_sub(to.dampening.max(1));
                    if target > current && !table.sealed(from, to, dir) {
                        self.raise(next, target);
                    }
                }
            }
        }
    }
}

/// Whether light can come out different when block `old` becomes `new`.
pub(crate) fn matters(old: BlockState, new: BlockState) -> bool {
    let table = LightTable::get();
    old != new && table.profile(old) != table.profile(new)
}

impl World {
    /// Keeps the block changes that matter to light for `relight`. Off until a client asks.
    pub fn track_light_changes(&mut self) {
        // Read here, while loading, instead of at the first block that is broken or placed.
        LightTable::get();
        self.light_tracking = true;
    }

    /// Works out sky and block light round every block changed since the last call, and adds the
    /// sections whose light came out different (block coordinates divided by 16) to `dirty`.
    pub fn relight(&mut self, dirty: &mut Vec<[i32; 3]>) {
        if self.light_changes.is_empty() {
            return;
        }
        let changed = std::mem::take(&mut self.light_changes);
        let layers: &[Layer] = if self.has_sky_light {
            &[Layer::Block, Layer::Sky]
        } else {
            &[Layer::Block]
        };
        let start = dirty.len();
        for &layer in layers {
            let mut relight = Relight::new(self, layer);
            relight.run(&changed);
            let sections = relight.sections;
            store(self, layer, &sections, dirty);
        }
        dirty[start..].sort_unstable();
        let mut end = start;
        for i in start..dirty.len() {
            if end == start || dirty[i] != dirty[end - 1] {
                dirty[end] = dirty[i];
                end += 1;
            }
        }
        dirty.truncate(end);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_at_a_side_reach_the_sections_beyond_it() {
        let sections = |x: usize, y: usize, z: usize| {
            let bits = reached((y << 8) | (z << 4) | x);
            (0..27i32)
                .filter(|&bit| (bits >> bit) & 1 == 1)
                .map(|bit| [bit / 9 - 1, bit / 3 % 3 - 1, bit % 3 - 1])
                .collect::<Vec<_>>()
        };
        assert_eq!(sections(7, 1, 14), [[0, 0, 0]]);
        assert_eq!(sections(0, 7, 7), [[-1, 0, 0], [0, 0, 0]]);
        assert_eq!(sections(7, 15, 7), [[0, 0, 0], [0, 1, 0]]);
        assert_eq!(sections(7, 7, 0), [[0, 0, -1], [0, 0, 0]]);
        assert_eq!(sections(15, 0, 15).len(), 8);
        assert!(sections(15, 0, 15).contains(&[1, -1, 1]));
    }

    /// Blocks of every kind strewn over nine chunks, with one section of nothing but a lamp: lit as
    /// a whole and lit lamp by lamp, as the client does it, the middle one comes out the same.
    #[test]
    fn whole_chunks_get_the_light_that_changes_bring() {
        let table = LightTable::get();
        let dimension = crate::Dimension::from_min_y_height(0, 32).unwrap();
        let mut seed = 1u32;
        let mut random = |below: usize| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as usize % below
        };
        let bright = (0..table.states.len() as BlockState)
            .find(|&state| table.profile(state).emission == MAX)
            .unwrap();
        let mut world = World::new(dimension);
        let mut lamps = Vec::new();
        let mut columns: Vec<Vec<Section>> = Vec::new();
        for (x, z) in (0..9).map(|at| (at % 3, at / 3)) {
            let mut sections = Vec::new();
            let mut dark = Vec::new();
            for y in 0..2 {
                let mut states = [crate::AIR; CELLS];
                for state in &mut states {
                    if random(5) < 2 {
                        *state = random(table.states.len()) as BlockState;
                    }
                }
                if (x, y, z) == (0, 1, 1) {
                    states.fill(bright);
                }
                sections.push(Section::from_states(&states));
                for (i, state) in states.iter_mut().enumerate() {
                    if table.profile(*state).emission > 0 {
                        let i = i as i32;
                        let at = [x * 16 + (i & 15), y * 16 + (i >> 8), z * 16 + (i >> 4 & 15)];
                        lamps.push((at, std::mem::replace(state, crate::AIR)));
                    }
                }
                dark.push(Section::from_states(&states));
            }
            columns.push(sections);
            world.insert_column(
                x,
                z,
                crate::Column {
                    sections: dark,
                    biomes: Vec::new(),
                    sky_light: vec![LightSection::Uniform(0); 4],
                    block_light: vec![LightSection::Uniform(0); 4],
                    block_entities: FxHashMap::default(),
                },
            );
        }
        world.track_light_changes();
        for ([x, y, z], state) in lamps {
            assert!(world.set_block(x, y, z, state));
        }
        world.relight(&mut Vec::new());

        let columns: [&[Section]; 9] = std::array::from_fn(|at| columns[at].as_slice());
        let mut lighter = ChunkLighter::default();
        for _ in 0..2 {
            let mut lit = vec![[0; CELLS]; dimension.light_sections()];
            lighter.light(table, &columns, Lamps::Blocks, 0..4, |section, levels| {
                lit[section] = *levels;
            });
            let open = columns
                .map(|column| std::array::from_fn(|i| table.open_sky(column, i & 15, i >> 4, 48)));
            let open: [&OpenSky; 9] = std::array::from_fn(|at| &open[at]);
            for lamps in [Lamps::Blocks, Lamps::Sky(&open)] {
                let mut whole = [[0; CELLS]; 4];
                lighter.light(table, &columns, lamps, 0..4, |section, levels| {
                    whole[section] = *levels;
                });
                for (section, whole) in whole.iter().enumerate() {
                    let mut alone = [0; CELLS];
                    lighter.light(
                        table,
                        &columns,
                        lamps,
                        section..section + 1,
                        |at, levels| {
                            assert_eq!(at, section);
                            alone = *levels;
                        },
                    );
                    assert!(alone == *whole, "section {section} alone");
                }
            }
            for (section, levels) in lit.iter().enumerate() {
                assert!(levels.iter().any(|&level| level > 0), "{section} is dark");
                for (i, &level) in levels.iter().enumerate() {
                    let (x, y, z) = (i & 15, i >> 8, i >> 4 & 15);
                    let (x, y, z) = (16 + x as i32, (section * 16 + y) as i32 - 16, 16 + z as i32);
                    assert_eq!(world.block_light(x, y, z), Some(level), "{x} {y} {z}");
                }
            }
        }
    }
}
