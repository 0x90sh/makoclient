//! The enchanting table: three rows to choose from, for lapis and levels.

use mako_protocol::v774::slot::Slot;
use mako_world_v774::MenuKind;

use super::{Bench, Station, Taken, Visit};
use crate::v774::enchanting::{Enchanting, Offer};
use crate::v774::items::Rng;
use crate::v774::session::ServerConfig;

const ITEM: usize = 0;
const LAPIS: usize = 1;
const INPUTS: usize = 2;
/// Among the window's numbers: the three prices, the end of the seed, and number and level of the
/// enchantment that is shown for each row.
const SEED: usize = 3;
const CLUES: usize = 4;
const CLUE_LEVELS: usize = 7;
const NOTHING: i16 = -1;

#[derive(Debug, Default)]
pub(super) struct EnchantingTable {
    visit: Visit,
}

impl EnchantingTable {
    /// Works out the three rows for what lies on the table.
    fn offer(&self, bench: &mut Bench, config: &ServerConfig) {
        let rules = Enchanting {
            items: &config.items,
            lookups: &config.lookups(),
        };
        let offers = rules.offers(&bench.slots[ITEM], self.visit.shelves, self.visit.seed);
        let short = |number: i32| i16::try_from(number).unwrap_or(NOTHING);
        bench.numbers[SEED] = self.visit.seed as i16;
        for (row, Offer { price, clue }) in offers.into_iter().enumerate() {
            bench.numbers[row] = short(price);
            bench.numbers[CLUES + row] = clue.map_or(NOTHING, |(id, _)| short(id));
            bench.numbers[CLUE_LEVELS + row] = clue.map_or(NOTHING, |(_, level)| short(level));
        }
    }
}

impl Station for EnchantingTable {
    fn kind(&self) -> MenuKind {
        MenuKind::Enchantment
    }

    fn title(&self) -> &'static str {
        "container.enchant"
    }

    fn numbers(&self) -> &'static [i16] {
        &[
            0, 0, 0, 0, NOTHING, NOTHING, NOTHING, NOTHING, NOTHING, NOTHING,
        ]
    }

    fn result(&self) -> Option<usize> {
        None
    }

    fn meet(&mut self, bench: &mut Bench, visit: &Visit) {
        self.visit = *visit;
        bench.numbers[SEED] = visit.seed as i16;
    }

    fn follow(&mut self, bench: &mut Bench, config: &ServerConfig, before: &[Slot]) {
        if before[..INPUTS] != bench.slots[..INPUTS] {
            self.offer(bench, config);
        }
    }

    /// Row `row` asks for its price in levels and takes `row + 1` of them, and as much lapis. In
    /// Creative Mode it only takes the levels (run 53178996359, part `survival`).
    fn button(
        &mut self,
        bench: &mut Bench,
        config: &ServerConfig,
        row: i32,
        rng: &mut Rng,
        taken: &mut Taken,
    ) {
        let Some(at) = usize::try_from(row).ok().filter(|row| *row < SEED) else {
            return;
        };
        let (price, cost) = (i32::from(bench.numbers[at]), row + 1);
        let Visit {
            creative, level, ..
        } = self.visit;
        let pays = level >= price.max(cost) && bench.slots[LAPIS].count >= cost;
        if price <= 0 || !creative && !pays {
            return;
        }
        let rules = Enchanting {
            items: &config.items,
            lookups: &config.lookups(),
        };
        let drawn = rules.drawn(&bench.slots[ITEM], row, price, self.visit.seed);
        if drawn.is_empty() {
            return;
        }
        bench.slots[ITEM] = rules.enchanted(&bench.slots[ITEM], &drawn);
        if !creative {
            for _ in 0..cost {
                bench.use_up(LAPIS..INPUTS);
            }
        }
        self.visit.seed = rng.seed() as i32;
        taken.seed = Some(self.visit.seed);
        taken.levels = cost;
        taken.sound = Some("block.enchantment_table.use");
        taken.pitch = Some(0.9 + 0.1 * rng.unit() as f32);
        self.offer(bench, config);
    }
}
