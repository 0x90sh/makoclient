use mako_world::{Enchantment, ItemStack, World};

use super::enchantments::{
    ALL, BOOK, ENCHANTED_BOOK, Info, Tag, compatible, enchantability, fits_table,
};
use crate::JavaRandom;

pub const BOOKSHELF: u16 = 47;
pub const MAX_BOOKSHELVES: i32 = 15;
pub const LAPIS: (u16, i16) = (351, 4);
pub const ROWS: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Offer {
    pub cost: i32,
    pub clue: Option<Enchantment>,
}

pub fn bookshelves(world: &World, at: [i32; 3]) -> i32 {
    let [x, y, z] = at;
    let shelf = |dx: i32, dy: i32, dz: i32| {
        i32::from(world.block(x + dx, y + dy, z + dz).id() == BOOKSHELF)
    };
    let open = |dx: i32, dz: i32| {
        world.block(x + dx, y, z + dz).is_air() && world.block(x + dx, y + 1, z + dz).is_air()
    };
    let mut count = 0;
    for dz in -1..=1 {
        for dx in -1..=1 {
            if (dx, dz) == (0, 0) || !open(dx, dz) {
                continue;
            }
            for dy in 0..=1 {
                count += shelf(2 * dx, dy, 2 * dz);
                if dx != 0 && dz != 0 {
                    count += shelf(2 * dx, dy, dz) + shelf(dx, dy, 2 * dz);
                }
            }
        }
    }
    count.min(MAX_BOOKSHELVES)
}

pub fn enchantable(stack: &ItemStack) -> bool {
    stack.count == 1
        && enchantability(stack.item) > 0
        && stack.enchantments.is_empty()
        && stack.item != ENCHANTED_BOOK
}

fn row_cost(random: &mut JavaRandom, row: usize, shelves: i32) -> i32 {
    let shelves = shelves.clamp(0, MAX_BOOKSHELVES);
    let base = random.next_int(8) + 1 + (shelves >> 1) + random.next_int(shelves + 1);
    let cost = match row {
        0 => (base / 3).max(1),
        1 => base * 2 / 3 + 1,
        _ => base.max(shelves * 2),
    };
    if cost < row as i32 + 1 { 0 } else { cost }
}

pub fn offers(stack: Option<&ItemStack>, shelves: i32, seed: i32) -> [Offer; ROWS] {
    let mut out = [Offer::default(); ROWS];
    let Some(stack) = stack.filter(|stack| enchantable(stack)) else {
        return out;
    };
    let mut random = JavaRandom::new(i64::from(seed));
    for (row, offer) in out.iter_mut().enumerate() {
        offer.cost = row_cost(&mut random, row, shelves);
    }
    for (row, offer) in out.iter_mut().enumerate() {
        if offer.cost <= 0 {
            continue;
        }
        let list = enchantments_for(stack.item, offer.cost, seed, row);
        if !list.is_empty() {
            offer.clue = Some(list[random.next_int(list.len() as i32) as usize]);
        }
    }
    out
}

fn weighted(random: &mut JavaRandom, pool: &[Enchantment]) -> Option<Enchantment> {
    let weight = |e: &Enchantment| ALL.iter().find(|i| i.id == e.id).map_or(0, |i| i.weight);
    let total: i32 = pool.iter().map(weight).sum();
    if total <= 0 {
        return None;
    }
    let mut pick = random.next_int(total);
    for entry in pool {
        pick -= weight(entry);
        if pick < 0 {
            return Some(*entry);
        }
    }
    None
}

fn level_for(info: &Info, power: i32) -> Option<i16> {
    (1..=info.max)
        .rev()
        .find(|&level| info.min_power(level) <= power && power <= info.max_power(level))
}

pub fn enchantments_for(item: u16, cost: i32, seed: i32, row: usize) -> Vec<Enchantment> {
    let ability = enchantability(item);
    if ability <= 0 || cost <= 0 {
        return Vec::new();
    }
    let mut random = JavaRandom::new(i64::from(seed.wrapping_add(row as i32)));
    let spread = ability / 4 + 1;
    let level = cost + 1 + random.next_int(spread) + random.next_int(spread);
    let bonus = (random.next_float() + random.next_float() - 1.0) * 0.15;
    let mut power = (level as f32 * (1.0 + bonus) + 0.5) as i32;
    if power < 1 {
        power = 1;
    }
    let mut pool: Vec<Enchantment> = ALL
        .iter()
        .filter(|info| fits_table(info, item))
        .filter_map(|info| level_for(info, power).map(|level| Enchantment { id: info.id, level }))
        .collect();
    let mut chosen = Vec::new();
    let Some(first) = weighted(&mut random, &pool) else {
        return chosen;
    };
    chosen.push(first);
    let mut chance = power;
    while random.next_int(50) <= chance {
        pool.retain(|candidate| {
            chosen
                .iter()
                .all(|c: &Enchantment| compatible(c.id, candidate.id))
        });
        let Some(next) = weighted(&mut random, &pool) else {
            break;
        };
        chosen.push(next);
        chance /= 2;
    }
    if item == BOOK && chosen.len() > 1 {
        chosen.remove(random.next_int(chosen.len() as i32) as usize);
    }
    chosen
}

pub fn can_enchant(offer: &Offer, row: usize, lapis: u8, level: i32, creative: bool) -> bool {
    let needed = row as i32 + 1;
    offer.cost > 0 && (creative || (i32::from(lapis) >= needed && level >= offer.cost))
}

pub fn enchanted(stack: &ItemStack, list: &[Enchantment]) -> ItemStack {
    let mut base = stack.clone();
    if base.item == BOOK {
        base.item = ENCHANTED_BOOK;
    }
    let mut tag = Tag::of(&base);
    tag.set_enchantments(base.item, list);
    tag.applied(&base)
}

#[cfg(test)]
mod tests {
    use mako_world::{BlockState, Column, ColumnPos};

    use super::super::enchantments::{self, lookup};
    use super::*;

    fn world() -> World {
        let mut world = World::new();
        for x in -1..=0 {
            for z in -1..=0 {
                world.insert_column(ColumnPos { x, z }, Column::empty());
            }
        }
        world
    }

    fn ring(world: &mut World, at: [i32; 3], height: i32) {
        for dx in -2..=2i32 {
            for dz in -2..=2i32 {
                if dx.abs() == 2 || dz.abs() == 2 {
                    for dy in 0..height {
                        world.set_block(
                            at[0] + dx,
                            at[1] + dy,
                            at[2] + dz,
                            BlockState::new(BOOKSHELF, 0),
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn bookshelves_are_counted_and_capped() {
        let at = [0, 64, 0];
        let mut world = world();
        world.set_block(2, 64, 0, BlockState::new(BOOKSHELF, 0));
        world.set_block(2, 65, 0, BlockState::new(BOOKSHELF, 0));
        world.set_block(3, 64, 0, BlockState::new(BOOKSHELF, 0));
        assert_eq!(bookshelves(&world, at), 2);
        ring(&mut world, at, 1);
        assert_eq!(bookshelves(&world, at), 15);
        let mut low = World::new();
        low.insert_column(ColumnPos { x: 0, z: 0 }, Column::empty());
        low.insert_column(ColumnPos { x: -1, z: 0 }, Column::empty());
        low.insert_column(ColumnPos { x: 0, z: -1 }, Column::empty());
        low.insert_column(ColumnPos { x: -1, z: -1 }, Column::empty());
        for x in [-2, 2] {
            for z in -2..=2 {
                low.set_block(x, 64, z, BlockState::new(BOOKSHELF, 0));
            }
        }
        assert_eq!(bookshelves(&low, at), 10);
    }

    #[test]
    fn blocks_between_table_and_shelf_hide_it() {
        let at = [0, 64, 0];
        let mut world = world();
        world.set_block(2, 64, 0, BlockState::new(BOOKSHELF, 0));
        world.set_block(1, 65, 0, BlockState::new(1, 0));
        assert_eq!(bookshelves(&world, at), 0);
        world.set_block(1, 65, 0, BlockState::AIR);
        assert_eq!(bookshelves(&world, at), 1);
    }

    #[test]
    fn row_costs_follow_the_bookshelf_formula() {
        let sword = ItemStack::new(276, 1, 0);
        for seed in 0..200 {
            for shelves in [0, 7, 15] {
                let most = 8 + shelves / 2 + shelves;
                let [top, middle, bottom] = offers(Some(&sword), shelves, seed).map(|o| o.cost);
                assert!((1..=(most / 3).max(1)).contains(&top));
                assert!(middle == 0 || (2..=most * 2 / 3 + 1).contains(&middle));
                assert!(
                    bottom == 0 || ((shelves * 2).max(3)..=most.max(shelves * 2)).contains(&bottom)
                );
            }
        }
        assert!((0..50).any(|seed| offers(Some(&sword), 15, seed)[2].cost == 30));
        assert!((0..50).all(|seed| offers(Some(&sword), 0, seed)[2].cost <= 8));
    }

    #[test]
    fn offers_depend_only_on_seed_shelves_and_item() {
        let pick = ItemStack::new(278, 1, 0);
        assert_eq!(offers(Some(&pick), 12, 99), offers(Some(&pick), 12, 99));
        assert!((0..20).any(|seed| offers(Some(&pick), 12, seed) != offers(Some(&pick), 12, 99)));
        let clue = offers(Some(&pick), 12, 99)[2].clue.expect("clue");
        assert!(enchantments_for(278, offers(Some(&pick), 12, 99)[2].cost, 99, 2).contains(&clue));
    }

    #[test]
    fn unenchantable_items_get_no_offers() {
        let mut sword = ItemStack::new(276, 1, 0);
        assert!(offers(Some(&sword), 15, 1)[0].cost > 0);
        sword.enchantments = vec![Enchantment { id: 16, level: 1 }];
        assert_eq!(offers(Some(&sword), 15, 1), [Offer::default(); 3]);
        assert_eq!(
            offers(Some(&ItemStack::new(1, 1, 0)), 15, 1),
            [Offer::default(); 3]
        );
        assert_eq!(
            offers(Some(&ItemStack::new(340, 2, 0)), 15, 1),
            [Offer::default(); 3]
        );
        assert_eq!(offers(None, 15, 1), [Offer::default(); 3]);
    }

    #[test]
    fn chosen_enchantments_fit_the_item_and_each_other() {
        for seed in 0..300 {
            for (item, cost) in [
                (276, 30),
                (310, 30),
                (278, 20),
                (261, 30),
                (346, 15),
                (340, 30),
            ] {
                let list = enchantments_for(item, cost, seed, 2);
                assert!(!list.is_empty(), "item {item} seed {seed}");
                for (i, a) in list.iter().enumerate() {
                    let info = lookup(a.id).expect("known");
                    assert!(fits_table(info, item));
                    assert!(a.level >= 1 && a.level <= info.max);
                    assert!(list[i + 1..].iter().all(|b| compatible(a.id, b.id)));
                }
            }
        }
    }

    #[test]
    fn low_levels_pick_low_enchantment_levels() {
        for seed in 0..100 {
            for e in enchantments_for(276, 1, seed, 0) {
                assert!(e.level <= 2, "{e:?}");
            }
        }
    }

    #[test]
    fn rows_need_their_lapis_and_levels() {
        let offer = Offer {
            cost: 12,
            clue: None,
        };
        assert!(can_enchant(&offer, 0, 1, 12, false));
        assert!(!can_enchant(&offer, 1, 1, 30, false));
        assert!(can_enchant(&offer, 2, 3, 12, false));
        assert!(!can_enchant(&offer, 2, 3, 11, false));
        assert!(can_enchant(&offer, 2, 0, 0, true));
        assert!(!can_enchant(&Offer::default(), 0, 64, 30, false));
    }

    #[test]
    fn books_become_enchanted_books() {
        let list = [Enchantment { id: 34, level: 3 }];
        let book = enchanted(&ItemStack::new(BOOK, 1, 0), &list);
        assert_eq!(book.item, ENCHANTED_BOOK);
        assert_eq!(enchantments::enchantments(&book), list);
        let sword = enchanted(&ItemStack::new(276, 1, 0), &list);
        assert_eq!(sword.enchantments, list);
    }
}
