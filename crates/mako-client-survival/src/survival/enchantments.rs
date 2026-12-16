use mako_inventory::items::{armor_slot, max_damage};
use mako_protocol::codec::{write_i8, write_i16};
use mako_protocol::nbt::{Nbt, read_root, write_root};
use mako_protocol::slot::read_slot;
use mako_world::{Enchantment, ItemStack};

pub const BOOK: u16 = 340;
pub const ENCHANTED_BOOK: u16 = 403;
const BOW: u16 = 261;
const FISHING_ROD: u16 = 346;
const SHEARS: u16 = 359;
const THORNS: i16 = 7;
const EFFICIENCY: i16 = 32;
const SILK_TOUCH: i16 = 33;
const FORTUNE: i16 = 35;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fits {
    Armor,
    Feet,
    Head,
    Chest,
    Weapon,
    Digger,
    Breakable,
    Bow,
    Rod,
}

#[derive(Debug, Clone, Copy)]
pub struct Info {
    pub id: i16,
    pub max: i16,
    pub weight: i32,
    base: i32,
    step: i32,
    span: i32,
    fits: Fits,
}

impl Info {
    pub fn min_power(&self, level: i16) -> i32 {
        self.base + self.step * (i32::from(level) - 1)
    }

    pub fn max_power(&self, level: i16) -> i32 {
        self.min_power(level) + self.span
    }

    pub fn multiplier(&self, from_book: bool) -> i32 {
        let item = match self.weight {
            10 => 1,
            5 => 2,
            2 => 4,
            _ => 8,
        };
        if from_book { (item / 2).max(1) } else { item }
    }
}

const fn info(id: i16, max: i16, weight: i32, power: (i32, i32, i32), fits: Fits) -> Info {
    Info {
        id,
        max,
        weight,
        base: power.0,
        step: power.1,
        span: power.2,
        fits,
    }
}

pub const ALL: [Info; 25] = [
    info(0, 4, 10, (1, 11, 20), Fits::Armor),
    info(1, 4, 5, (10, 8, 12), Fits::Armor),
    info(2, 4, 5, (5, 6, 10), Fits::Feet),
    info(3, 4, 2, (5, 8, 12), Fits::Armor),
    info(4, 4, 5, (3, 6, 15), Fits::Armor),
    info(5, 3, 2, (10, 10, 30), Fits::Head),
    info(6, 1, 2, (1, 0, 40), Fits::Head),
    info(THORNS, 3, 1, (10, 20, 50), Fits::Chest),
    info(8, 3, 2, (10, 10, 15), Fits::Feet),
    info(16, 5, 10, (1, 11, 20), Fits::Weapon),
    info(17, 5, 5, (5, 8, 20), Fits::Weapon),
    info(18, 5, 5, (5, 8, 20), Fits::Weapon),
    info(19, 2, 5, (5, 20, 50), Fits::Weapon),
    info(20, 2, 2, (10, 20, 50), Fits::Weapon),
    info(21, 3, 2, (15, 9, 50), Fits::Weapon),
    info(EFFICIENCY, 5, 10, (1, 10, 50), Fits::Digger),
    info(SILK_TOUCH, 1, 1, (15, 0, 50), Fits::Digger),
    info(34, 3, 5, (5, 8, 50), Fits::Breakable),
    info(FORTUNE, 3, 2, (15, 9, 50), Fits::Digger),
    info(48, 5, 10, (1, 10, 15), Fits::Bow),
    info(49, 2, 2, (12, 20, 25), Fits::Bow),
    info(50, 1, 2, (20, 0, 30), Fits::Bow),
    info(51, 1, 1, (20, 0, 30), Fits::Bow),
    info(61, 3, 2, (15, 9, 50), Fits::Rod),
    info(62, 3, 2, (15, 9, 50), Fits::Rod),
];

pub fn lookup(id: i16) -> Option<&'static Info> {
    ALL.iter().find(|info| info.id == id)
}

pub fn compatible(a: i16, b: i16) -> bool {
    let protection = |id| matches!(id, 0 | 1 | 3 | 4);
    let damage = |id| matches!(id, 16..=18);
    let tool = |id| id == SILK_TOUCH || id == FORTUNE;
    a != b
        && !(protection(a) && protection(b))
        && !(damage(a) && damage(b))
        && !(tool(a) && tool(b))
}

fn is_sword(item: u16) -> bool {
    matches!(item, 267 | 268 | 272 | 276 | 283)
}

fn is_axe(item: u16) -> bool {
    matches!(item, 258 | 271 | 275 | 279 | 286)
}

fn is_digger(item: u16) -> bool {
    matches!(
        item,
        256 | 257 | 269 | 270 | 273 | 274 | 277 | 278 | 284 | 285
    ) || is_axe(item)
}

pub fn enchantability(item: u16) -> i32 {
    match item {
        268..=271 | 298..=301 => 15,
        272..=275 => 5,
        256..=258 | 267 => 14,
        276..=279 | 310..=313 => 10,
        283..=286 => 22,
        302..=305 => 12,
        306..=309 => 9,
        314..=317 => 25,
        BOW | FISHING_ROD | BOOK => 1,
        _ => 0,
    }
}

pub fn fits_table(info: &Info, item: u16) -> bool {
    if item == BOOK {
        return true;
    }
    match info.fits {
        Fits::Armor => armor_slot(item).is_some(),
        Fits::Head => armor_slot(item) == Some(0),
        Fits::Chest => armor_slot(item) == Some(1),
        Fits::Feet => armor_slot(item) == Some(3),
        Fits::Weapon => is_sword(item),
        Fits::Digger => is_digger(item),
        Fits::Breakable => max_damage(item) > 0,
        Fits::Bow => item == BOW,
        Fits::Rod => item == FISHING_ROD,
    }
}

pub fn fits_anvil(info: &Info, item: u16) -> bool {
    if item == BOOK {
        return false;
    }
    if item == ENCHANTED_BOOK || fits_table(info, item) {
        return true;
    }
    match info.id {
        16..=18 => is_axe(item),
        EFFICIENCY | SILK_TOUCH => item == SHEARS,
        THORNS => armor_slot(item).is_some(),
        _ => false,
    }
}

pub fn repair_material(item: u16) -> Option<u16> {
    Some(match item {
        268..=271 | 290 => 5,
        272..=275 | 291 => 4,
        256..=258 | 267 | 292 | 302..=309 => 265,
        283..=286 | 294 | 314..=317 => 266,
        276..=279 | 293 | 310..=313 => 264,
        298..=301 => 334,
        _ => return None,
    })
}

const NAME: &str = "Name";
const DISPLAY: &str = "display";
const REPAIR_COST: &str = "RepairCost";
const ENCH: &str = "ench";
const STORED: &str = "StoredEnchantments";

fn list_of(enchantments: &[Enchantment]) -> Nbt {
    Nbt::List(
        enchantments
            .iter()
            .map(|e| {
                Nbt::Compound(vec![
                    ("id".into(), Nbt::Short(e.id)),
                    ("lvl".into(), Nbt::Short(e.level)),
                ])
            })
            .collect(),
    )
}

fn read_list(nbt: Option<&Nbt>) -> Vec<Enchantment> {
    nbt.and_then(Nbt::as_list)
        .unwrap_or_default()
        .iter()
        .filter_map(|entry| {
            let id = i16::try_from(entry.int("id")?).ok()?;
            let level = i16::try_from(entry.int("lvl")?).ok()?;
            Some(Enchantment { id, level })
        })
        .collect()
}

fn put(entries: &mut Vec<(String, Nbt)>, key: &str, value: Option<Nbt>) {
    let at = entries.iter().position(|(k, _)| k == key);
    match (at, value) {
        (Some(at), Some(value)) => entries[at].1 = value,
        (None, Some(value)) => entries.push((key.into(), value)),
        (Some(at), None) => {
            entries.remove(at);
        }
        (None, None) => {}
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Tag(Vec<(String, Nbt)>);

impl Tag {
    pub fn of(stack: &ItemStack) -> Self {
        let parsed = stack
            .raw_tag
            .as_deref()
            .and_then(|mut raw| match read_root(&mut raw) {
                Ok(Some(Nbt::Compound(entries))) => Some(entries),
                _ => None,
            });
        Self(parsed.unwrap_or_else(|| {
            if stack.enchantments.is_empty() {
                Vec::new()
            } else {
                vec![(ENCH.into(), list_of(&stack.enchantments))]
            }
        }))
    }

    fn get(&self, key: &str) -> Option<&Nbt> {
        self.0.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    pub fn enchantments(&self, item: u16) -> Vec<Enchantment> {
        read_list(self.get(if item == ENCHANTED_BOOK { STORED } else { ENCH }))
    }

    pub fn set_enchantments(&mut self, item: u16, enchantments: &[Enchantment]) {
        let key = if item == ENCHANTED_BOOK { STORED } else { ENCH };
        put(
            &mut self.0,
            key,
            (!enchantments.is_empty()).then(|| list_of(enchantments)),
        );
    }

    pub fn name(&self) -> Option<&str> {
        self.get(DISPLAY)?.str(NAME)
    }

    pub fn set_name(&mut self, name: Option<&str>) {
        let mut display = match self.get(DISPLAY) {
            Some(Nbt::Compound(entries)) => entries.clone(),
            _ => Vec::new(),
        };
        put(
            &mut display,
            NAME,
            name.map(|name| Nbt::String(name.into())),
        );
        put(
            &mut self.0,
            DISPLAY,
            (!display.is_empty()).then_some(Nbt::Compound(display)),
        );
    }

    pub fn repair_cost(&self) -> i32 {
        self.get(REPAIR_COST)
            .and_then(Nbt::as_int)
            .unwrap_or(0)
            .max(0)
    }

    pub fn set_repair_cost(&mut self, cost: i32) {
        put(
            &mut self.0,
            REPAIR_COST,
            (cost > 0).then_some(Nbt::Int(cost)),
        );
    }

    pub fn applied(self, stack: &ItemStack) -> ItemStack {
        let mut bytes = Vec::new();
        write_i16(&mut bytes, stack.item as i16);
        write_i8(&mut bytes, stack.count as i8);
        write_i16(&mut bytes, stack.damage);
        let root = (!self.0.is_empty()).then_some(Nbt::Compound(self.0));
        write_root(&mut bytes, root.as_ref());
        match read_slot(&mut bytes.as_slice()) {
            Ok(Some(mut out)) => {
                out.dye = out.dye.or(stack.dye);
                out
            }
            _ => stack.clone(),
        }
    }
}

pub fn enchantments(stack: &ItemStack) -> Vec<Enchantment> {
    if stack.item == ENCHANTED_BOOK {
        Tag::of(stack).enchantments(stack.item)
    } else {
        stack.enchantments.clone()
    }
}

pub fn repair_cost(stack: &ItemStack) -> i32 {
    Tag::of(stack).repair_cost()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_round_trip_through_the_slot_format() {
        let sword = ItemStack::new(276, 1, 0);
        let mut tag = Tag::of(&sword);
        tag.set_enchantments(276, &[Enchantment { id: 16, level: 3 }]);
        tag.set_name(Some("Blade"));
        tag.set_repair_cost(3);
        let out = tag.applied(&sword);
        assert_eq!(out.enchantments, [Enchantment { id: 16, level: 3 }]);
        assert_ne!(out.tag_hash, 0);
        let back = Tag::of(&out);
        assert_eq!(back.name(), Some("Blade"));
        assert_eq!(back.repair_cost(), 3);
        let mut cleared = back;
        cleared.set_name(None);
        cleared.set_repair_cost(0);
        cleared.set_enchantments(276, &[]);
        let plain = cleared.applied(&out);
        assert!(plain.raw_tag.is_none());
        assert!(plain.enchantments.is_empty());
        assert_eq!(plain.tag_hash, 0);
    }

    #[test]
    fn books_store_their_enchantments_separately() {
        let book = ItemStack::new(ENCHANTED_BOOK, 1, 0);
        let mut tag = Tag::of(&book);
        tag.set_enchantments(ENCHANTED_BOOK, &[Enchantment { id: 34, level: 2 }]);
        let out = tag.applied(&book);
        assert!(out.enchantments.is_empty());
        assert_eq!(enchantments(&out), [Enchantment { id: 34, level: 2 }]);
    }

    #[test]
    fn untagged_enchantments_survive_a_tag_edit() {
        let mut pick = ItemStack::new(278, 1, 0);
        pick.enchantments = vec![Enchantment { id: 32, level: 4 }];
        let mut tag = Tag::of(&pick);
        tag.set_repair_cost(1);
        assert_eq!(tag.applied(&pick).enchantments, pick.enchantments);
    }

    #[test]
    fn exclusive_groups_do_not_combine() {
        assert!(!compatible(0, 3));
        assert!(compatible(0, 2));
        assert!(!compatible(16, 18));
        assert!(!compatible(33, 35));
        assert!(compatible(32, 34));
        assert!(!compatible(34, 34));
    }

    #[test]
    fn rarity_sets_the_anvil_multiplier() {
        let multiplier = |id, book| lookup(id).map(|info| info.multiplier(book));
        assert_eq!(multiplier(16, false), Some(1));
        assert_eq!(multiplier(34, false), Some(2));
        assert_eq!(multiplier(20, true), Some(2));
        assert_eq!(multiplier(33, false), Some(8));
        assert_eq!(multiplier(0, true), Some(1));
    }

    #[test]
    fn items_accept_their_enchantments() {
        let fits = |id, item| lookup(id).is_some_and(|info| fits_table(info, item));
        assert!(fits(16, 276));
        assert!(!fits(16, 279));
        assert!(lookup(16).is_some_and(|info| fits_anvil(info, 279)));
        assert!(fits(2, 313));
        assert!(!fits(2, 310));
        assert!(fits(34, 261));
        assert!(fits(62, BOOK));
        assert!(!fits(0, 276));
        assert_eq!(enchantability(290), 0);
    }
}
