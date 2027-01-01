//! The grindstone: mends one item with another and takes enchantments off.

use mako_protocol::v774::slot::{DataComponent, Slot};
use mako_world_v774::menu_results::Rules;
use mako_world_v774::{MenuKind, RegistryLookups};

use super::{Bench, Station, Taken};
use crate::v774::items::Rng;
use crate::v774::session::ServerConfig;

const INPUTS: usize = 2;
const RESULT: usize = 2;
/// The level event of a taken result (`tools/server-probe/stations.py`, scene `grind`).
const GROUND: i32 = 1042;

#[derive(Debug)]
pub(super) struct Grindstone;

/// What the enchantments that come off are worth together.
fn worth(inputs: &[Slot], lookups: &RegistryLookups) -> i32 {
    let curses = lookups.tag("minecraft:enchantment", "minecraft:curse");
    let curses = curses.unwrap_or_default();
    let components = inputs.iter().flat_map(|stack| &stack.added);
    let enchantments = components.flat_map(|component| match component {
        DataComponent::Enchantments(all) | DataComponent::StoredEnchantments(all) => &all[..],
        _ => &[],
    });
    enchantments
        .filter(|(id, _)| !curses.contains(id))
        .map(|&(id, level)| lookups.enchantment_min_cost(id, level))
        .fold(0, i32::saturating_add)
}

/// The points for enchantments of this worth: half of it rounded up, and by chance up to one less
/// than that on top (scene `grind`: 101 kinds of items with 40 draws each).
fn points(worth: i32, rng: &mut Rng) -> i32 {
    if worth <= 0 {
        return 0;
    }
    let half = worth / 2 + worth % 2;
    half + (rng.unit() * f64::from(half)) as i32
}

impl Station for Grindstone {
    fn kind(&self) -> MenuKind {
        MenuKind::Grindstone
    }

    fn title(&self) -> &'static str {
        "container.grindstone_title"
    }

    fn follow(&mut self, bench: &mut Bench, config: &ServerConfig, _: &[Slot]) {
        let rules = Rules {
            items: &config.items,
            lookups: &config.lookups(),
        };
        bench.slots[RESULT] = rules.grindstone(&bench.slots[0], &bench.slots[1]);
    }

    fn take(
        &mut self,
        bench: &mut Bench,
        config: &ServerConfig,
        _: &mut Slot,
        rng: &mut Rng,
        taken: &mut Taken,
    ) {
        let inputs = &mut bench.slots[..INPUTS];
        taken.event = Some(GROUND);
        taken.experience = points(worth(inputs, &config.lookups()), rng);
        inputs.fill(Slot::empty());
    }
}
