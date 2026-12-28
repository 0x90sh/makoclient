//! Which items the slots of the furnaces, enchanting table, brewing stand,
//! smithing table, loom, cartography table, grindstone, stonecutter and beacon
//! take, and how many each holds. The client has the
//! fuel, brewing and smelting data built in and the smithing sets from the
//! server's recipes, so shift-clicks and placing predict the same way as the
//! real 1.21.11 client. The table is data (`data/machine_rules.json`, item
//! names per slot) recorded from the real client by the `slot_rules` oracle
//! scenarios; `mako-difftest` checks it against the recorded traces.

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use serde_json::Value;

/// The menus with item-dependent slots.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Machine {
    Furnace,
    Enchanting,
    Brewing,
    Smithing,
    Loom,
    Cartography,
    Grindstone,
    Stonecutter,
    Beacon,
}

impl Machine {
    pub fn key(self) -> &'static str {
        match self {
            Self::Furnace => "furnace",
            Self::Enchanting => "enchanting",
            Self::Brewing => "brewing",
            Self::Smithing => "smithing",
            Self::Loom => "loom",
            Self::Cartography => "cartography",
            Self::Grindstone => "grindstone",
            Self::Stonecutter => "stonecutter",
            Self::Beacon => "beacon",
        }
    }

    /// Slots of the machine itself, before the player's 36.
    pub fn slots(self) -> usize {
        match self {
            Self::Beacon => 1,
            Self::Furnace | Self::Cartography | Self::Grindstone => 3,
            Self::Enchanting | Self::Stonecutter => 2,
            Self::Brewing => 5,
            Self::Smithing | Self::Loom => 4,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct SlotRule {
    /// Every item is accepted.
    pub all: bool,
    pub only: HashSet<String>,
    pub limit: i32,
}

impl SlotRule {
    pub fn accepts(&self, name: &str) -> bool {
        self.all || self.only.contains(name)
    }
}

#[derive(Debug, Default)]
pub struct MachineRules {
    machines: HashMap<&'static str, Vec<SlotRule>>,
}

static VANILLA: OnceLock<MachineRules> = OnceLock::new();

impl MachineRules {
    /// The built-in table for vanilla 1.21.11.
    pub fn vanilla() -> &'static Self {
        VANILLA.get_or_init(|| {
            Self::parse(include_str!("../data/machine_rules.json")).unwrap_or_default()
        })
    }

    pub fn parse(text: &str) -> Option<Self> {
        let root: Value = serde_json::from_str(text).ok()?;
        let mut machines = HashMap::new();
        for machine in [
            Machine::Furnace,
            Machine::Enchanting,
            Machine::Brewing,
            Machine::Smithing,
            Machine::Loom,
            Machine::Cartography,
            Machine::Grindstone,
            Machine::Stonecutter,
            Machine::Beacon,
        ] {
            let mut rules = Vec::new();
            for slot in root.get(machine.key())?.as_array()? {
                rules.push(SlotRule {
                    all: slot.get("all").and_then(Value::as_bool).unwrap_or(false),
                    only: slot
                        .get("only")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                        .filter_map(|name| name.as_str().map(str::to_string))
                        .collect(),
                    limit: i32::try_from(slot.get("limit")?.as_i64()?).ok()?,
                });
            }
            machines.insert(machine.key(), rules);
        }
        Some(Self { machines })
    }

    pub fn rule(&self, machine: Machine, slot: usize) -> Option<&SlotRule> {
        self.machines.get(machine.key())?.get(slot)
    }
}
