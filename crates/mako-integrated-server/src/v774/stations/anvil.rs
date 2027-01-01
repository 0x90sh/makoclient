//! The anvil: mends, joins enchantments and gives names, for levels.

use mako_protocol::v774::slot::Slot;
use mako_world_v774::MenuKind;
use mako_world_v774::menu_results::Rules;

use super::{Bench, Station, Taken, Visit};
use crate::v774::anvil::{name_for, typed_name};
use crate::v774::items::Rng;
use crate::v774::session::ServerConfig;

const FIRST: usize = 0;
const SECOND: usize = 1;
const RESULT: usize = 2;
/// The levels the work costs, among the window's numbers.
const PRICE: usize = 0;

#[derive(Debug, Default)]
pub(super) struct Anvil {
    visit: Visit,
    /// What stands in the name field. It stays when other items are put in.
    typed: String,
    /// How much of the second stack the result takes; `None` for all of it.
    units: Option<i32>,
}

impl Anvil {
    fn work_out(&mut self, bench: &mut Bench, config: &ServerConfig) {
        let rules = Rules {
            items: &config.items,
            lookups: &config.lookups(),
        };
        let (first, second) = (&bench.slots[FIRST], &bench.slots[SECOND]);
        let name = name_for(first, &self.typed);
        let repair = rules.anvil(first, second, &name, self.visit.creative);
        bench.slots[RESULT] = repair.result;
        bench.numbers[PRICE] = i16::try_from(repair.cost).unwrap_or(i16::MAX);
        self.units = repair.units;
    }
}

impl Station for Anvil {
    fn kind(&self) -> MenuKind {
        MenuKind::Anvil
    }

    fn title(&self) -> &'static str {
        "container.repair"
    }

    fn numbers(&self) -> &'static [i16] {
        &[0]
    }

    fn meet(&mut self, _: &mut Bench, visit: &Visit) {
        self.visit = *visit;
    }

    fn follow(&mut self, bench: &mut Bench, config: &ServerConfig, _: &[Slot]) {
        self.work_out(bench, config);
    }

    fn rename(&mut self, bench: &mut Bench, config: &ServerConfig, name: &str) {
        if let Some(name) = typed_name(name) {
            self.typed = name;
            self.work_out(bench, config);
        }
    }

    fn may_take(&self, bench: &Bench) -> bool {
        let price = i32::from(bench.numbers[PRICE]);
        price > 0 && (self.visit.creative || self.visit.level >= price)
    }

    fn take(
        &mut self,
        bench: &mut Bench,
        _: &ServerConfig,
        _: &mut Slot,
        _: &mut Rng,
        taken: &mut Taken,
    ) {
        if !self.visit.creative {
            taken.levels = i32::from(bench.numbers[PRICE]);
        }
        taken.anvil = true;
        bench.slots[FIRST] = Slot::empty();
        let second = &mut bench.slots[SECOND];
        second.count = second.count.saturating_sub(self.units.unwrap_or(i32::MAX));
        if second.count <= 0 {
            *second = Slot::empty();
        }
    }
}
