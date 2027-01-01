//! The loom: puts one more layer on a banner.

use mako_protocol::v774::slot::Slot;
use mako_world_v774::MenuKind;
use mako_world_v774::menu_results::Rules;

use super::{Bench, Station, Taken};
use crate::v774::items::Rng;
use crate::v774::session::ServerConfig;

const BANNER: usize = 0;
const DYE: usize = 1;
const PATTERN: usize = 2;
const RESULT: usize = 3;
/// The place of the chosen pattern in the list, among the window's numbers.
const CHOSEN: usize = 0;
const NOTHING_CHOSEN: i16 = -1;

#[derive(Debug)]
pub(super) struct Loom;

fn patterns<'a>(rules: &'a Rules, slots: &[Slot]) -> &'a [i32] {
    rules.loom_patterns(&slots[BANNER], &slots[DYE], &slots[PATTERN])
}

fn pattern(list: &[i32], number: i16) -> Option<i32> {
    list.get(usize::try_from(number).ok()?).copied()
}

/// Chooses the pattern in the place `number` of the list; without one there is no result.
fn choose(bench: &mut Bench, rules: &Rules, number: i16) {
    let chosen = pattern(patterns(rules, &bench.slots), number);
    bench.numbers[CHOSEN] = chosen.map_or(NOTHING_CHOSEN, |_| number);
    bench.slots[RESULT] = chosen.map_or_else(Slot::empty, |pattern| {
        rules.loom(&bench.slots[BANNER], &bench.slots[DYE], pattern)
    });
}

impl Station for Loom {
    fn kind(&self) -> MenuKind {
        MenuKind::Loom
    }

    fn title(&self) -> &'static str {
        "container.loom"
    }

    fn numbers(&self) -> &'static [i16] {
        &[0]
    }

    /// The only pattern of a list is chosen by itself, and the one chosen before stays if the new
    /// list has it (`1.21.11-menu-results` l1 and l2).
    fn follow(&mut self, bench: &mut Bench, config: &ServerConfig, before: &[Slot]) {
        let rules = Rules {
            items: &config.items,
            lookups: &config.lookups(),
        };
        let list = patterns(&rules, &bench.slots);
        let place = match list {
            [_] => Some(0),
            _ => pattern(patterns(&rules, before), bench.numbers[CHOSEN])
                .and_then(|chosen| list.iter().position(|&other| other == chosen)),
        };
        let number = place.and_then(|place| i16::try_from(place).ok());
        choose(bench, &rules, number.unwrap_or(NOTHING_CHOSEN));
    }

    fn button(
        &mut self,
        bench: &mut Bench,
        config: &ServerConfig,
        button: i32,
        _: &mut Rng,
        _: &mut Taken,
    ) {
        let rules = Rules {
            items: &config.items,
            lookups: &config.lookups(),
        };
        if let Ok(number) = i16::try_from(button)
            && pattern(patterns(&rules, &bench.slots), number).is_some()
        {
            choose(bench, &rules, number);
        }
    }

    fn take(
        &mut self,
        bench: &mut Bench,
        _: &ServerConfig,
        _: &mut Slot,
        _: &mut Rng,
        taken: &mut Taken,
    ) {
        taken.sound = Some("ui.loom.take_result");
        bench.use_up(BANNER..PATTERN);
    }
}
