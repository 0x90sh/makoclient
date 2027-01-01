//! The order in which the steps of a change run, and where they end (`1.21.11-block-order`).
//!
//! A step is an update or a shape update to one cell. What a step asks for stands in front of all that waits, in
//! the order in which it was asked for: the whole story of the first neighbour comes before the second one
//! hears anything.

use mako_physics_v774::Direction;
use mako_world_v774::BlockState;

use super::{Block, Cell, Ground, How, beside};

const UPDATES: [Direction; 6] = [
    Direction::West,
    Direction::East,
    Direction::Down,
    Direction::Up,
    Direction::North,
    Direction::South,
];
pub(super) const SHAPES: [Direction; 6] = [
    Direction::West,
    Direction::East,
    Direction::North,
    Direction::South,
    Direction::Down,
    Direction::Up,
];

/// A change that this many shape updates led to, one behind the other, sends no more of them (`snake`).
const MOST_SHAPES_IN_A_ROW: u16 = 512;
/// A chain that has asked for so many steps takes no new ones; what waits still runs (`million`). The number is
/// the default of `max-chained-neighbor-updates` (minecraft.wiki, Server.properties).
const MOST_ASKED: u32 = 1_000_000;
/// Room for so many groups stays when a chain is over.
const KEPT: usize = 1024;

#[derive(Debug, Clone, Copy)]
enum Word {
    /// The block that changed.
    Update(Block),
    Shape {
        beside: BlockState,
        how: How,
        /// How many shape updates lead to this one, itself included.
        number: u16,
    },
}

/// The same word to the neighbours of a cell, one after the other.
#[derive(Debug, Clone, Copy)]
struct Steps {
    round: Cell,
    word: Word,
    /// Which neighbours are still to come, as places in the order of the word.
    next: u8,
    end: u8,
    /// A place in the order that is left out, or one that there is not.
    skipped: u8,
}

const NONE: u8 = u8::MAX;

impl Steps {
    fn order(&self) -> &'static [Direction; 6] {
        match self.word {
            Word::Update(_) if super::fault(14) => &SHAPES,
            Word::Update(_) => &UPDATES,
            Word::Shape { .. } if super::fault(15) => &UPDATES,
            Word::Shape { .. } => &SHAPES,
        }
    }

    /// What the group counts towards [`MOST_ASKED`]: updates to all six neighbours one, shape updates each one
    /// (`weights`).
    fn weight(&self) -> u32 {
        match self.word {
            Word::Update(_) if super::fault(8) || super::fault(9) => 6,
            Word::Update(_) => 1,
            Word::Shape { .. } if super::fault(8) || super::fault(10) => 1,
            Word::Shape { .. } => u32::from(self.end - self.next),
        }
    }
}

#[derive(Debug, Default)]
pub(super) struct Chain {
    /// What waits; the next one is the last.
    line: Vec<Steps>,
    /// What the present step has asked for, in its order.
    fresh: Vec<Steps>,
    running: bool,
    /// How many shape updates lead to the present step. An update begins again at 0.
    number: u16,
    asked: u32,
}

impl Chain {
    fn next(&mut self) -> Option<(Cell, Direction, Word)> {
        if super::fault(1) {
            self.line.splice(0..0, self.fresh.drain(..).rev());
        } else if super::fault(2) {
            self.line.extend(self.fresh.drain(..));
        } else {
            self.line.extend(self.fresh.drain(..).rev());
        }
        let steps = self.line.last_mut()?;
        let side = steps.order()[usize::from(steps.next)];
        let (round, word) = (steps.round, steps.word);
        steps.next += 1;
        steps.next += u8::from(steps.next == steps.skipped);
        if steps.next >= steps.end {
            self.line.pop();
        }
        Some((beside(round, side), side.opposite(), word))
    }
}

impl Ground<'_> {
    fn chain(&mut self) -> &mut Chain {
        &mut self.world.ticks.chain
    }

    /// Outside a chain the steps run at once, with all that follows from them.
    fn ask_for(&mut self, mut steps: Steps) {
        let chain = self.chain();
        let room = MOST_ASKED.saturating_sub(chain.asked);
        if super::fault(13) && room > 0 && room < steps.weight() {
            steps.end = steps.next + room as u8;
            chain.fresh.push(steps);
            chain.asked = MOST_ASKED;
        }
        chain.asked = chain.asked.saturating_add(steps.weight());
        let most = if super::fault(6) {
            999_000
        } else if super::fault(7) {
            1_001_000
        } else if super::fault(71) {
            999_990
        } else {
            MOST_ASKED
        };
        if chain.asked <= most {
            chain.fresh.push(steps);
        } else if super::fault(12) {
            chain.line.clear();
        }
        if chain.running {
            return;
        }
        chain.running = true;
        while let Some((at, side, word)) = self.chain().next() {
            self.chain().number = match word {
                Word::Update(_) if super::fault(5) => self.chain().number,
                Word::Update(_) => 0,
                Word::Shape { number, .. } => number,
            };
            match word {
                Word::Update(from) => self.hear_update(at, from),
                Word::Shape { beside, how, .. } => self.hear_shape(at, side, beside, how),
            }
        }
        let chain = self.chain();
        if chain.asked > MOST_ASKED {
            log::warn!("a chain of block updates was cut after {MOST_ASKED} steps");
        }
        chain.line.shrink_to(KEPT);
        chain.fresh.shrink_to(KEPT);
        chain.running = false;
        chain.number = 0;
        if !super::fault(11) {
            chain.asked = 0;
        }
    }

    /// Tells all six neighbours of `at` that `from` changed there.
    pub(in crate::v774) fn update_around(&mut self, at: Cell, from: Block) {
        self.ask_for(Steps {
            round: at,
            word: Word::Update(from),
            next: 0,
            end: 6,
            skipped: NONE,
        });
    }

    /// The six neighbours of `at` look at it: it is `state` now.
    pub(super) fn shapes_around(&mut self, at: Cell, state: BlockState, how: How) {
        self.ask_for_shapes(at, state, how, 0, 6);
    }

    fn ask_for_shapes(&mut self, round: Cell, beside: BlockState, how: How, next: u8, end: u8) {
        let number = self.chain().number + 1;
        let most = if super::fault(3) {
            511
        } else if super::fault(4) {
            513
        } else {
            MOST_SHAPES_IN_A_ROW
        };
        if number > most {
            return;
        }
        self.ask_for(Steps {
            round,
            word: Word::Shape {
                beside,
                how,
                number,
            },
            next,
            end,
            skipped: NONE,
        });
    }
}

#[allow(
    dead_code,
    reason = "for the families of the packages that build on this"
)]
impl Ground<'_> {
    /// Tells the block at `at` that `from` changed beside it.
    pub(in crate::v774) fn update(&mut self, at: Cell, from: Block) {
        self.ask_for(Steps {
            round: beside(at, UPDATES[0].opposite()),
            word: Word::Update(from),
            next: 0,
            end: 1,
            skipped: NONE,
        });
    }

    /// The same without the neighbour on one side.
    pub(in crate::v774) fn update_around_but(&mut self, at: Cell, from: Block, skipped: Direction) {
        let skipped = UPDATES.iter().position(|&side| side == skipped);
        let skipped = skipped.map_or(NONE, |place| place as u8);
        self.ask_for(Steps {
            round: at,
            word: Word::Update(from),
            next: u8::from(skipped == 0),
            end: 6,
            skipped,
        });
    }

    /// One shape update to `at`, as if from its neighbour on `side` that is now `beside`.
    pub(in crate::v774) fn shape_one(
        &mut self,
        at: Cell,
        side: Direction,
        beside: BlockState,
        how: How,
    ) {
        let towards = side.opposite();
        let place = SHAPES.iter().position(|&one| one == towards).unwrap_or(0) as u8;
        self.ask_for_shapes(super::beside(at, side), beside, how, place, place + 1);
    }
}
