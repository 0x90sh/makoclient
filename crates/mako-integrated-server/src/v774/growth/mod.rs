//! Random ticks: blocks that change by themselves, as plants do. `picks.rs` says which cells get
//! one, a file for each family says what its blocks make of it.
//!
//! What the blocks do was measured on the real 1.21.11 server (`tools/server-probe/growth.py`) and
//! is compared with the plots it grew (`traces/1.21.11-growth`).

mod climbers;
mod picks;
#[cfg(test)]
pub(super) mod plots;

use mako_world_v774::{BlockRegistry, BlockState, Section};

pub(super) use picks::Growth;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Cell {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

impl Cell {
    fn up(self, by: i32) -> Self {
        Self {
            y: self.y + by,
            ..self
        }
    }
}

/// What a rule may ask of the world.
pub(super) trait Ground {
    /// Air above and below the world, `None` in a chunk that is not loaded: none is made for this.
    fn block(&mut self, at: Cell) -> Option<BlockState>;
    fn set(&mut self, at: Cell, state: BlockState);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Rule {
    #[default]
    None,
    Cane,
}

/// What the rules know of a block state.
#[derive(Debug, Clone, Copy, Default)]
struct Traits {
    rule: Rule,
    air: bool,
    age: u8,
    /// What it becomes with the next step.
    next: BlockState,
}

impl Traits {
    fn of(registry: &BlockRegistry, state: BlockState) -> Self {
        let Some(name) = registry.short_name(state) else {
            return Self::default();
        };
        let age = registry.property(state, "age");
        let age = age.and_then(|age| age.parse().ok()).unwrap_or(0);
        let aged = |age: u8| registry.with_property(state, "age", &age.to_string());
        let (rule, next) = match name {
            "sugar_cane" => (Rule::Cane, aged(age + 1).or_else(|| aged(0))),
            _ => (Rule::None, None),
        };
        Self {
            // Without the state it would become, a block stays as it is.
            rule: next.map_or(Rule::None, |_| rule),
            air: registry.is_air(state),
            age,
            next: next.unwrap_or(state),
        }
    }
}

/// The blocks of a world by the number of their state, so that a tick has to look up no names.
pub(super) struct GrowthBlocks(Box<[Traits]>);

impl GrowthBlocks {
    pub(super) fn new(registry: &BlockRegistry) -> Self {
        let states = 0..registry.state_count() as BlockState;
        Self(states.map(|state| Traits::of(registry, state)).collect())
    }

    fn of(&self, state: BlockState) -> Traits {
        self.0.get(state as usize).copied().unwrap_or_default()
    }

    fn reacts(&self, state: BlockState) -> bool {
        self.of(state).rule != Rule::None
    }

    /// Whether the section can hold a block with a rule.
    fn may_react(&self, section: &Section) -> bool {
        match section {
            Section::Uniform(state) => self.reacts(*state),
            Section::Palette { palette, .. } => palette.iter().any(|&state| self.reacts(state)),
            Section::Direct(_) => true,
        }
    }
}

/// Does to the block at `at` what one random tick does.
pub(super) fn random_tick(
    blocks: &GrowthBlocks,
    ground: &mut dyn Ground,
    at: Cell,
    state: BlockState,
) {
    let here = blocks.of(state);
    // `None` is a neighbour that is not loaded: nothing happens this time.
    let _ = match here.rule {
        Rule::None => None,
        Rule::Cane => climbers::cane(blocks, ground, at, here),
    };
}
