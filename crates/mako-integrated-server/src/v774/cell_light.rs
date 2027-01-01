//! The light of single cells, for the rules of the server: what plants need, where monsters appear.
//! Worked out for a section of 16 blocks each way when somebody asks, and kept until a block
//! changes that can matter to it.

use std::collections::hash_map::Entry;

use mako_protocol::v774::chunk::SECTION_BLOCKS;
use mako_world_v774::light::{ChunkLighter, Lamps, LightTable, OpenSky};
use mako_world_v774::{AIR, BlockState, Dimension, LightSection, Section};
use rustc_hash::FxHashMap;

pub(super) type Chunk = (i32, i32);
pub(super) type Land = FxHashMap<Chunk, Vec<Section>>;

const FULL: u8 = 15;
/// Light is gone after this many steps.
const REACH: usize = 14;

enum Table {
    Game(&'static LightTable),
    /// For blocks that are not the game's own.
    Plain(LightTable),
}

impl Table {
    fn get(&self) -> &LightTable {
        match self {
            Self::Game(table) => table,
            Self::Plain(table) => table,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Layer {
    Sky,
    Block,
}

/// For each place of a column, counted in cells from the bottom of the lowest light section.
struct Heights {
    open: OpenSky,
    /// The cell above the highest block that is not air, 0 when there is none.
    top: [u16; 256],
}

/// The light sections of a column, `None` where nobody asked since the last change.
struct Lit {
    sky: Box<[Option<LightSection>]>,
    block: Box<[Option<LightSection>]>,
}

impl Lit {
    fn layer(&self, layer: Layer) -> &[Option<LightSection>] {
        match layer {
            Layer::Sky => &self.sky,
            Layer::Block => &self.block,
        }
    }

    fn layer_mut(&mut self, layer: Layer) -> &mut [Option<LightSection>] {
        match layer {
            Layer::Sky => &mut self.sky,
            Layer::Block => &mut self.block,
        }
    }
}

pub(super) struct CellLight {
    table: Table,
    lighter: ChunkLighter,
    heights: FxHashMap<Chunk, Box<Heights>>,
    /// Only columns whose eight neighbours are loaded too.
    lit: FxHashMap<Chunk, Lit>,
}

/// A cell: its chunk, its place in the column, and its height counted as in [`Heights`].
#[derive(Clone, Copy)]
struct Cell {
    chunk: Chunk,
    place: usize,
    y: i32,
}

impl Cell {
    fn new(dimension: Dimension, [x, y, z]: [i32; 3]) -> Self {
        Self {
            chunk: (x >> 4, z >> 4),
            place: ((z & 15) << 4 | (x & 15)) as usize,
            y: y.saturating_sub(dimension.min_y).saturating_add(16),
        }
    }

    fn of(self, section: &LightSection) -> u8 {
        section.get(self.place & 15, self.y as usize & 15, self.place >> 4)
    }
}

pub(super) fn around((x, z): Chunk) -> [Chunk; 9] {
    std::array::from_fn(|i| (x + i as i32 % 3 - 1, z + i as i32 / 3 - 1))
}

fn has_all(land: &Land, chunk: Chunk) -> bool {
    around(chunk).iter().all(|chunk| land.contains_key(chunk))
}

fn columns(land: &Land, chunk: Chunk) -> [&[Section]; 9] {
    around(chunk).map(|chunk| land.get(&chunk).map_or(&[][..], Vec::as_slice))
}

fn highest(sections: &[Section], place: usize, below: usize) -> u16 {
    for cell in (16..below).rev() {
        let Some(section) = sections.get(cell / 16 - 1) else {
            continue;
        };
        if section.get(place & 15, cell & 15, place >> 4) != AIR {
            return cell as u16 + 1;
        }
    }
    0
}

impl Heights {
    fn new(table: &LightTable, sections: &[Section]) -> Box<Self> {
        let empty = |section: &Section| matches!(section, Section::Uniform(AIR));
        let filled = sections.iter().rposition(|section| !empty(section));
        let end = filled.map_or(0, |last| (last + 2) * 16);
        let top: [u16; 256] = std::array::from_fn(|place| highest(sections, place, end));
        // A block stops light at the cell below it too, if that is where its shape closes.
        let open = std::array::from_fn(|place| {
            table.open_sky(sections, place & 15, place >> 4, usize::from(top[place]))
        });
        Box::new(Self { open, top })
    }
}

impl CellLight {
    /// For blocks whose sky light goes by these numbers, the game's own or others.
    pub(super) fn new(dampening: &[u8]) -> Self {
        let game = LightTable::get();
        Self {
            table: if game.covers(dampening.len()) {
                Table::Game(game)
            } else {
                Table::Plain(LightTable::plain(dampening.iter().copied()))
            },
            lighter: ChunkLighter::default(),
            heights: FxHashMap::default(),
            lit: FxHashMap::default(),
        }
    }

    pub(super) fn sky(&mut self, land: &Land, dimension: Dimension, at: [i32; 3]) -> Option<u8> {
        let cell = Cell::new(dimension, at);
        self.lit(land, dimension, cell.chunk)?;
        let heights = self.heights(land, cell.chunk)?;
        if cell.y >= i32::from(heights.open[cell.place]) {
            return Some(FULL);
        }
        if cell.y < 0 {
            return Some(0);
        }
        self.level(land, dimension, cell, Layer::Sky)
    }

    pub(super) fn block(&mut self, land: &Land, dimension: Dimension, at: [i32; 3]) -> Option<u8> {
        let cell = Cell::new(dimension, at);
        if cell.y < 0 || cell.y >= dimension.light_sections() as i32 * 16 {
            return self.lit(land, dimension, cell.chunk).map(|_| 0);
        }
        self.level(land, dimension, cell, Layer::Block)
    }

    pub(super) fn knows_lamps(&self) -> bool {
        matches!(self.table, Table::Game(_))
    }

    /// Gives `lit` the number and the levels of every light section of a chunk that lamps light,
    /// lowest first, and keeps them. All nine chunks have to be there.
    pub(super) fn lamps_of(
        &mut self,
        land: &Land,
        dimension: Dimension,
        chunk: Chunk,
        mut lit: impl FnMut(usize, &[u8; SECTION_BLOCKS]),
    ) {
        self.lit(land, dimension, chunk);
        let Some(kept) = self.lit.get_mut(&chunk) else {
            return;
        };
        kept.block.fill(Some(LightSection::Uniform(0)));
        let columns = columns(land, chunk);
        let sections = 0..dimension.light_sections();
        let table = self.table.get();
        self.lighter.light(
            table,
            &columns,
            Lamps::Blocks,
            sections,
            |section, levels| {
                if let Some(kept) = kept.block.get_mut(section) {
                    *kept = Some(LightSection::from_levels(levels));
                }
                lit(section, levels);
            },
        );
    }

    /// The highest block of a column that is not air; just below the world where there is none.
    pub(super) fn highest_block(
        &mut self,
        land: &Land,
        dimension: Dimension,
        [x, z]: [i32; 2],
    ) -> Option<i32> {
        let cell = Cell::new(dimension, [x, dimension.min_y, z]);
        let top = self.heights(land, cell.chunk)?.top[cell.place];
        Some(dimension.min_y - 1 + i32::from(top).saturating_sub(16).max(0))
    }

    fn heights(&mut self, land: &Land, chunk: Chunk) -> Option<&Heights> {
        Some(match self.heights.entry(chunk) {
            Entry::Occupied(known) => known.into_mut(),
            Entry::Vacant(free) => free.insert(Heights::new(self.table.get(), land.get(&chunk)?)),
        })
    }

    /// `None` when the chunk or one beside it is not loaded.
    fn lit(&mut self, land: &Land, dimension: Dimension, chunk: Chunk) -> Option<&mut Lit> {
        let free = match self.lit.entry(chunk) {
            Entry::Occupied(known) => return Some(known.into_mut()),
            Entry::Vacant(free) => free,
        };
        if !has_all(land, chunk) {
            return None;
        }
        let unknown = || vec![None; dimension.light_sections()].into_boxed_slice();
        let (sky, block) = (unknown(), unknown());
        Some(free.insert(Lit { sky, block }))
    }

    fn level(&mut self, land: &Land, dimension: Dimension, cell: Cell, layer: Layer) -> Option<u8> {
        let section = cell.y as usize / 16;
        let lit = self.lit(land, dimension, cell.chunk)?;
        if let Some(known) = lit.layer_mut(layer).get(section)? {
            return Some(cell.of(known));
        }
        let found = self.work_out(land, cell.chunk, section, layer);
        let level = cell.of(&found);
        let lit = self.lit.get_mut(&cell.chunk)?;
        *lit.layer_mut(layer).get_mut(section)? = Some(found);
        Some(level)
    }

    fn work_out(
        &mut self,
        land: &Land,
        chunk: Chunk,
        section: usize,
        layer: Layer,
    ) -> LightSection {
        let (around, columns) = (around(chunk), columns(land, chunk));
        let mut found = LightSection::Uniform(0);
        let lit = |_, levels: &[u8; SECTION_BLOCKS]| found = LightSection::from_levels(levels);
        let wanted = section..section + 1;
        if layer == Layer::Block {
            let table = self.table.get();
            self.lighter
                .light(table, &columns, Lamps::Blocks, wanted, lit);
            return found;
        }
        for chunk in around {
            self.heights(land, chunk);
        }
        const ALL_OPEN: &OpenSky = &[0; 256];
        let open = around.map(|chunk| self.heights.get(&chunk).map_or(ALL_OPEN, |h| &h.open));
        let lowest = open.iter().flat_map(|open| open.iter()).min();
        if lowest.is_some_and(|&lowest| usize::from(lowest) >= (section + 1) * 16 + REACH) {
            return LightSection::Uniform(0);
        }
        let table = self.table.get();
        self.lighter
            .light(table, &columns, Lamps::Sky(&open), wanted, lit);
        found
    }

    /// Forgets what the block at `at` can have changed, which was `before` and is `after` now.
    pub(super) fn changed(
        &mut self,
        land: &Land,
        dimension: Dimension,
        at: [i32; 3],
        before: BlockState,
        after: BlockState,
    ) {
        if before == after || self.heights.is_empty() && self.lit.is_empty() {
            return;
        }
        let cell = Cell::new(dimension, at);
        let Some(sections) = land.get(&cell.chunk) else {
            return;
        };
        let table = self.table.get();
        let (old, new) = (table.profile(before), table.profile(after));
        let y = cell.y as usize;
        let mut span = (y, y);
        let mut moved = false;
        if let Some(heights) = self.heights.get_mut(&cell.chunk) {
            let top = &mut heights.top[cell.place];
            if after != AIR {
                *top = (*top).max(y as u16 + 1);
            } else if usize::from(*top) == y + 1 {
                *top = highest(sections, cell.place, y);
            }
            let open = &mut heights.open[cell.place];
            if old != new && y + 1 >= usize::from(*open) {
                let was = usize::from(*open);
                let end = usize::from(*top).max(y + 1);
                *open = table.open_sky(sections, cell.place & 15, cell.place >> 4, end);
                let now = usize::from(*open);
                moved = was != now;
                if moved {
                    span = (y.min(was).min(now), y.max(was).max(now));
                }
            }
        }
        if old == new || self.lit.is_empty() {
            return;
        }
        let lamp = old.emission > 0 || new.emission > 0;
        if lamp || !self.is_dark_around(dimension, at, Layer::Block) {
            self.forget(cell, (y, y), Layer::Block);
        }
        if moved || !self.is_dark_around(dimension, at, Layer::Sky) {
            self.forget(cell, span, Layer::Sky);
        }
    }

    /// Whether no light can come into the cell or through it, whatever block it holds.
    fn is_dark_around(&self, dimension: Dimension, [x, y, z]: [i32; 3], layer: Layer) -> bool {
        let beside = [
            [x - 1, y, z],
            [x + 1, y, z],
            [x, y - 1, z],
            [x, y + 1, z],
            [x, y, z - 1],
            [x, y, z + 1],
        ];
        beside.into_iter().all(|at| {
            let cell = Cell::new(dimension, at);
            let lit = self.lit.get(&cell.chunk);
            let section = lit.and_then(|lit| lit.layer(layer).get(cell.y as usize / 16));
            matches!(section, Some(Some(section)) if cell.of(section) <= 1)
        })
    }

    /// Forgets every section that light can reach from one of the cells of `span` at this place.
    fn forget(&mut self, cell: Cell, span: (usize, usize), layer: Layer) {
        let steps = |away: i32, at: usize| match away {
            -1 => at + 1,
            0 => 0,
            _ => 16 - at,
        };
        for chunk in around(cell.chunk) {
            let (dx, dz) = (chunk.0 - cell.chunk.0, chunk.1 - cell.chunk.1);
            let beside = steps(dx, cell.place & 15) + steps(dz, cell.place >> 4);
            let Some(left) = REACH.checked_sub(beside) else {
                continue;
            };
            let Some(lit) = self.lit.get_mut(&chunk) else {
                continue;
            };
            let sections = lit.layer_mut(layer);
            let low = span.0.saturating_sub(left) / 16;
            let high = ((span.1 + left) / 16 + 1).min(sections.len());
            if let Some(sections) = sections.get_mut(low..high) {
                sections.fill(None);
            }
        }
    }

    #[cfg(test)]
    pub(super) fn known_sections(&self) -> usize {
        let layers = self.lit.values().flat_map(|lit| [&lit.sky, &lit.block]);
        layers.flat_map(|layer| layer.iter().flatten()).count()
    }

    /// A column was put in the place of another.
    pub(super) fn replaced(&mut self, chunk: Chunk) {
        self.heights.remove(&chunk);
        for chunk in around(chunk) {
            self.lit.remove(&chunk);
        }
    }

    /// Lets go of what was worked out for land that is not there any more.
    pub(super) fn keep_only(&mut self, land: &Land) {
        self.heights.retain(|chunk, _| land.contains_key(chunk));
        self.lit.retain(|&chunk, _| has_all(land, chunk));
    }
}

#[cfg(test)]
mod tests {
    use super::super::items::Rng;
    use super::super::world::{FlatBlocks, ServerWorld};
    use super::*;

    const STONE: BlockState = 1;
    const HEIGHT: i32 = 64;

    fn game() -> &'static LightTable {
        LightTable::get()
    }

    fn states() -> usize {
        (0..).find(|&count| game().covers(count)).unwrap()
    }

    fn lamp() -> BlockState {
        (0..states() as BlockState)
            .find(|&state| game().profile(state).emission == FULL)
            .unwrap()
    }

    /// Flat land of the game's own blocks, the ground up to y 3, with these chunks loaded.
    fn world(chunks: impl IntoIterator<Item = Chunk>) -> ServerWorld {
        let dimension = Dimension::from_min_y_height(0, HEIGHT as u32).unwrap();
        let mut world = ServerWorld::flat(dimension, FlatBlocks::default());
        world.set_light_opacity(vec![0; states()].into());
        load(&mut world, chunks);
        world
    }

    fn load(world: &mut ServerWorld, chunks: impl IntoIterator<Item = Chunk>) {
        for (x, z) in chunks {
            world.block(x * 16, 0, z * 16);
        }
    }

    fn square(reach: i32) -> Vec<Chunk> {
        (-reach..=reach)
            .flat_map(|x| (-reach..=reach).map(move |z| (x, z)))
            .collect()
    }

    fn answer(world: &mut ServerWorld, [x, y, z]: [i32; 3]) -> [Option<i32>; 4] {
        [
            world.sky_light(x, y, z).map(i32::from),
            world.block_light(x, y, z).map(i32::from),
            world.light(x, y, z, 6).map(i32::from),
            world.highest_block(x, z),
        ]
    }

    /// One world is asked all the time, loses land and gets it back. The other one is made afresh
    /// with the same blocks, in another order, and asked for the first time.
    #[test]
    fn answers_do_not_depend_on_what_was_asked_loaded_and_changed_before() {
        let mut rng = Rng::new(5);
        let mut below = move |end: i32| (rng.unit() * f64::from(end)) as i32;
        let mut old = world(square(2));
        let mut blocks: FxHashMap<[i32; 3], BlockState> = FxHashMap::default();
        let [mut lit, mut beside] = [0; 2];
        for round in 0..12 {
            for _ in 0..40 {
                // Single blocks and plates, so that there are roofs, holes in them and floors.
                let wide = [1, 1, 3, 9][below(4) as usize];
                let corner = [below(40) - 12, below(HEIGHT), below(40) - 12];
                let state = match below(6) {
                    0 | 1 => AIR,
                    2 => lamp(),
                    3 => STONE,
                    _ => below(states() as i32) as BlockState,
                };
                for (x, z) in (0..wide).flat_map(|x| (0..wide).map(move |z| (x, z))) {
                    let at = [corner[0] + x, corner[1], corner[2] + z];
                    assert!(old.set_block(at[0], at[1], at[2], state));
                    blocks.insert(at, state);
                }
                for _ in 0..20 {
                    let at = [below(48) - 16, below(HEIGHT + 32) - 16, below(48) - 16];
                    answer(&mut old, at);
                }
            }
            if round % 3 == 2 {
                old.evict_far(&[(100, 100)], 1);
                answer(&mut old, [0, 10, 0]);
                load(&mut old, square(2));
            }
            let mut chunks = square(2);
            chunks.rotate_left(below(25) as usize);
            let mut fresh = world(chunks);
            for (&[x, y, z], &state) in &blocks {
                assert!(fresh.set_block(x, y, z, state));
            }
            for _ in 0..4000 {
                let at = [below(48) - 16, below(HEIGHT + 32) - 16, below(48) - 16];
                let found = answer(&mut old, at);
                assert_eq!(found, answer(&mut fresh, at), "round {round}, {at:?}");
                lit += usize::from(found[1] > Some(0));
                beside += usize::from((1..15).contains(&found[0].unwrap()));
                let air = |y: &i32| fresh.block(at[0], *y, at[2]) == Some(AIR);
                let highest = (0..HEIGHT).rev().find(|y| !air(y));
                assert_eq!(found[3], Some(highest.unwrap_or(-1)), "{at:?}");
            }
        }
        assert!(
            lit > 5000 && beside > 2000,
            "{lit} by lamps, {beside} by the sky"
        );
    }

    #[test]
    fn there_is_no_answer_without_the_chunks_around_and_none_is_made() {
        let mut world = world(square(1));
        assert_eq!(
            answer(&mut world, [8, 4, 8]),
            [Some(15), Some(0), Some(9), Some(3)]
        );
        assert_eq!(answer(&mut world, [8, 3, 8])[0], Some(0));
        // Above and below the world, as far as light is kept and farther.
        assert_eq!(answer(&mut world, [8, 400, 8])[..2], [Some(15), Some(0)]);
        assert_eq!(answer(&mut world, [8, -400, 8])[..2], [Some(0), Some(0)]);
        for y in [-400, 4, 400] {
            assert_eq!(answer(&mut world, [16, y, 8])[..3], [None; 3]);
        }
        assert_eq!(world.highest_block(16, 8), Some(3));
        assert_eq!(world.highest_block(32, 8), None);
        assert_eq!(world.loaded_chunks(), 9);
        load(&mut world, [(2, -1), (2, 0), (2, 1)]);
        assert_eq!(answer(&mut world, [16, 4, 8])[0], Some(15));
    }

    #[test]
    fn light_is_kept_through_changes_that_do_not_matter_to_it() {
        let mut world = world(square(2));
        let ask = |world: &mut ServerWorld| {
            for x in -16..32 {
                for y in -16..HEIGHT {
                    answer(world, [x, y, 8]);
                }
            }
        };
        ask(&mut world);
        let all = world.known_sections();
        // In the dark under the ground, and one block for another that is the same to light.
        assert!(world.set_block(8, 1, 8, AIR));
        let plants = (1..states() as BlockState)
            .filter(|&state| game().profile(state) == game().profile(AIR))
            .take(2);
        for state in plants {
            assert!(world.set_block(8, 4, 8, state));
        }
        assert_eq!(world.known_sections(), all);
        assert!(world.set_block(8, 4, 8, lamp()));
        let left = world.known_sections();
        assert!(left < all);
        // Far above, in the next chunk but one, the light of a lamp does not arrive.
        assert_eq!(answer(&mut world, [8, 18, 8])[1], Some(1));
        assert_eq!(answer(&mut world, [8, 19, 8])[1], Some(0));
    }
}
