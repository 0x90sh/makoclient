//! What blocks do when something changes beside them. Every rule here is read off recordings of the real
//! server (`1.21.11-block-changes`, `1.21.11-block-base`, `1.21.11-block-order`).
//!
//! A family of blocks is a [`Kind`]: a file of its own here, its `mod` line below and its line in `kinds.rs`.
//! It changes the world only through its [`Ground`], and packets, saving and what the neighbours hear follow
//! from there. Everybody else changes blocks with `ServerWorld::change`.

mod chain;
mod commands;
mod ground;
mod happened;
mod kinds;
#[cfg(test)]
pub(super) mod log;
mod supports;

// Base

// Fluids

// Power

// Supports
mod joined;

// Growth

// Portals

use std::sync::Arc;

use mako_physics_v774::{Aabb, Direction};
use mako_world_v774::{BlockRegistry, BlockState, ItemRegistry};
use rustc_hash::FxHashMap;

pub(super) use self::ground::Ground;
pub(super) use self::happened::Happened;
#[cfg(test)]
pub(super) use self::happened::shown;
use super::items::Rng;
use super::world::ServerWorld;

pub(super) type Cell = super::chests::BlockKey;

/// A block without its state: the number of its default state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Block(BlockState);

const UNKNOWN: Block = Block(BlockState::MAX);

/// What a family of blocks does when something happens. `state` is what stands at `at` now.
///
/// A family has no memory: what has to last is in the state or in the block's data.
#[allow(unused_variables)]
pub(super) trait Kind: Sync {
    fn covers(&self, name: &str) -> bool;

    /// The block came to `at`, or its state changed there, also by its own hand. `before` was there.
    fn placed(
        &self,
        ground: &mut Ground<'_>,
        at: Cell,
        state: BlockState,
        before: BlockState,
        how: How,
    ) {
    }

    /// The block at `at` was `state` and is now `now`, which may be the same block in another state.
    fn gone(
        &self,
        ground: &mut Ground<'_>,
        at: Cell,
        state: BlockState,
        now: BlockState,
        how: How,
    ) {
    }

    /// The neighbour on `side` is now `beside`. Returns the state the block wants to have; `AIR` breaks it.
    /// The state is not set here: the base knows with which flags.
    /// `state` may not stand at `at` yet: a command asks this before it puts the block there.
    fn shape(
        &self,
        ground: &mut Ground<'_>,
        at: Cell,
        state: BlockState,
        side: Direction,
        beside: BlockState,
    ) -> BlockState {
        supports::after_shape(ground, at, state, side)
    }

    /// Shape updates to more than the six beside it, with [`Ground::shape_one`]. Called with the old state
    /// before the six and with the new state after them.
    fn also_shapes(&self, ground: &mut Ground<'_>, at: Cell, state: BlockState, how: How) {}

    /// A block beside it says that something changed. `from` is the block it was before or is now: what the
    /// sender named.
    fn update(&self, ground: &mut Ground<'_>, at: Cell, state: BlockState, from: Block) {
        supports::after_update(ground, at, state);
    }
}

/// The flags of a change, with the numbers of the recordings, so that logs can be compared whole. 4, 8 and 64
/// change nothing that was seen here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct How(pub u16);

#[allow(
    dead_code,
    reason = "the packages that build on this use the others first"
)]
impl How {
    /// Updates and shape updates.
    pub(super) const ALL: Self = Self(3);
    /// Shape updates only.
    pub(super) const SHAPES: Self = Self(2);
    /// `/setblock` and `/fill`: `gone` and the updates come afterwards from the command.
    pub(super) const COMMAND: Self = Self(258);
    /// By a player's hand.
    pub(super) const PLACED: Self = Self(11);
    pub(super) const NO_DROPS: Self = Self(35);
    /// `/setblock strict` and `/fill strict`: nobody hears of it, not even the block itself.
    pub(super) const STRICT: Self = Self(818);

    pub(super) fn updates(self) -> bool {
        self.0 & 1 != 0
    }

    pub(super) fn shapes(self) -> bool {
        self.0 & 16 == 0
    }

    fn drops(self) -> bool {
        self.0 & 32 == 0
    }

    fn tells_the_old_block(self) -> bool {
        self.0 & 256 == 0
    }

    fn tells_the_new_block(self) -> bool {
        self.0 & 512 == 0
    }

    /// For the state that comes out of a shape update of this change.
    fn passed_on(self) -> Self {
        Self(self.0 & !1)
    }
}

/// Everything the world keeps for its blocks' sake.
pub(super) struct BlockTicks {
    registry: Arc<BlockRegistry>,
    items: Arc<ItemRegistry>,
    /// By state: the block, and the place of its family among `families` if it has one.
    blocks: Vec<(Block, Option<u8>)>,
    /// By state: what holds it.
    held: Vec<supports::Held>,
    families: Vec<&'static dyn Kind>,
    chain: chain::Chain,
    happened: Happened,
    /// Room for the boxes of a block that somebody looks at, kept so that looking needs no memory of its own.
    boxes: Vec<Aabb>,
    rng: Rng,
}

impl Default for BlockTicks {
    fn default() -> Self {
        Self {
            registry: Arc::default(),
            items: Arc::new(ItemRegistry::empty()),
            blocks: Vec::new(),
            held: Vec::new(),
            families: Vec::new(),
            chain: chain::Chain::default(),
            happened: Happened::default(),
            boxes: Vec::new(),
            rng: Rng::new(0x626c_6f63_6b73),
        }
    }
}

impl BlockTicks {
    /// Without the names of the blocks none of them does anything.
    pub(super) fn set_registry(&mut self, registry: Arc<BlockRegistry>) {
        let states = 0..registry.state_count() as BlockState;
        let held = states.map(|state| supports::Held::of(&registry, state));
        self.held = held.collect();
        self.registry = registry;
        self.teach(kinds::ALL.to_vec());
    }

    pub(super) fn set_items(&mut self, items: Arc<ItemRegistry>) {
        self.items = items;
    }

    /// Each block belongs to the first family that covers its name.
    fn teach(&mut self, families: Vec<&'static dyn Kind>) {
        let registry = &self.registry;
        let mut known = FxHashMap::default();
        let states = 0..registry.state_count() as BlockState;
        let blocks = states.map(|state| {
            let Some(entry) = registry.block(state) else {
                return (UNKNOWN, None);
            };
            let block = entry.default_state;
            let family = known.entry(block).or_insert_with(|| {
                let covers = |kind: &&dyn Kind| kind.covers(&entry.short_name);
                families.iter().position(covers).map(|place| place as u8)
            });
            (Block(block), *family)
        });
        self.blocks = blocks.collect();
        self.families = families;
    }

    /// Stand-ins for families that are not there yet.
    #[cfg(test)]
    pub(super) fn learn(&mut self, families: &[&'static dyn Kind]) {
        self.teach([families, kinds::ALL].concat());
    }

    fn block_of(&self, state: BlockState) -> Block {
        self.blocks
            .get(state as usize)
            .map_or(UNKNOWN, |(block, _)| *block)
    }

    fn kind_of(&self, state: BlockState) -> Option<&'static dyn Kind> {
        let (_, family) = self.blocks.get(state as usize)?;
        self.families.get(usize::from((*family)?)).copied()
    }
}

impl ServerWorld {
    /// For several things in a row.
    pub(super) fn ground(&mut self) -> Ground<'_> {
        Ground::new(self)
    }

    /// A change by a player, a command, a blast, a falling block or a plant, with all that follows. False:
    /// nothing was changed.
    pub(super) fn change(&mut self, at: Cell, state: BlockState, how: How) -> bool {
        self.ground().set(at, state, how)
    }

    /// What happened since the last call, for the one place that sends (`State::send_happened`).
    pub(super) fn take_happened(&mut self) -> Happened {
        std::mem::take(&mut self.ticks.happened)
    }
}

/// The side a property such as `facing` names.
fn side_named(name: &str) -> Option<Direction> {
    Some(match name {
        "down" => Direction::Down,
        "up" => Direction::Up,
        "north" => Direction::North,
        "south" => Direction::South,
        "west" => Direction::West,
        "east" => Direction::East,
        _ => return None,
    })
}

fn name_of(side: Direction) -> &'static str {
    match side {
        Direction::Down => "down",
        Direction::Up => "up",
        Direction::North => "north",
        Direction::South => "south",
        Direction::West => "west",
        Direction::East => "east",
    }
}

fn beside((x, y, z): Cell, side: Direction) -> Cell {
    let (dx, dy, dz) = side.offset();
    (x + dx, y + dy, z + dz)
}

#[cfg(test)]
#[test]
fn no_block_belongs_to_two_families() {
    const BLOCKS: &str =
        include_str!("../../../../mako-difftest/traces/1.21.11-block-place-probe/blocks.txt");
    for line in BLOCKS.lines() {
        let name = line.split('|').next().unwrap();
        let families = kinds::ALL.iter().filter(|kind| kind.covers(name)).count();
        assert!(families <= 1, "{name}");
    }
}
