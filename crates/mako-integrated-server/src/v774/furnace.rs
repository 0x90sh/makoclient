//! Furnace, blast furnace and smoker. Recipes, their times and experience come from the player's
//! own jar, the list of fuels from `mako-world-v774/data/machine_rules.json`, and the burn times
//! from the Minecraft Wiki's Smelting page.

use mako_protocol::v774::slot::Slot;
use mako_world_v774::ItemRegistry;
use mako_world_v774::inventory::stack_limit;
use mako_world_v774::machine_rules::{Machine, MachineRules};

use super::recipes::RecipeBook;

pub const STOVE_SLOTS: usize = 3;
const INPUT: usize = 0;
const FUEL: usize = 1;
const OUTPUT: usize = 2;
const COOLING_STEP: i32 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cooker {
    Furnace,
    BlastFurnace,
    Smoker,
}

impl Cooker {
    pub const ALL: [Self; 3] = [Self::Furnace, Self::BlastFurnace, Self::Smoker];

    pub fn of(block: &str) -> Option<Self> {
        match block {
            "furnace" => Some(Self::Furnace),
            "blast_furnace" => Some(Self::BlastFurnace),
            "smoker" => Some(Self::Smoker),
            _ => None,
        }
    }

    fn burns(self, ticks: i32) -> i32 {
        match self {
            Self::Furnace => ticks,
            Self::BlastFurnace | Self::Smoker => ticks / 2,
        }
    }
}

pub fn burn_ticks(name: &str) -> i32 {
    let listed = MachineRules::vanilla()
        .rule(Machine::Furnace, FUEL)
        .is_some_and(|rule| rule.accepts(name));
    if !listed {
        return 0;
    }
    match name.trim_start_matches("minecraft:") {
        "bucket" => 0,
        "lava_bucket" => 20_000,
        "coal_block" => 16_000,
        "dried_kelp_block" => 4_001,
        "blaze_rod" => 2_400,
        "coal" | "charcoal" => 1_600,
        "bowl" | "stick" | "azalea" | "flowering_azalea" | "mangrove_propagule" | "dead_bush"
        | "short_dry_grass" | "tall_dry_grass" | "leaf_litter" => 100,
        "bamboo" | "scaffolding" => 50,
        short if short.ends_with("_boat") || short.ends_with("_raft") => 1_200,
        short if short.ends_with("_hanging_sign") => 800,
        short if short.ends_with("_sign") || short.ends_with("_door") => 200,
        short if short.starts_with("wooden_") => 200,
        short if short.ends_with("_slab") => 150,
        short
            if short.ends_with("_button")
                || short.ends_with("_sapling")
                || short.ends_with("_wool") =>
        {
            100
        }
        short if short.ends_with("_carpet") => 67,
        _ => 300,
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Stove {
    pub lit_left: i32,
    pub lit_total: i32,
    pub cook: i32,
    pub cook_total: i32,
    pub experience: f32,
    pub input: i32,
}

pub(super) fn name_of<'a>(items: &'a ItemRegistry, slot: &Slot) -> Option<&'a str> {
    let id = u16::try_from(slot.item_id)
        .ok()
        .filter(|_| !slot.is_empty())?;
    items.name(id)
}

pub(super) fn spend(slot: &mut Slot) {
    slot.count -= 1;
    if slot.count <= 0 {
        *slot = Slot::empty();
    }
}

impl Stove {
    pub fn lit(&self) -> bool {
        self.lit_left > 0
    }

    pub fn is_idle(&self) -> bool {
        self.lit_left == 0 && self.cook == 0 && self.experience <= 0.0
    }

    pub fn progress(&self) -> [i32; 4] {
        [self.lit_left, self.lit_total, self.cook, self.cook_total]
    }

    pub fn tick(
        &mut self,
        cooker: Cooker,
        slots: &mut [Slot; STOVE_SLOTS],
        recipes: &RecipeBook,
        items: &ItemRegistry,
    ) {
        let input = if slots[INPUT].is_empty() {
            0
        } else {
            slots[INPUT].item_id
        };
        if input != self.input {
            self.input = input;
            self.cook = 0;
        }
        self.lit_left = (self.lit_left - 1).max(0);
        let recipe = (!slots[INPUT].is_empty())
            .then(|| recipes.cooked(cooker, input))
            .flatten()
            .filter(|cooked| {
                let out = &slots[OUTPUT];
                out.is_empty()
                    || out.item_id == cooked.result.item_id
                        && out.added == cooked.result.added
                        && out.count + cooked.result.count <= stack_limit(items, out)
            });
        if !self.lit() && (slots[FUEL].is_empty() || slots[INPUT].is_empty()) {
            self.cook = (self.cook - COOLING_STEP).max(0);
            return;
        }
        let Some(cooked) = recipe else {
            self.cook = 0;
            return;
        };
        if !self.lit() {
            self.light(cooker, &mut slots[FUEL], items);
        }
        if !self.lit() {
            self.cook = 0;
            return;
        }
        self.cook_total = cooked.ticks;
        self.cook += 1;
        if self.cook < self.cook_total {
            return;
        }
        self.cook = 0;
        self.experience += cooked.experience;
        if slots[OUTPUT].is_empty() {
            slots[OUTPUT] = cooked.result;
        } else {
            slots[OUTPUT].count += cooked.result.count;
        }
        spend(&mut slots[INPUT]);
    }

    fn light(&mut self, cooker: Cooker, fuel: &mut Slot, items: &ItemRegistry) {
        let Some(name) = name_of(items, fuel) else {
            return;
        };
        let ticks = cooker.burns(burn_ticks(name));
        if ticks <= 0 {
            return;
        }
        let bucket = (name == "minecraft:lava_bucket")
            .then(|| items.index("minecraft:bucket"))
            .flatten();
        self.lit_left = ticks;
        self.lit_total = ticks;
        spend(fuel);
        if let Some(bucket) = bucket
            && fuel.is_empty()
        {
            *fuel = Slot {
                count: 1,
                item_id: i32::from(bucket),
                added: Vec::new(),
                removed: Vec::new(),
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ITEMS: &[u8] = br#"{"minecraft:air": {}, "minecraft:raw_iron": {},
        "minecraft:iron_ingot": {}, "minecraft:coal": {}, "minecraft:bucket": {},
        "minecraft:lava_bucket": {"components": {"minecraft:max_stack_size": 1}}}"#;

    fn stack(items: &ItemRegistry, name: &str, count: i32) -> Slot {
        Slot {
            count,
            item_id: i32::from(items.index(name).unwrap()),
            added: Vec::new(),
            removed: Vec::new(),
        }
    }

    fn book(items: &ItemRegistry) -> RecipeBook {
        let recipe = |kind: &str, time: i32| {
            format!(
                r#"{{"type":"minecraft:{kind}","ingredient":"minecraft:raw_iron","cookingtime":{time},"experience":0.7,"result":{{"id":"minecraft:iron_ingot"}}}}"#
            )
            .into_bytes()
        };
        RecipeBook::load(
            items,
            &[recipe("smelting", 200), recipe("blasting", 100)],
            &mut |_| None,
        )
    }

    #[test]
    fn every_listed_fuel_burns() {
        let rule = MachineRules::vanilla()
            .rule(Machine::Furnace, FUEL)
            .unwrap();
        assert!(rule.only.len() > 200);
        for name in &rule.only {
            assert_eq!(burn_ticks(name) == 0, name == "minecraft:bucket", "{name}");
        }
        assert_eq!(burn_ticks("minecraft:stone"), 0);
        assert_eq!(burn_ticks("minecraft:oak_trapdoor"), 300);
        assert_eq!(burn_ticks("minecraft:oak_door"), 200);
    }

    #[test]
    fn a_furnace_smelts_in_its_time_and_a_blast_furnace_twice_as_fast() {
        let items = ItemRegistry::from_items_report(ITEMS).unwrap();
        let recipes = book(&items);
        for (cooker, time, burn) in [
            (Cooker::Furnace, 200, 1_600),
            (Cooker::BlastFurnace, 100, 800),
        ] {
            let mut stove = Stove::default();
            let mut slots = [
                stack(&items, "minecraft:raw_iron", 2),
                stack(&items, "minecraft:coal", 1),
                Slot::empty(),
            ];
            stove.tick(cooker, &mut slots, &recipes, &items);
            assert_eq!(stove.progress(), [burn, burn, 1, time]);
            assert!(slots[FUEL].is_empty());
            for _ in 1..time - 1 {
                stove.tick(cooker, &mut slots, &recipes, &items);
            }
            assert!(slots[OUTPUT].is_empty());
            stove.tick(cooker, &mut slots, &recipes, &items);
            assert_eq!(slots[OUTPUT], stack(&items, "minecraft:iron_ingot", 1));
            assert_eq!(slots[INPUT].count, 1);
            assert_eq!(stove.experience, 0.7);
        }
    }

    #[test]
    fn lava_leaves_its_bucket_and_a_smoker_takes_no_ore() {
        let items = ItemRegistry::from_items_report(ITEMS).unwrap();
        let recipes = book(&items);
        let mut slots = [
            stack(&items, "minecraft:raw_iron", 1),
            stack(&items, "minecraft:lava_bucket", 1),
            Slot::empty(),
        ];
        let mut stove = Stove::default();
        stove.tick(Cooker::Smoker, &mut slots, &recipes, &items);
        assert!(!stove.lit());
        stove.tick(Cooker::Furnace, &mut slots, &recipes, &items);
        assert!(stove.lit());
        assert_eq!(slots[FUEL], stack(&items, "minecraft:bucket", 1));
    }
}
