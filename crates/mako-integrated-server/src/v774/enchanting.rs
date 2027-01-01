//! What an enchanting table offers and gives: plain rules without a window. The same seed gives the
//! same as in the real game (`tools/server-probe/enchant.py`; the tests hold some of its answers).

use mako_protocol::v774::slot::{DataComponent, Slot};
use mako_world_v774::position::JavaRandom;
use mako_world_v774::{ItemRegistry, RegistryLookups};
use serde_json::Value;

const ENCHANTMENTS: i32 = 13;
const ENCHANTABLE: i32 = 31;
const STORED_ENCHANTMENTS: i32 = 41;
const MOST_SHELVES: i32 = 15;

/// One of the three rows of the window.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Offer {
    /// The levels a player needs; 0 is no offer.
    pub price: i32,
    /// Number and level of one of the enchantments that come with it. A row can have a price and
    /// nothing to give.
    pub clue: Option<(i32, i32)>,
}

/// What the rules look things up in.
#[derive(Clone, Copy)]
pub struct Enchanting<'a> {
    pub items: &'a ItemRegistry,
    pub lookups: &'a RegistryLookups,
}

impl Enchanting<'_> {
    pub fn offers(&self, stack: &Slot, shelves: i32, seed: i32) -> [Offer; 3] {
        let mut offers = [Offer::default(); 3];
        if !self.takes_enchantments(stack) {
            return offers;
        }
        let mut random = JavaRandom::new(i64::from(seed));
        for (row, offer) in (0..).zip(&mut offers) {
            let base = 1 + random.next_int(8) + shelves / 2 + random.next_int(shelves + 1);
            let price = match row {
                0 => (base / 3).max(1),
                1 => base * 2 / 3 + 1,
                _ => base.max(shelves * 2),
            };
            offer.price = if price > row { price } else { 0 };
        }
        for (row, offer) in (0..).zip(&mut offers).filter(|(_, offer)| offer.price > 0) {
            let (drawn, mut random) = self.draw(stack, row, offer.price, seed);
            if let Ok(several @ 1..) = i32::try_from(drawn.len()) {
                offer.clue = drawn.get(random.next_int(several) as usize).copied();
            }
        }
        offers
    }

    /// The enchantments that row `row` gives for `price`, with their levels.
    pub fn drawn(&self, stack: &Slot, row: i32, price: i32, seed: i32) -> Vec<(i32, i32)> {
        self.draw(stack, row, price, seed).0
    }

    /// The stack with them on it. A book turns into an enchanted one.
    pub fn enchanted(&self, stack: &Slot, drawn: &[(i32, i32)]) -> Slot {
        let mut out = Slot {
            count: 1,
            ..stack.clone()
        };
        let plain = self.items.index("minecraft:enchanted_book");
        let book = plain.filter(|_| self.is_book(stack));
        let id = match book {
            Some(enchanted) => {
                out.item_id = i32::from(enchanted);
                STORED_ENCHANTMENTS
            }
            None => ENCHANTMENTS,
        };
        let old = out.added.iter().position(|component| component.id() == id);
        let mut all = match old.map(|at| out.added.remove(at)) {
            Some(DataComponent::Enchantments(all) | DataComponent::StoredEnchantments(all)) => all,
            _ => Vec::new(),
        };
        for &(new, level) in drawn {
            match all.iter_mut().find(|(known, _)| *known == new) {
                Some((_, known)) => *known = level.max(*known),
                None => all.push((new, level)),
            }
        }
        out.removed.retain(|&removed| removed != id);
        out.added.push(match book {
            Some(_) => DataComponent::StoredEnchantments(all),
            None => DataComponent::Enchantments(all),
        });
        out
    }

    fn is_book(&self, stack: &Slot) -> bool {
        let name = u16::try_from(stack.item_id)
            .ok()
            .and_then(|id| self.items.name(id));
        name == Some("minecraft:book")
    }

    /// How easily the stack takes enchantments; `None` if it takes none.
    fn enchantability(&self, stack: &Slot) -> Option<i32> {
        let own = stack.added.iter().find_map(|component| match component {
            DataComponent::Enchantable(value) => Some(*value),
            _ => None,
        });
        if own.is_some() || stack.removed.contains(&ENCHANTABLE) {
            return own;
        }
        let item = self.items.item(u16::try_from(stack.item_id).ok()?)?;
        let value = item.components.get("minecraft:enchantable")?;
        i32::try_from(value.get("value").and_then(Value::as_i64)?).ok()
    }

    fn takes_enchantments(&self, stack: &Slot) -> bool {
        !stack.is_empty()
            && self.enchantability(stack).is_some()
            && stack.enchantments().is_none_or(<[_]>::is_empty)
            && !stack.removed.contains(&ENCHANTMENTS)
    }

    /// The enchantments of a row, and the random numbers that come after them.
    fn draw(&self, stack: &Slot, row: i32, price: i32, seed: i32) -> (Vec<(i32, i32)>, JavaRandom) {
        let mut random = JavaRandom::new(i64::from(seed.wrapping_add(row)));
        let quarter = self.enchantability(stack).unwrap_or(0).max(0) / 4 + 1;
        let power = price + 1 + random.next_int(quarter) + random.next_int(quarter);
        let spread = (random.next_float() + random.next_float() - 1.0) * 0.15;
        let power = power as f32 + power as f32 * spread;
        let mut power = ((f64::from(power) + 0.5).floor() as i32).max(1);

        let book = self.is_book(stack);
        let table = self
            .lookups
            .tag("minecraft:enchantment", "minecraft:in_enchanting_table");
        let mut fitting: Vec<(i32, i32)> = table
            .unwrap_or_default()
            .iter()
            .filter(|&&id| book || self.lookups.enchantment_is_for(id, stack.item_id))
            .filter_map(|&id| Some((id, self.lookups.enchantment_level_at(id, power)?)))
            .collect();
        let mut drawn: Vec<(i32, i32)> = Vec::new();
        drawn.extend(self.one_of(&fitting, &mut random));
        while let Some(&(last, _)) = drawn.last()
            && random.next_int(50) <= power
        {
            fitting.retain(|&(id, _)| id != last && !self.lookups.enchantments_exclude(id, last));
            let Some(next) = self.one_of(&fitting, &mut random) else {
                break;
            };
            drawn.push(next);
            power /= 2;
        }
        if book && let Ok(several @ 2..) = i32::try_from(drawn.len()) {
            drawn.remove(random.next_int(several) as usize);
        }
        (drawn, random)
    }

    /// One of them, each as often as its weight says.
    fn one_of(&self, fitting: &[(i32, i32)], random: &mut JavaRandom) -> Option<(i32, i32)> {
        let weight = |&(id, _): &(i32, i32)| self.lookups.enchantment_weight(id);
        let sum = fitting.iter().map(weight).fold(0, i32::saturating_add);
        if sum == 0 {
            return None;
        }
        let mut left = random.next_int(sum);
        fitting.iter().copied().find(|one| {
            left -= weight(one);
            left < 0
        })
    }
}

/// How many bookshelves count, at most 15. Both closures get a place as its distance from the table.
/// A shelf two blocks away counts when the block halfway to it, on its own height, lets it through.
pub fn shelves(
    is_shelf: impl Fn(i32, i32, i32) -> bool,
    lets_through: impl Fn(i32, i32, i32) -> bool,
) -> i32 {
    let mut count = 0;
    for dy in 0..=1 {
        for dx in -2i32..=2 {
            for dz in -2i32..=2 {
                if dx.abs().max(dz.abs()) == 2
                    && is_shelf(dx, dy, dz)
                    && lets_through(dx / 2, dy, dz / 2)
                {
                    count += 1;
                }
            }
        }
    }
    MOST_SHELVES.min(count)
}

#[cfg(test)]
mod tests;
