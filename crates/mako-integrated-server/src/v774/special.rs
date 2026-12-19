//! The special crafting recipes of 1.21.11: decorated pots, tool repair, armor dyeing and
//! firework rockets. They have no fixed pattern, so they match on the grid contents and build
//! the result from the stacks' components. They are not in the recipe book (the real server
//! sends no entries for them: oracle run 50479325517).
//!
//! Constants: dye colors, the 5 % repair bonus, the pot slot order and the rocket limits
//! are the Minecraft Wiki's (Dye, Anvil mechanics / Crafting, Decorated Pot, Firework Rocket).

use std::sync::Arc;

use mako_protocol::v774::slot::{DataComponent, Fireworks, Slot};
use mako_world_v774::ItemRegistry;

/// Dye item and the color it adds to leather (Wiki: Dye).
const DYES: [(&str, i32); 16] = [
    ("white_dye", 0xf9fffe),
    ("orange_dye", 0xf9801d),
    ("magenta_dye", 0xc74ebd),
    ("light_blue_dye", 0x3ab3da),
    ("yellow_dye", 0xfed83d),
    ("lime_dye", 0x80c71f),
    ("pink_dye", 0xf38baa),
    ("gray_dye", 0x474f52),
    ("light_gray_dye", 0x9d9d97),
    ("cyan_dye", 0x169c9c),
    ("purple_dye", 0x8932b8),
    ("blue_dye", 0x3c44aa),
    ("brown_dye", 0x835432),
    ("green_dye", 0x5e7c16),
    ("red_dye", 0xb02e26),
    ("black_dye", 0x1d1d21),
];

const MAX_GUNPOWDER: i32 = 3;
const MAX_STARS: usize = 7;
const ROCKETS_PER_CRAFT: i32 = 3;
const POT_GRID_WIDTH: usize = 3;
/// Grid cells of the pot's four sides, in the order of the `pot_decorations` component:
/// back (top), left, right, front (bottom) (Wiki: Decorated Pot).
const POT_CELLS: [usize; 4] = [1, 3, 5, 7];
/// Percent of an item's durability added by repairing (Wiki: Crafting, repairing).
const REPAIR_BONUS_PERCENT: i32 = 5;

/// Item ids and the (id, value) pairs a recipe looks up.
type Pairs = Vec<(i32, i32)>;

/// Which special recipes the data pack holds, and the ids they need.
#[derive(Debug, Clone, Default)]
pub struct Specials {
    repair: Option<Pairs>,
    dye: Option<(Arc<[i32]>, Pairs)>,
    rocket: Option<[i32; 4]>,
    pot: Option<(Arc<[i32]>, i32)>,
}

/// The data pack types of the supported special recipes.
pub const REPAIR: &str = "minecraft:crafting_special_repairitem";
pub const ARMOR_DYE: &str = "minecraft:crafting_special_armordye";
pub const ROCKET: &str = "minecraft:crafting_special_firework_rocket";
pub const POT: &str = "minecraft:crafting_decorated_pot";

pub fn is_special(kind: &str) -> bool {
    [REPAIR, ARMOR_DYE, ROCKET, POT].contains(&kind)
}

impl Specials {
    /// `kinds` are the types of the recipe files; `dyeable` and `pot_items` are the item ids
    /// of the tags `minecraft:dyeable` and `minecraft:decorated_pot_ingredients`.
    pub fn new(
        items: &ItemRegistry,
        kinds: &[&str],
        dyeable: Arc<[i32]>,
        pot_items: Arc<[i32]>,
    ) -> Self {
        let has = |kind: &str| kinds.contains(&kind);
        let id = |name: &str| items.index(name).map(i32::from);
        let mut specials = Self::default();
        if has(REPAIR) {
            let damageable: Pairs = (0..items.item_count())
                .filter_map(|index| {
                    let entry = items.item(u16::try_from(index).ok()?)?;
                    (entry.is_damageable && entry.max_damage > 0)
                        .then_some((i32::try_from(index).ok()?, entry.max_damage))
                })
                .collect();
            specials.repair = Some(damageable);
        }
        if has(ARMOR_DYE) && !dyeable.is_empty() {
            let dyes = DYES
                .iter()
                .filter_map(|(name, rgb)| Some((id(&format!("minecraft:{name}"))?, *rgb)))
                .collect();
            specials.dye = Some((dyeable, dyes));
        }
        if has(ROCKET)
            && let (Some(paper), Some(powder), Some(star), Some(rocket)) = (
                id("minecraft:paper"),
                id("minecraft:gunpowder"),
                id("minecraft:firework_star"),
                id("minecraft:firework_rocket"),
            )
        {
            specials.rocket = Some([paper, powder, star, rocket]);
        }
        if has(POT)
            && !pot_items.is_empty()
            && let Some(pot) = id("minecraft:decorated_pot")
        {
            specials.pot = Some((pot_items, pot));
        }
        specials
    }

    /// The result of the grid (row-major, `width` per row) when a special recipe fits.
    pub fn craft(&self, grid: &[&Slot], width: usize) -> Option<Slot> {
        let present: Vec<&Slot> = grid.iter().copied().filter(|s| !s.is_empty()).collect();
        if present.is_empty() {
            return None;
        }
        self.pot(grid, width)
            .or_else(|| self.repair(&present))
            .or_else(|| self.dye(&present))
            .or_else(|| self.rocket(&present))
    }

    fn pot(&self, grid: &[&Slot], width: usize) -> Option<Slot> {
        let (ingredients, pot) = self.pot.as_ref()?;
        if width != POT_GRID_WIDTH || grid.len() != POT_GRID_WIDTH * POT_GRID_WIDTH {
            return None;
        }
        let sides = POT_CELLS.map(|cell| grid[cell]);
        let all_sides = sides
            .iter()
            .all(|s| !s.is_empty() && ingredients.binary_search(&s.item_id).is_ok());
        let corners_empty = grid
            .iter()
            .enumerate()
            .all(|(cell, s)| POT_CELLS.contains(&cell) || s.is_empty());
        (all_sides && corners_empty).then(|| Slot {
            count: 1,
            item_id: *pot,
            added: vec![DataComponent::PotDecorations(
                sides.iter().map(|s| s.item_id).collect(),
            )],
            removed: Vec::new(),
        })
    }

    fn repair(&self, present: &[&Slot]) -> Option<Slot> {
        let damageable = self.repair.as_ref()?;
        let [a, b] = present else {
            return None;
        };
        if a.item_id != b.item_id || a.count != 1 || b.count != 1 {
            return None;
        }
        let max = damageable
            .iter()
            .find(|(id, _)| *id == a.item_id)
            .map(|(_, max)| *max)?;
        let left = |s: &Slot| max - damage_of(s).min(max);
        let bonus = max * REPAIR_BONUS_PERCENT / 100;
        let damage = (max - (left(a) + left(b) + bonus)).max(0);
        Some(Slot {
            count: 1,
            item_id: a.item_id,
            added: if damage > 0 {
                vec![DataComponent::Damage(damage)]
            } else {
                Vec::new()
            },
            removed: Vec::new(),
        })
    }

    fn dye(&self, present: &[&Slot]) -> Option<Slot> {
        let (dyeable, dyes) = self.dye.as_ref()?;
        let mut armor = None;
        let (mut sum, mut max_sum, mut count) = ([0i32; 3], 0i32, 0i32);
        let mut add = |rgb: i32| {
            let channels = [(rgb >> 16) & 0xff, (rgb >> 8) & 0xff, rgb & 0xff];
            for (total, c) in sum.iter_mut().zip(channels) {
                *total += c;
            }
            max_sum += channels.into_iter().max().unwrap_or(0);
            count += 1;
        };
        for stack in present {
            if dyeable.binary_search(&stack.item_id).is_ok() {
                if armor.is_some() || stack.count != 1 {
                    return None;
                }
                armor = Some(*stack);
                if let Some(color) = dyed_color(stack) {
                    add(color);
                }
            } else {
                let (_, rgb) = dyes.iter().find(|(id, _)| *id == stack.item_id)?;
                add(*rgb);
            }
        }
        let armor = armor?;
        if count == 0 || (present.len() as i32 - 1) <= 0 {
            return None;
        }
        let average = sum.map(|c| c / count);
        let average_max = max_sum / count;
        let highest = average.into_iter().max().unwrap_or(0).max(1);
        let [r, g, b] = average.map(|c| (c * average_max / highest).min(0xff));
        let mut added: Vec<DataComponent> = armor
            .added
            .iter()
            .filter(|c| !matches!(c, DataComponent::DyedColor(_)))
            .cloned()
            .collect();
        added.push(DataComponent::DyedColor((r << 16) | (g << 8) | b));
        Some(Slot {
            count: 1,
            item_id: armor.item_id,
            added,
            removed: Vec::new(),
        })
    }

    fn rocket(&self, present: &[&Slot]) -> Option<Slot> {
        let [paper, powder, star, rocket] = self.rocket?;
        let (mut papers, mut powders) = (0, 0);
        let mut explosions = Vec::new();
        for stack in present {
            if stack.count != 1 {
                return None;
            }
            if stack.item_id == paper {
                papers += 1;
            } else if stack.item_id == powder {
                powders += 1;
            } else if stack.item_id == star {
                let explosion = stack.added.iter().find_map(|c| match c {
                    DataComponent::FireworkExplosion(e) => Some((**e).clone()),
                    _ => None,
                });
                explosions.push(explosion?);
            } else {
                return None;
            }
        }
        if papers != 1 || !(1..=MAX_GUNPOWDER).contains(&powders) || explosions.len() > MAX_STARS {
            return None;
        }
        Some(Slot {
            count: ROCKETS_PER_CRAFT,
            item_id: rocket,
            added: vec![DataComponent::Fireworks(Box::new(Fireworks {
                flight_duration: powders,
                explosions,
            }))],
            removed: Vec::new(),
        })
    }
}

fn damage_of(stack: &Slot) -> i32 {
    stack
        .added
        .iter()
        .find_map(|c| match c {
            DataComponent::Damage(d) => Some(*d),
            _ => None,
        })
        .unwrap_or(0)
        .max(0)
}

fn dyed_color(stack: &Slot) -> Option<i32> {
    stack.added.iter().find_map(|c| match c {
        DataComponent::DyedColor(rgb) => Some(*rgb),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items() -> ItemRegistry {
        let names = [
            ("minecraft:air", 64, None),
            ("minecraft:iron_pickaxe", 1, Some(250)),
            ("minecraft:leather_helmet", 1, None),
            ("minecraft:red_dye", 64, None),
            ("minecraft:blue_dye", 64, None),
            ("minecraft:white_dye", 64, None),
            ("minecraft:paper", 64, None),
            ("minecraft:gunpowder", 64, None),
            ("minecraft:firework_star", 64, None),
            ("minecraft:firework_rocket", 64, None),
            ("minecraft:brick", 64, None),
            ("minecraft:heart_pottery_sherd", 64, None),
            ("minecraft:decorated_pot", 64, None),
        ];
        ItemRegistry::from_listing(names.map(|(name, max, durability)| {
            let mut components = serde_json::Map::new();
            if let Some(d) = durability {
                components.insert("minecraft:max_damage".into(), d.into());
            }
            (name.to_string(), max, components)
        }))
    }

    fn id(items: &ItemRegistry, name: &str) -> i32 {
        i32::from(items.index(&format!("minecraft:{name}")).unwrap())
    }

    fn stack(items: &ItemRegistry, name: &str, added: Vec<DataComponent>) -> Slot {
        Slot {
            count: 1,
            item_id: id(items, name),
            added,
            removed: Vec::new(),
        }
    }

    fn specials(items: &ItemRegistry) -> Specials {
        let sorted = |names: &[&str]| -> Arc<[i32]> {
            let mut ids: Vec<i32> = names.iter().map(|n| id(items, n)).collect();
            ids.sort_unstable();
            ids.into()
        };
        Specials::new(
            items,
            &[REPAIR, ARMOR_DYE, ROCKET, POT],
            sorted(&["leather_helmet"]),
            sorted(&["brick", "heart_pottery_sherd"]),
        )
    }

    fn grid(cells: Vec<(usize, Slot)>, size: usize) -> Vec<Slot> {
        let mut grid = vec![Slot::empty(); size];
        for (cell, slot) in cells {
            grid[cell] = slot;
        }
        grid
    }

    fn craft(specials: &Specials, grid: &[Slot], width: usize) -> Option<Slot> {
        let refs: Vec<&Slot> = grid.iter().collect();
        specials.craft(&refs, width)
    }

    #[test]
    fn two_worn_tools_make_one_with_the_durability_and_five_percent() {
        let items = items();
        let s = specials(&items);
        let tool = |damage| stack(&items, "iron_pickaxe", vec![DataComponent::Damage(damage)]);
        // 250 - 100 + 250 - 200 + 12 = 212 left, so 38 damage.
        let g = grid(vec![(0, tool(100)), (1, tool(200))], 4);
        let made = craft(&s, &g, 2).unwrap();
        assert_eq!(made.added, vec![DataComponent::Damage(38)]);
        // Two nearly new tools cannot go past full.
        let g = grid(vec![(0, tool(10)), (4, tool(5))], 9);
        assert_eq!(craft(&s, &g, 3).unwrap().added, Vec::new());
        // Different items, one item and stacks do not repair.
        let helmet = stack(&items, "leather_helmet", vec![]);
        assert!(craft(&s, &grid(vec![(0, tool(1)), (1, helmet)], 4), 2).is_none());
        assert!(craft(&s, &grid(vec![(0, tool(1))], 4), 2).is_none());
    }

    #[test]
    fn dyes_average_into_the_armor_color() {
        let items = items();
        let s = specials(&items);
        let helmet = stack(&items, "leather_helmet", vec![]);
        let dye = |name| stack(&items, name, vec![]);
        let red = craft(
            &s,
            &grid(vec![(0, helmet.clone()), (1, dye("red_dye"))], 4),
            2,
        )
        .unwrap();
        assert_eq!(red.added, vec![DataComponent::DyedColor(0xb02e26)]);
        // Red and blue: channels average, then scale back to the mean of the brightest channels.
        let mixed = craft(
            &s,
            &grid(
                vec![
                    (0, helmet.clone()),
                    (1, dye("red_dye")),
                    (2, dye("blue_dye")),
                ],
                9,
            ),
            3,
        )
        .unwrap();
        let (r, g, b) = ((0xb0 + 0x3c) / 2, (0x2e + 0x44) / 2, (0x26 + 0xaa) / 2);
        let max = (0xb0 + 0xaa) / 2;
        let top = r.max(g).max(b);
        let want = ((r * max / top) << 16) | ((g * max / top) << 8) | (b * max / top);
        assert_eq!(mixed.added, vec![DataComponent::DyedColor(want)]);
        // An already dyed piece counts as one more color; no dye changes nothing.
        let dyed = stack(
            &items,
            "leather_helmet",
            vec![DataComponent::DyedColor(0xffffff)],
        );
        let again = craft(&s, &grid(vec![(0, dyed), (1, dye("red_dye"))], 4), 2).unwrap();
        assert_eq!(again.added.len(), 1);
        assert!(craft(&s, &grid(vec![(0, helmet)], 4), 2).is_none());
    }

    #[test]
    fn rockets_take_one_paper_up_to_three_powder_and_stars() {
        let items = items();
        let s = specials(&items);
        let paper = stack(&items, "paper", vec![]);
        let powder = stack(&items, "gunpowder", vec![]);
        let g = grid(
            vec![(0, paper.clone()), (1, powder.clone()), (2, powder.clone())],
            9,
        );
        let made = craft(&s, &g, 3).unwrap();
        assert_eq!(
            (made.count, made.item_id),
            (3, id(&items, "firework_rocket"))
        );
        let [DataComponent::Fireworks(f)] = made.added.as_slice() else {
            panic!("no fireworks component");
        };
        assert_eq!(f.flight_duration, 2);
        let four = grid(
            vec![
                (0, paper.clone()),
                (1, powder.clone()),
                (2, powder.clone()),
                (3, powder.clone()),
                (4, powder.clone()),
            ],
            9,
        );
        assert!(craft(&s, &four, 3).is_none());
        assert!(craft(&s, &grid(vec![(0, powder)], 9), 3).is_none());
        assert!(craft(&s, &grid(vec![(0, paper)], 9), 3).is_none());
    }

    #[test]
    fn a_pot_needs_four_sides_in_a_diamond_and_keeps_the_sherds() {
        let items = items();
        let s = specials(&items);
        let brick = stack(&items, "brick", vec![]);
        let sherd = stack(&items, "heart_pottery_sherd", vec![]);
        let g = grid(
            vec![
                (1, brick.clone()),
                (3, sherd.clone()),
                (5, brick.clone()),
                (7, brick.clone()),
            ],
            9,
        );
        let made = craft(&s, &g, 3).unwrap();
        assert_eq!(made.item_id, id(&items, "decorated_pot"));
        assert_eq!(
            made.added,
            vec![DataComponent::PotDecorations(vec![
                id(&items, "brick"),
                id(&items, "heart_pottery_sherd"),
                id(&items, "brick"),
                id(&items, "brick"),
            ])]
        );
        let corner = grid(
            vec![
                (0, brick.clone()),
                (3, brick.clone()),
                (5, brick.clone()),
                (7, brick),
            ],
            9,
        );
        assert!(craft(&s, &corner, 3).is_none());
        assert!(craft(&s, &grid(vec![], 9), 3).is_none());
    }
}
