//! The brewing stand, tick by tick as the real server answered (`traces/1.21.11-stations/mixes.json`
//! of `mako-difftest`).

use mako_protocol::v774::slot::{DataComponent, PotionContents, Slot};
use mako_world_v774::ItemRegistry;

use super::furnace::{name_of, spend};

pub const STAND: &str = "brewing_stand";
pub const STAND_SLOTS: usize = 5;
const BOTTLES: usize = 3;
pub const INGREDIENT: usize = 3;
const FUEL: usize = 4;
pub const BREW_TICKS: i32 = 400;
/// How often one blaze powder brews.
pub const MOST_FUEL: i32 = 20;

/// The potions by their number in the game's registry.
const POTIONS: [&str; 46] = [
    "water",
    "mundane",
    "thick",
    "awkward",
    "night_vision",
    "long_night_vision",
    "invisibility",
    "long_invisibility",
    "leaping",
    "long_leaping",
    "strong_leaping",
    "fire_resistance",
    "long_fire_resistance",
    "swiftness",
    "long_swiftness",
    "strong_swiftness",
    "slowness",
    "long_slowness",
    "strong_slowness",
    "turtle_master",
    "long_turtle_master",
    "strong_turtle_master",
    "water_breathing",
    "long_water_breathing",
    "healing",
    "strong_healing",
    "harming",
    "strong_harming",
    "poison",
    "long_poison",
    "strong_poison",
    "regeneration",
    "long_regeneration",
    "strong_regeneration",
    "strength",
    "long_strength",
    "strong_strength",
    "weakness",
    "long_weakness",
    "luck",
    "slow_falling",
    "long_slow_falling",
    "wind_charged",
    "weaving",
    "oozing",
    "infested",
];

/// What an ingredient makes of a potion, in every kind of bottle.
const MIXES: [(&str, &[(&str, &str)]); 19] = [
    (
        "blaze_powder",
        &[("water", "mundane"), ("awkward", "strength")],
    ),
    (
        "breeze_rod",
        &[("water", "mundane"), ("awkward", "wind_charged")],
    ),
    ("cobweb", &[("water", "mundane"), ("awkward", "weaving")]),
    (
        "fermented_spider_eye",
        &[
            ("water", "weakness"),
            ("night_vision", "invisibility"),
            ("long_night_vision", "long_invisibility"),
            ("leaping", "slowness"),
            ("long_leaping", "long_slowness"),
            ("swiftness", "slowness"),
            ("long_swiftness", "long_slowness"),
            ("healing", "harming"),
            ("strong_healing", "strong_harming"),
            ("poison", "harming"),
            ("long_poison", "harming"),
            ("strong_poison", "strong_harming"),
        ],
    ),
    (
        "ghast_tear",
        &[("water", "mundane"), ("awkward", "regeneration")],
    ),
    (
        "glistering_melon_slice",
        &[("water", "mundane"), ("awkward", "healing")],
    ),
    (
        "glowstone_dust",
        &[
            ("water", "thick"),
            ("leaping", "strong_leaping"),
            ("swiftness", "strong_swiftness"),
            ("slowness", "strong_slowness"),
            ("turtle_master", "strong_turtle_master"),
            ("healing", "strong_healing"),
            ("harming", "strong_harming"),
            ("poison", "strong_poison"),
            ("regeneration", "strong_regeneration"),
            ("strength", "strong_strength"),
        ],
    ),
    ("golden_carrot", &[("awkward", "night_vision")]),
    (
        "magma_cream",
        &[("water", "mundane"), ("awkward", "fire_resistance")],
    ),
    ("nether_wart", &[("water", "awkward")]),
    ("phantom_membrane", &[("awkward", "slow_falling")]),
    ("pufferfish", &[("awkward", "water_breathing")]),
    (
        "rabbit_foot",
        &[("water", "mundane"), ("awkward", "leaping")],
    ),
    (
        "redstone",
        &[
            ("water", "mundane"),
            ("night_vision", "long_night_vision"),
            ("invisibility", "long_invisibility"),
            ("leaping", "long_leaping"),
            ("fire_resistance", "long_fire_resistance"),
            ("swiftness", "long_swiftness"),
            ("slowness", "long_slowness"),
            ("turtle_master", "long_turtle_master"),
            ("water_breathing", "long_water_breathing"),
            ("poison", "long_poison"),
            ("regeneration", "long_regeneration"),
            ("strength", "long_strength"),
            ("weakness", "long_weakness"),
            ("slow_falling", "long_slow_falling"),
        ],
    ),
    (
        "slime_block",
        &[("water", "mundane"), ("awkward", "oozing")],
    ),
    ("spider_eye", &[("water", "mundane"), ("awkward", "poison")]),
    ("stone", &[("water", "mundane"), ("awkward", "infested")]),
    ("sugar", &[("water", "mundane"), ("awkward", "swiftness")]),
    ("turtle_helmet", &[("awkward", "turtle_master")]),
];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Brew {
    /// Ticks until the bottles are done, 0 when nothing brews.
    pub left: i32,
    pub fuel: i32,
    /// The item it was started with.
    pub ingredient: i32,
}

/// What a tick did that is seen around the stand.
#[derive(Debug, Default, PartialEq)]
pub struct Brewed {
    pub bottles: [bool; BOTTLES],
    pub done: bool,
    /// The bottle of the dragon's breath, which falls out.
    pub left_over: Option<Slot>,
}

fn short_name<'a>(items: &'a ItemRegistry, slot: &Slot) -> Option<&'a str> {
    let name = name_of(items, slot)?;
    Some(name.strip_prefix("minecraft:").unwrap_or(name))
}

fn one(items: &ItemRegistry, item: &str) -> Option<Slot> {
    Some(Slot {
        count: 1,
        item_id: i32::from(items.index(&format!("minecraft:{item}"))?),
        ..Slot::empty()
    })
}

/// The kind of bottle and the potion that the ingredient makes of `bottle`.
fn mix(ingredient: &str, bottle: &Slot, items: &ItemRegistry) -> Option<(&'static str, i32)> {
    let kind = match short_name(items, bottle)? {
        "potion" => "potion",
        "splash_potion" => "splash_potion",
        "lingering_potion" => "lingering_potion",
        _ => return None,
    };
    let potion = bottle.added.iter().find_map(|component| match component {
        DataComponent::PotionContents(contents) => contents.potion_id,
        _ => None,
    })?;
    match (ingredient, kind) {
        ("gunpowder", "potion") => return Some(("splash_potion", potion)),
        ("dragon_breath", "splash_potion") => return Some(("lingering_potion", potion)),
        _ => {}
    }
    let name = POTIONS.get(usize::try_from(potion).ok()?)?;
    let (_, mixes) = MIXES.iter().find(|(item, _)| *item == ingredient)?;
    let (_, after) = mixes.iter().find(|(before, _)| before == name)?;
    let number = POTIONS.iter().position(|potion| potion == after)?;
    Some((kind, i32::try_from(number).ok()?))
}

/// Whether the ingredient changes at least one of the bottles.
fn can_brew(slots: &[Slot; STAND_SLOTS], items: &ItemRegistry) -> bool {
    short_name(items, &slots[INGREDIENT]).is_some_and(|ingredient| {
        let mut bottles = slots[..BOTTLES].iter();
        bottles.any(|bottle| mix(ingredient, bottle, items).is_some())
    })
}

fn has_powder(slots: &[Slot; STAND_SLOTS], items: &ItemRegistry) -> bool {
    short_name(items, &slots[FUEL]) == Some("blaze_powder")
}

impl Brew {
    pub fn numbers(&self) -> [i16; 2] {
        [self.left, self.fuel].map(|value| i16::try_from(value).unwrap_or_default())
    }

    /// Whether the next tick does something although nobody touches the stand.
    pub fn goes_on(&self, slots: &[Slot; STAND_SLOTS], items: &ItemRegistry) -> bool {
        self.left > 0
            || if self.fuel > 0 {
                can_brew(slots, items)
            } else {
                has_powder(slots, items)
            }
    }

    pub fn tick(&mut self, slots: &mut [Slot; STAND_SLOTS], items: &ItemRegistry) -> Brewed {
        let mut brewed = Brewed::default();
        if self.fuel <= 0 && has_powder(slots, items) {
            self.fuel = MOST_FUEL;
            spend(&mut slots[FUEL]);
        }
        let brews = can_brew(slots, items);
        if self.left > 0 {
            self.left -= 1;
            if self.left == 0 && brews {
                brewed.done = true;
                brewed.left_over = finish(slots, items);
            } else if !brews || slots[INGREDIENT].item_id != self.ingredient {
                self.left = 0;
            }
        } else if brews && self.fuel > 0 {
            self.fuel -= 1;
            self.left = BREW_TICKS;
            self.ingredient = slots[INGREDIENT].item_id;
        }
        brewed.bottles = std::array::from_fn(|slot| !slots[slot].is_empty());
        brewed
    }
}

/// A brewed bottle is a new one: nothing but its potion stays. Returns what falls out.
fn finish(slots: &mut [Slot; STAND_SLOTS], items: &ItemRegistry) -> Option<Slot> {
    let ingredient = short_name(items, &slots[INGREDIENT])?;
    for bottle in &mut slots[..BOTTLES] {
        let Some((kind, potion)) = mix(ingredient, bottle, items) else {
            continue;
        };
        let Some(new) = one(items, kind) else {
            continue;
        };
        let contents = PotionContents {
            potion_id: Some(potion),
            custom_color: None,
            custom_effects: Vec::new(),
            custom_name: None,
        };
        *bottle = Slot {
            count: bottle.count,
            added: vec![DataComponent::PotionContents(Box::new(contents))],
            ..new
        };
    }
    spend(&mut slots[INGREDIENT]);
    // The last breath leaves nothing (asked twice).
    (ingredient == "dragon_breath" && !slots[INGREDIENT].is_empty())
        .then(|| one(items, "glass_bottle"))
        .flatten()
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use mako_world_v774::machine_rules::{Machine, MachineRules};
    use serde_json::Value;

    use super::*;

    /// The table is written down twice, and the file is the measured one.
    #[test]
    fn the_table_is_what_was_measured() {
        let path = "../mako-difftest/traces/1.21.11-stations/mixes.json";
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(path);
        let measured: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        assert_eq!(measured["potions"], serde_json::json!(POTIONS.to_vec()));
        let mixes = measured["mixes"].as_object().unwrap();
        let written: Vec<_> = MIXES.iter().map(|(ingredient, _)| *ingredient).collect();
        assert_eq!(mixes.keys().collect::<Vec<_>>(), written);
        for (ingredient, all) in MIXES {
            let real = mixes[ingredient].as_object().unwrap();
            assert_eq!(real.len(), all.len(), "{ingredient}");
            for (before, after) in all {
                assert_eq!(real[*before], *after, "{ingredient} with {before}");
            }
        }
        // All of them fit into the slot, and nothing else does.
        let rule = MachineRules::vanilla().rule(Machine::Brewing, INGREDIENT);
        let only = &rule.unwrap().only;
        let bottled = ["gunpowder", "dragon_breath"];
        assert_eq!(only.len(), MIXES.len() + bottled.len());
        for ingredient in written.into_iter().chain(bottled) {
            assert!(only.contains(&format!("minecraft:{ingredient}")));
        }
    }
}
