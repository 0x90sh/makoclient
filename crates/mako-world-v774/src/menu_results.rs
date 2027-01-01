//! What the anvil, the grindstone and the loom give for what lies in them. The real client works
//! these out itself, and its click packets name the result slot.
//!
//! The rules are from the Minecraft Wiki ("Anvil mechanics", "Grindstone") and from recorded clicks
//! of the real 1.21.11 client (`mako-difftest`, `1.21.11-menu-results`).

use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::slot::{
    BannerPatternLayer, DataComponent, HolderSet, RegistryHolder, Slot,
};
use serde_json::Value;

use crate::registry::{ItemEntry, ItemRegistry, RegistryLookups};

const MAX_DAMAGE: i32 = 2;
const DAMAGE: i32 = 3;
const UNBREAKABLE: i32 = 4;
const CUSTOM_NAME: i32 = 6;
const ENCHANTMENTS: i32 = 13;
const REPAIR_COST: i32 = 19;
const REPAIRABLE: i32 = 33;
const STORED_ENCHANTMENTS: i32 = 41;
const BANNER_PATTERNS: i32 = 70;

/// From this many levels on an anvil refuses, but for a creative player.
const TOO_EXPENSIVE: i32 = 40;
const MAX_BANNER_LAYERS: usize = 6;
/// Of a stack with more, the rest is not looked at.
const MOST_ENCHANTMENTS: usize = 256;

const PATTERNS: &str = "minecraft:banner_pattern";
/// In the order of their numbers in the protocol.
const DYES: [&str; 16] = [
    "white",
    "orange",
    "magenta",
    "light_blue",
    "yellow",
    "lime",
    "pink",
    "gray",
    "light_gray",
    "cyan",
    "purple",
    "blue",
    "brown",
    "green",
    "red",
    "black",
];

/// What the name field of the anvil makes of the item's name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum AnvilName {
    #[default]
    Keep,
    /// The field is blank: an own name goes.
    Remove,
    Give(String),
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Repair {
    pub result: Slot,
    /// Levels.
    pub cost: i32,
    /// How much of the second stack is used up; `None` for all of it. A name alone leaves it there.
    pub units: Option<i32>,
}

/// What the rules look things up in.
#[derive(Clone, Copy)]
pub struct Rules<'a> {
    pub items: &'a ItemRegistry,
    pub lookups: &'a RegistryLookups,
}

fn component(stack: &Slot, id: i32) -> Option<&DataComponent> {
    stack.added.iter().find(|component| component.id() == id)
}

fn has_lost(stack: &Slot, id: i32) -> bool {
    stack.removed.contains(&id)
}

/// Sets a component of `stack`; `None` for the value the item has by itself.
fn set(stack: &mut Slot, id: i32, value: Option<DataComponent>) {
    stack.removed.retain(|&removed| removed != id);
    stack.added.retain(|component| component.id() != id);
    stack.added.extend(value);
}

fn repair_cost(stack: &Slot) -> i32 {
    match component(stack, REPAIR_COST) {
        Some(DataComponent::RepairCost(cost)) => (*cost).max(0),
        _ => 0,
    }
}

fn set_damage(stack: &mut Slot, damage: i32) {
    let value = (damage != 0).then_some(DataComponent::Damage(damage));
    set(stack, DAMAGE, value);
}

/// The enchantments on `stack`, or in it if it is a book of them.
fn enchantments(stack: &Slot, book: bool) -> Vec<(i32, i32)> {
    let id = if book {
        STORED_ENCHANTMENTS
    } else {
        ENCHANTMENTS
    };
    match component(stack, id) {
        Some(DataComponent::Enchantments(all) | DataComponent::StoredEnchantments(all)) => {
            all[..all.len().min(MOST_ENCHANTMENTS)].to_vec()
        }
        _ => Vec::new(),
    }
}

fn set_enchantments(stack: &mut Slot, book: bool, all: Vec<(i32, i32)>) {
    let (id, value) = if book {
        (STORED_ENCHANTMENTS, DataComponent::StoredEnchantments(all))
    } else {
        (ENCHANTMENTS, DataComponent::Enchantments(all))
    };
    let empty = matches!(&value, DataComponent::Enchantments(all) | DataComponent::StoredEnchantments(all) if all.is_empty());
    set(stack, id, (!empty).then_some(value));
}

impl Rules<'_> {
    fn entry(&self, stack: &Slot) -> Option<&ItemEntry> {
        self.items.item(u16::try_from(stack.item_id).ok()?)
    }

    fn is(&self, stack: &Slot, name: &str) -> bool {
        !stack.is_empty() && self.entry(stack).is_some_and(|entry| entry.name == name)
    }

    fn max_damage(&self, stack: &Slot) -> i32 {
        match component(stack, MAX_DAMAGE) {
            Some(DataComponent::MaxDamage(most)) => *most,
            _ if has_lost(stack, MAX_DAMAGE) => 0,
            _ => self.entry(stack).map_or(0, |entry| entry.max_damage),
        }
    }

    /// An item is at most worn out, whatever it says.
    fn damage(&self, stack: &Slot) -> i32 {
        match component(stack, DAMAGE) {
            Some(DataComponent::Damage(damage)) => (*damage).min(self.max_damage(stack)),
            _ => 0,
        }
    }

    /// A book for an anvil, also one with nothing in it.
    fn is_enchanted_book(&self, stack: &Slot) -> bool {
        component(stack, STORED_ENCHANTMENTS).is_some()
            || self.is(stack, "minecraft:enchanted_book") && !has_lost(stack, STORED_ENCHANTMENTS)
    }

    fn wears_out(&self, stack: &Slot) -> bool {
        self.max_damage(stack) > 0
            && !has_lost(stack, DAMAGE)
            && component(stack, UNBREAKABLE).is_none()
    }

    /// The damage of an item with `most` uses made of what is left of two, and `bonus` percent more.
    fn mended(&self, first: &Slot, second: &Slot, most: i32, bonus: i64) -> i32 {
        let left = |stack: &Slot| i64::from(self.max_damage(stack)) - i64::from(self.damage(stack));
        let most = i64::from(most);
        let sound = left(first) + left(second) + most * bonus / 100;
        i32::try_from((most - sound).max(0)).unwrap_or(i32::MAX)
    }

    fn mends(&self, stack: &Slot, material: &Slot) -> bool {
        let id = material.item_id;
        let named = |name: &str| match name.strip_prefix('#') {
            Some(tag) => self.lookups.item_in_tag(tag, id),
            None => self.items.index(name).map(i32::from) == Some(id),
        };
        if let Some(DataComponent::Repairable(set)) = component(stack, REPAIRABLE) {
            return match set {
                HolderSet::Tag(tag) => self.lookups.item_in_tag(tag, id),
                HolderSet::Ids(ids) => ids.contains(&id),
            };
        }
        if has_lost(stack, REPAIRABLE) {
            return false;
        }
        let own = self
            .entry(stack)
            .and_then(|entry| entry.components.get("minecraft:repairable"))
            .and_then(|value| value.get("items"));
        match own {
            Some(Value::String(name)) => named(name),
            Some(Value::Array(names)) => names.iter().filter_map(Value::as_str).any(named),
            _ => false,
        }
    }

    /// What an anvil makes of `first`, `second` and the name in its field.
    pub fn anvil(&self, first: &Slot, second: &Slot, name: &AnvilName, creative: bool) -> Repair {
        if first.is_empty() {
            return Repair::default();
        }
        let first_book = self.is(first, "minecraft:enchanted_book");
        let mut result = first.clone();
        let mut work = 0i32;
        let mut units = None;
        if !second.is_empty() {
            let book = self.is_enchanted_book(second);
            if self.wears_out(first) && self.mends(first, second) {
                let (part, worn) = (self.max_damage(first) / 4, self.damage(first));
                if part == 0 || worn <= 0 {
                    return Repair::default();
                }
                let used = ((worn - 1) / part + 1).min(second.count);
                set_damage(
                    &mut result,
                    worn.saturating_sub(part.saturating_mul(used)).max(0),
                );
                work = work.saturating_add(used);
                units = Some(used);
            } else {
                if !book && (first.item_id != second.item_id || !self.wears_out(first)) {
                    return Repair::default();
                }
                if !book {
                    let left = self.mended(first, second, self.max_damage(first), 12);
                    if left < self.damage(first) {
                        set_damage(&mut result, left);
                        work += 2;
                    }
                }
                let merged = self.merge(first, first_book, second, creative);
                let Some((all, levels)) = merged else {
                    return Repair::default();
                };
                work = work.saturating_add(levels);
                set_enchantments(&mut result, first_book, all);
            }
        }
        let renamed = match name {
            AnvilName::Keep => false,
            AnvilName::Remove => {
                let named = component(first, CUSTOM_NAME).is_some();
                if named {
                    set(&mut result, CUSTOM_NAME, None);
                }
                named
            }
            AnvilName::Give(name) => {
                let name = DataComponent::CustomName(Nbt::String(name.clone()));
                set(&mut result, CUSTOM_NAME, Some(name));
                true
            }
        };
        let before = repair_cost(first).saturating_add(repair_cost(second));
        if work == 0 && !renamed {
            return Repair::default();
        }
        let only_name = work == 0;
        if only_name {
            units = Some(0);
        }
        let mut cost = before
            .saturating_add(work)
            .saturating_add(i32::from(renamed));
        if only_name {
            cost = cost.min(TOO_EXPENSIVE - 1);
        }
        if cost >= TOO_EXPENSIVE && !creative {
            return Repair {
                cost,
                ..Repair::default()
            };
        }
        let mut next = repair_cost(first).max(repair_cost(second));
        if !only_name {
            next = next.saturating_mul(2).saturating_add(1);
        }
        set(
            &mut result,
            REPAIR_COST,
            (next != 0).then_some(DataComponent::RepairCost(next)),
        );
        Repair {
            result,
            cost,
            units,
        }
    }

    /// The enchantments of `second` put onto those of `first`, and the levels that takes: for more
    /// than one item always as many as only a creative player can do. `None` if none of them goes on
    /// it.
    fn merge(
        &self,
        first: &Slot,
        first_book: bool,
        second: &Slot,
        creative: bool,
    ) -> Option<(Vec<(i32, i32)>, i32)> {
        let book = self.is_enchanted_book(second);
        let mut all = enchantments(first, first_book);
        let mut work = 0i32;
        let (mut fitted, mut refused) = (false, false);
        for (id, level) in enchantments(second, book) {
            let has = all.iter().position(|&(own, _)| own == id);
            let own = has.map_or(0, |at| all[at].1);
            let clashes = all
                .iter()
                .filter(|&&(other, _)| other != id && self.lookups.enchantments_exclude(id, other))
                .count() as i32;
            work = work.saturating_add(clashes);
            let goes_on =
                creative || first_book || self.lookups.enchantment_supports(id, first.item_id);
            if !goes_on || clashes > 0 {
                refused = true;
                continue;
            }
            fitted = true;
            let most = self.lookups.enchantment_max_level(id).unwrap_or(level);
            let level = if own == level {
                level.saturating_add(1)
            } else {
                own.max(level)
            }
            .min(most);
            match has {
                Some(at) => all[at].1 = level,
                None => all.push((id, level)),
            }
            let mut each = self.lookups.enchantment_anvil_cost(id);
            if book {
                each = (each / 2).max(1);
            }
            work = work.saturating_add(each.saturating_mul(level));
        }
        if refused && !fitted {
            return None;
        }
        if fitted && first.count > 1 {
            work = TOO_EXPENSIVE;
        }
        Some((all, work))
    }

    fn is_curse(&self, enchantment: i32) -> bool {
        self.lookups
            .tag("minecraft:enchantment", "minecraft:curse")
            .is_some_and(|curses| curses.contains(&enchantment))
    }

    /// What a grindstone makes of the two stacks.
    pub fn grindstone(&self, first: &Slot, second: &Slot) -> Slot {
        if first.is_empty() && second.is_empty() || first.count > 1 || second.count > 1 {
            return Slot::empty();
        }
        if !first.is_empty() && !second.is_empty() {
            if first.item_id != second.item_id {
                return Slot::empty();
            }
            let most = self.max_damage(first).max(self.max_damage(second));
            let mut one = first.clone();
            if self.wears_out(first) {
                set_damage(&mut one, self.mended(first, second, most, 5));
                let own = self.entry(first).map_or(0, |entry| entry.max_damage);
                let other = (most != own).then_some(DataComponent::MaxDamage(most));
                set(&mut one, MAX_DAMAGE, other);
            } else if crate::inventory::same_kind(first, second)
                && crate::inventory::stack_limit(self.items, first) > 1
            {
                one.count = 2;
            } else {
                return Slot::empty();
            }
            let mut curses = enchantments(first, false);
            for (id, level) in enchantments(second, false) {
                if !self.is_curse(id) {
                    continue;
                }
                if curses.iter().all(|&(own, _)| own != id) {
                    curses.push((id, level));
                }
            }
            set_enchantments(&mut one, false, curses);
            return self.ground(&one);
        }
        let single = if first.is_empty() { second } else { first };
        let book = self.is(single, "minecraft:enchanted_book");
        if enchantments(single, book).is_empty() {
            return Slot::empty();
        }
        self.ground(single)
    }

    /// `stack` without its enchantments, but for the curses.
    fn ground(&self, stack: &Slot) -> Slot {
        let mut out = stack.clone();
        let book = self.is(stack, "minecraft:enchanted_book");
        let mut all = enchantments(stack, book);
        all.retain(|&(id, _)| self.is_curse(id));
        if book
            && all.is_empty()
            && let Some(plain) = self.items.index("minecraft:book")
        {
            out.item_id = i32::from(plain);
        }
        let next = all
            .iter()
            .fold(0i32, |cost, _| cost.saturating_mul(2).saturating_add(1));
        set_enchantments(&mut out, book, all);
        set(
            &mut out,
            REPAIR_COST,
            (next != 0).then_some(DataComponent::RepairCost(next)),
        );
        out
    }

    /// The patterns the loom offers for a banner, a dye and a pattern item: those that need no item,
    /// or those of the item.
    pub fn loom_patterns(&self, banner: &Slot, dye: &Slot, pattern: &Slot) -> &[i32] {
        let name = |stack: &Slot| {
            (!stack.is_empty())
                .then(|| self.lookups.item_name(stack.item_id))
                .flatten()
        };
        let (Some(banner_name), Some(dye)) = (name(banner), name(dye)) else {
            return &[];
        };
        if !banner_name.ends_with("_banner")
            || !dye.ends_with("_dye")
            || banner_layers(banner) >= MAX_BANNER_LAYERS
        {
            return &[];
        }
        let tag = if pattern.is_empty() {
            "minecraft:no_item_required".to_string()
        } else {
            let Some(kind) = name(pattern)
                .map(|item| item.strip_prefix("minecraft:").unwrap_or(item))
                .and_then(|item| item.strip_suffix("_banner_pattern"))
            else {
                return &[];
            };
            format!("minecraft:pattern_item/{kind}")
        };
        self.lookups.tag(PATTERNS, &tag).unwrap_or(&[])
    }

    /// The banner with one more layer.
    pub fn loom(&self, banner: &Slot, dye: &Slot, pattern: i32) -> Slot {
        let color = self.lookups.item_name(dye.item_id).and_then(|name| {
            let name = name.strip_prefix("minecraft:").unwrap_or(name);
            let color = name.strip_suffix("_dye")?;
            DYES.iter().position(|dye| *dye == color)
        });
        let Some(color) = color else {
            return Slot::empty();
        };
        let mut layers = match component(banner, BANNER_PATTERNS) {
            Some(DataComponent::BannerPatterns(layers)) => layers.clone(),
            _ => Vec::new(),
        };
        layers.push(BannerPatternLayer {
            pattern: RegistryHolder::Registry(pattern),
            color: color as i32,
        });
        let mut out = banner.clone();
        out.count = 1;
        set(
            &mut out,
            BANNER_PATTERNS,
            Some(DataComponent::BannerPatterns(layers)),
        );
        out
    }
}

/// How many pattern layers a banner stack carries.
pub fn banner_layers(stack: &Slot) -> usize {
    match component(stack, BANNER_PATTERNS) {
        Some(DataComponent::BannerPatterns(layers)) => layers.len(),
        _ => 0,
    }
}
