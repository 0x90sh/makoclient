use mako_inventory::items::max_damage;
use mako_world::ItemStack;

use super::enchantments::{
    ENCHANTED_BOOK, Tag, compatible, enchantments, fits_anvil, lookup, repair_cost, repair_material,
};

pub const ANVIL: u16 = 145;
pub const TOO_EXPENSIVE: i32 = 40;
pub const DAMAGE_CHANCE: f64 = 0.12;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Forge {
    pub output: Option<ItemStack>,
    pub cost: i32,
    pub units: u8,
}

impl Forge {
    pub fn can_take(&self, level: i32, creative: bool) -> bool {
        self.output.is_some() && self.cost > 0 && (creative || level >= self.cost)
    }
}

fn wanted_name(custom: Option<&str>, name: &str) -> Option<Option<String>> {
    if name.trim().is_empty() {
        custom.map(|_| None)
    } else {
        (custom != Some(name)).then(|| Some(name.to_owned()))
    }
}

pub fn forge(
    left: Option<&ItemStack>,
    right: Option<&ItemStack>,
    name: &str,
    creative: bool,
) -> Forge {
    let Some(left) = left else {
        return Forge::default();
    };
    let mut tag = Tag::of(left);
    let mut out = left.clone();
    let mut list = enchantments(left);
    let mut work = 0i32;
    let mut units = 0u8;
    let mut changed = false;
    if let Some(right) = right {
        let max = i32::from(max_damage(left.item));
        let book = right.item == ENCHANTED_BOOK && !enchantments(right).is_empty();
        if max > 0 && repair_material(left.item) == Some(right.item) {
            let quarter = max / 4;
            let mut damage = i32::from(left.damage);
            if damage.min(quarter) <= 0 {
                return Forge::default();
            }
            while units < right.count && damage.min(quarter) > 0 {
                damage -= damage.min(quarter);
                units += 1;
                work += 1;
            }
            out.damage = damage as i16;
            changed = true;
        } else {
            let same = right.item == left.item && (max > 0 || left.item == ENCHANTED_BOOK);
            if !book && !same {
                return Forge::default();
            }
            if max > 0 && !book {
                let rest = |stack: &ItemStack| max - i32::from(stack.damage);
                let damage = (max - (rest(left) + rest(right) + max * 12 / 100)).max(0);
                if damage < i32::from(left.damage) {
                    out.damage = damage as i16;
                    work += 2;
                    changed = true;
                }
            }
            for added in enchantments(right) {
                let Some(info) = lookup(added.id) else {
                    continue;
                };
                if !fits_anvil(info, left.item) {
                    continue;
                }
                let conflicts = list
                    .iter()
                    .filter(|e| e.id != added.id && !compatible(e.id, added.id))
                    .count() as i32;
                if conflicts > 0 {
                    work += conflicts;
                    continue;
                }
                let current = list
                    .iter()
                    .find(|e| e.id == added.id)
                    .map_or(0, |e| e.level);
                let level = if current == added.level {
                    current + 1
                } else {
                    current.max(added.level)
                }
                .min(info.max);
                if level != current {
                    match list.iter_mut().find(|e| e.id == added.id) {
                        Some(entry) => entry.level = level,
                        None => list.push(mako_world::Enchantment {
                            id: added.id,
                            level,
                        }),
                    }
                    changed = true;
                }
                work += info.multiplier(book) * i32::from(level);
            }
        }
    }
    if let Some(name) = wanted_name(tag.name(), name) {
        tag.set_name(name.as_deref());
        work += 1;
        changed = true;
    }
    if !changed {
        return Forge::default();
    }
    let left_penalty = repair_cost(left);
    let right_penalty = right.map_or(0, repair_cost);
    let mut cost = left_penalty
        .saturating_add(right_penalty)
        .saturating_add(work);
    let rename_only = right.is_none();
    if rename_only && cost >= TOO_EXPENSIVE {
        cost = TOO_EXPENSIVE - 1;
    }
    if cost >= TOO_EXPENSIVE && !creative {
        return Forge {
            output: None,
            cost,
            units: 0,
        };
    }
    let mut penalty = left_penalty.max(right_penalty);
    if !rename_only {
        penalty = penalty.saturating_mul(2).saturating_add(1);
    }
    tag.set_enchantments(out.item, &list);
    tag.set_repair_cost(penalty);
    Forge {
        output: Some(tag.applied(&out)),
        cost,
        units,
    }
}

pub fn sacrifice_left(right: Option<&ItemStack>, units: u8) -> Option<ItemStack> {
    let mut right = right?.clone();
    if units == 0 || units >= right.count {
        return None;
    }
    right.count -= units;
    Some(right)
}

pub fn damaged(meta: u8) -> Option<u8> {
    let level = (meta >> 2) + 1;
    (level <= 2).then_some((meta & 3) | (level << 2))
}

#[cfg(test)]
mod tests {
    use mako_world::Enchantment;

    use super::*;
    use crate::survival::enchantments::BOOK;

    const DIAMOND_SWORD: u16 = 276;
    const DIAMOND: u16 = 264;

    fn tagged(item: u16, damage: i16, list: &[(i16, i16)], penalty: i32) -> ItemStack {
        let stack = ItemStack::new(item, 1, damage);
        let mut tag = Tag::of(&stack);
        let list: Vec<_> = list
            .iter()
            .map(|&(id, level)| Enchantment { id, level })
            .collect();
        tag.set_enchantments(item, &list);
        tag.set_repair_cost(penalty);
        tag.applied(&stack)
    }

    fn levels(stack: &ItemStack) -> Vec<(i16, i16)> {
        enchantments(stack)
            .iter()
            .map(|e| (e.id, e.level))
            .collect()
    }

    #[test]
    fn renaming_costs_one_level_and_keeps_the_penalty() {
        let sword = tagged(DIAMOND_SWORD, 0, &[], 3);
        let forged = forge(Some(&sword), None, "Edge", false);
        assert_eq!(forged.cost, 4);
        let out = forged.output.expect("output");
        assert_eq!(Tag::of(&out).name(), Some("Edge"));
        assert_eq!(repair_cost(&out), 3);
        assert_eq!(forge(Some(&out), None, "Edge", false), Forge::default());
        let cleared = forge(Some(&out), None, "", false);
        assert_eq!(cleared.cost, 4);
        assert_eq!(
            cleared
                .output
                .as_ref()
                .and_then(|o| Tag::of(o).name().map(str::to_owned)),
            None
        );
        assert_eq!(forge(Some(&sword), None, "", false), Forge::default());
    }

    #[test]
    fn renaming_alone_is_capped_below_too_expensive() {
        let sword = tagged(DIAMOND_SWORD, 0, &[], 63);
        let forged = forge(Some(&sword), None, "Old", false);
        assert_eq!(forged.cost, 39);
        assert!(forged.output.is_some());
    }

    #[test]
    fn combining_repairs_with_a_twelve_percent_bonus() {
        let max = i32::from(max_damage(DIAMOND_SWORD));
        let left = tagged(DIAMOND_SWORD, 1000, &[], 0);
        let right = tagged(DIAMOND_SWORD, 1200, &[], 0);
        let forged = forge(Some(&left), Some(&right), "", false);
        assert_eq!(forged.cost, 2);
        let out = forged.output.expect("output");
        let expected = max - ((max - 1000) + (max - 1200) + max * 12 / 100);
        assert_eq!(i32::from(out.damage), expected);
        assert_eq!(repair_cost(&out), 1);
        assert_eq!(forged.units, 0);
    }

    #[test]
    fn full_durability_without_enchantments_is_refused() {
        let sword = ItemStack::new(DIAMOND_SWORD, 1, 0);
        assert_eq!(
            forge(Some(&sword), Some(&sword), "", false),
            Forge::default()
        );
        let stone = ItemStack::new(1, 1, 0);
        assert_eq!(
            forge(Some(&sword), Some(&stone), "", false),
            Forge::default()
        );
        assert_eq!(
            forge(Some(&stone), Some(&stone), "", false),
            Forge::default()
        );
    }

    #[test]
    fn equal_levels_rise_by_one_and_stop_at_the_maximum() {
        let left = tagged(DIAMOND_SWORD, 0, &[(16, 3), (34, 3)], 0);
        let right = tagged(DIAMOND_SWORD, 0, &[(16, 3), (34, 3), (19, 1)], 0);
        let forged = forge(Some(&left), Some(&right), "", false);
        let out = forged.output.expect("output");
        assert_eq!(levels(&out), [(16, 4), (34, 3), (19, 1)]);
        assert_eq!(forged.cost, 4 + 3 * 2 + 2);
        let lower = tagged(DIAMOND_SWORD, 0, &[(16, 2)], 0);
        let kept = forge(Some(&left), Some(&lower), "", false);
        assert_eq!(kept, Forge::default());
    }

    #[test]
    fn books_use_the_reduced_multiplier() {
        let sword = tagged(DIAMOND_SWORD, 0, &[], 0);
        let book = tagged(ENCHANTED_BOOK, 0, &[(20, 2), (21, 3)], 0);
        let forged = forge(Some(&sword), Some(&book), "", false);
        assert_eq!(forged.cost, 2 * 2 + 2 * 3);
        assert_eq!(levels(&forged.output.expect("output")), [(20, 2), (21, 3)]);
        assert_eq!(forge(Some(&book), Some(&book), "", false), Forge::default());
        let other = tagged(ENCHANTED_BOOK, 0, &[(34, 1)], 0);
        let books = forge(Some(&book), Some(&other), "", false);
        assert_eq!(
            levels(&books.output.expect("output")),
            [(20, 2), (21, 3), (34, 1)]
        );
    }

    #[test]
    fn a_plain_book_takes_no_enchantments() {
        let plain = ItemStack::new(BOOK, 1, 0);
        let book = tagged(ENCHANTED_BOOK, 0, &[(34, 1)], 0);
        assert_eq!(
            forge(Some(&plain), Some(&book), "", false),
            Forge::default()
        );
        let into_book = forge(Some(&book), Some(&book), "", false);
        assert_eq!(levels(&into_book.output.expect("output")), [(34, 2)]);
    }

    #[test]
    fn conflicting_and_foreign_enchantments_are_skipped() {
        let sword = tagged(DIAMOND_SWORD, 0, &[(17, 1)], 0);
        let book = tagged(ENCHANTED_BOOK, 0, &[(16, 2), (0, 4), (34, 1)], 0);
        let forged = forge(Some(&sword), Some(&book), "", false);
        assert_eq!(forged.cost, 1 + 1);
        assert_eq!(levels(&forged.output.expect("output")), [(17, 1), (34, 1)]);
    }

    #[test]
    fn materials_repair_a_quarter_each() {
        let max = max_damage(DIAMOND_SWORD) as i16;
        let left = tagged(DIAMOND_SWORD, max - 1, &[], 1);
        let diamonds = ItemStack::new(DIAMOND, 2, 0);
        let forged = forge(Some(&left), Some(&diamonds), "", false);
        assert_eq!(forged.units, 2);
        assert_eq!(forged.cost, 1 + 2);
        let out = forged.output.expect("output");
        assert_eq!(out.damage, max - 1 - 2 * (max / 4));
        assert_eq!(repair_cost(&out), 3);
        assert_eq!(sacrifice_left(Some(&diamonds), forged.units), None);
        let many = ItemStack::new(DIAMOND, 64, 0);
        let fixed = forge(Some(&left), Some(&many), "", false);
        assert_eq!(fixed.units, 4);
        assert_eq!(fixed.output.expect("output").damage, 0);
        assert_eq!(sacrifice_left(Some(&many), 4).map(|s| s.count), Some(60));
        let whole = ItemStack::new(DIAMOND_SWORD, 1, 0);
        assert_eq!(
            forge(Some(&whole), Some(&many), "", false),
            Forge::default()
        );
    }

    #[test]
    fn prior_work_adds_both_penalties_and_doubles() {
        let left = tagged(DIAMOND_SWORD, 500, &[], 7);
        let right = tagged(DIAMOND_SWORD, 0, &[], 3);
        let forged = forge(Some(&left), Some(&right), "", false);
        assert_eq!(forged.cost, 7 + 3 + 2);
        assert_eq!(repair_cost(&forged.output.expect("output")), 15);
    }

    #[test]
    fn forty_levels_is_too_expensive_outside_creative() {
        let left = tagged(DIAMOND_SWORD, 500, &[], 31);
        let right = tagged(DIAMOND_SWORD, 0, &[], 7);
        let survival = forge(Some(&left), Some(&right), "", false);
        assert_eq!(survival.cost, 40);
        assert!(survival.output.is_none());
        assert!(!survival.can_take(100, false));
        let creative = forge(Some(&left), Some(&right), "", true);
        assert!(creative.can_take(0, true));
        let cheaper = forge(
            Some(&tagged(DIAMOND_SWORD, 500, &[], 31)),
            Some(&tagged(DIAMOND_SWORD, 0, &[], 6)),
            "",
            false,
        );
        assert_eq!(cheaper.cost, 39);
        assert!(cheaper.can_take(39, false));
        assert!(!cheaper.can_take(38, false));
    }

    #[test]
    fn anvils_wear_through_three_states() {
        assert_eq!(damaged(1), Some(5));
        assert_eq!(damaged(5), Some(9));
        assert_eq!(damaged(9), None);
    }
}
