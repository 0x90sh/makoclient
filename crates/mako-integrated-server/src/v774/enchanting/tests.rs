//! `tools/server-probe/enchant.py` gave the real 1.21.11 server six enchantments of our own in place
//! of the game's and enchanted with them (`own.json`), and set up shelves and stones around a table
//! (`shelves.json`). The player's seed is written down with each, so the answers have to be the same
//! and not only as likely.

use std::fs;
use std::path::PathBuf;

use mako_protocol::v774::configuration::{Registry, RegistryEntry, RegistryTags, TagSet};
use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::slot::DataComponent;
use serde_json::{Value, json};

use super::*;

fn recording(name: &str) -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../mako-difftest/traces/1.21.11-enchanting")
        .join(name);
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

fn whole(value: &Value) -> i32 {
    value.as_i64().unwrap() as i32
}

const ITEMS: [&str; 5] = [
    "minecraft:iron_sword",
    "minecraft:iron_axe",
    "minecraft:book",
    "minecraft:enchanted_book",
    "minecraft:stick",
];

struct Data {
    items: ItemRegistry,
    lookups: RegistryLookups,
    names: Vec<String>,
}

impl Data {
    /// The enchantments as a host reads them from the data files.
    fn of(recording: &Value) -> Self {
        let rules = recording["enchantments"].as_object().unwrap();
        let mut names: Vec<String> = rules.keys().cloned().collect();
        names.sort_unstable();
        let entry = |name: &String| {
            let rule = &rules[name];
            let cost =
                |key: &str| json!({"base": rule[key][0], "per_level_above_first": rule[key][1]});
            let mut file = json!({
                "anvil_cost": 1,
                "weight": rule["weight"], "max_level": rule["max_level"],
                "min_cost": cost("min_cost"), "max_cost": cost("max_cost"),
                "supported_items": ["minecraft:iron_sword", "minecraft:iron_axe"],
            });
            for key in ["exclusive_set", "primary_items"] {
                if let Some(value) = rule.get(key) {
                    file[key] = value.clone();
                }
            }
            RegistryEntry {
                id: format!("minecraft:{name}"),
                data: Nbt::from_json(&file),
            }
        };
        let registry = |id: &str, entries| Registry {
            id: id.into(),
            entries,
        };
        let enchantments = names.iter().map(entry).collect();
        let items = ITEMS.map(|name| RegistryEntry {
            id: name.into(),
            data: None,
        });
        let registries = [
            registry("minecraft:enchantment", enchantments),
            registry("minecraft:item", items.into()),
        ];
        let number = |name: &str| names.iter().position(|known| known == name).unwrap() as i32;
        let table = recording["table"].as_array().unwrap().iter();
        let tags = |registry: &str, tags| RegistryTags {
            registry: registry.into(),
            tags,
        };
        let tag = |name: &str, entries| TagSet {
            name: name.into(),
            entries,
        };
        let tags = [
            tags(
                "minecraft:enchantment",
                vec![
                    tag(
                        "minecraft:in_enchanting_table",
                        table.map(|name| number(name.as_str().unwrap())).collect(),
                    ),
                    tag(
                        "mako:pair",
                        vec![number("often"), number("never_with_often")],
                    ),
                ],
            ),
            tags("minecraft:item", vec![tag("minecraft:axes", vec![1])]),
        ];
        Self {
            items: ItemRegistry::from_listing(
                ITEMS.map(|name| (name.to_owned(), 64, Default::default())),
            ),
            lookups: RegistryLookups::from_registries(&registries, &tags).unwrap(),
            names,
        }
    }

    fn rules(&self) -> Enchanting<'_> {
        Enchanting {
            items: &self.items,
            lookups: &self.lookups,
        }
    }

    fn stack(&self, item: &str, added: Vec<DataComponent>) -> Slot {
        let name = format!("minecraft:{item}");
        Slot {
            count: 1,
            item_id: i32::from(self.items.index(&name).unwrap()),
            added,
            removed: Vec::new(),
        }
    }

    /// A name and a level of the recording.
    fn one(&self, value: &Value) -> Option<(i32, i32)> {
        let name = value[0].as_str()?;
        let number = self.names.iter().position(|known| known == name)?;
        Some((number as i32, whole(&value[1])))
    }
}

#[test]
fn the_same_seed_gives_what_the_real_table_gives() {
    let recording = recording("own.json");
    let data = Data::of(&recording);
    let rows = recording["rows"].as_array().unwrap();
    assert!(rows.len() >= 500);
    let (mut several, mut nothing) = (0, 0);
    for row in rows {
        let [shelves, item, at, seed] = [0, 1, 2, 3].map(|index| whole(&row[index]));
        let item = &recording["items"][item as usize];
        let value = DataComponent::Enchantable(whole(&item[1]));
        let stack = data.stack(item[0].as_str().unwrap(), vec![value]);
        let offers = data.rules().offers(&stack, shelves, seed);
        let real = [0, 1, 2].map(|index| Offer {
            price: whole(&row[4][index]),
            clue: data.one(&row[5][index]),
        });
        assert_eq!(offers, real, "seed {seed}, {shelves} shelves, {item}");
        let price = offers[at as usize].price;
        let mut drawn = match price {
            0 => Vec::new(),
            _ => data.rules().drawn(&stack, at, price, seed),
        };
        drawn.sort_unstable();
        let came = row[6].as_array().unwrap().iter();
        let mut came: Vec<_> = came.map(|one| data.one(one).unwrap()).collect();
        came.sort_unstable();
        assert_eq!(drawn, came, "seed {seed}, row {at} for {price}, {item}");
        several += usize::from(came.len() > 1);
        nothing += usize::from(came.is_empty());
    }
    assert!(
        several > 50 && nothing > 5,
        "{several} with more than one, {nothing} with none"
    );
}

#[test]
fn what_is_enchanted_or_cannot_be_gets_no_offer() {
    let data = Data::of(&recording("own.json"));
    let fresh = DataComponent::Enchantable(10);
    let none = [Offer::default(); 3];
    let offers = |stack: &Slot| data.rules().offers(stack, 15, 7);
    let sword = data.stack("iron_sword", vec![fresh.clone()]);
    assert_eq!(offers(&sword)[2].price, 30);
    let enchanted = DataComponent::Enchantments(vec![(0, 1)]);
    assert_eq!(
        offers(&data.stack("iron_sword", vec![fresh.clone(), enchanted])),
        none
    );
    assert_eq!(offers(&data.stack("iron_sword", vec![])), none);
    assert_eq!(offers(&Slot::empty()), none);
    let without = Slot {
        removed: vec![13],
        ..sword.clone()
    };
    assert_eq!(offers(&without), none);
    // With an empty list of enchantments it is as good as new.
    let empty = DataComponent::Enchantments(Vec::new());
    let emptied = data.stack("iron_sword", vec![fresh.clone(), empty]);
    assert_eq!(offers(&emptied), offers(&sword));
    // Nothing fits on a stick: it has prices, but nothing comes for them.
    let stick = data.stack("stick", vec![fresh]);
    let prices = offers(&stick);
    assert_eq!(
        prices.map(|offer| offer.price),
        offers(&sword).map(|offer| offer.price)
    );
    assert_eq!(prices.map(|offer| offer.clue), [None; 3]);
    assert!(data.rules().drawn(&stick, 2, 30, 7).is_empty());
}

#[test]
fn a_book_becomes_an_enchanted_book_and_keeps_its_name() {
    let data = Data::of(&recording("own.json"));
    let name = DataComponent::CustomName(Nbt::String("Mine".into()));
    let had = DataComponent::StoredEnchantments(vec![(1, 1)]);
    let book = data.stack(
        "book",
        vec![name.clone(), DataComponent::RepairCost(3), had],
    );
    let out = data.rules().enchanted(&book, &[(4, 2)]);
    assert_eq!(out.item_id, data.stack("enchanted_book", vec![]).item_id);
    assert_eq!(out.count, 1);
    assert!(out.added.contains(&name) && out.added.contains(&DataComponent::RepairCost(3)));
    let stored = out.added.iter().find_map(|component| match component {
        DataComponent::StoredEnchantments(list) => Some(list.clone()),
        _ => None,
    });
    let mut stored = stored.unwrap();
    stored.sort_unstable();
    assert_eq!(stored, [(1, 1), (4, 2)]);
    assert_eq!(out.enchantments(), None);

    let sword = data.stack("iron_sword", vec![DataComponent::Damage(9)]);
    let out = data.rules().enchanted(&sword, &[(4, 2), (1, 1)]);
    assert_eq!(out.item_id, sword.item_id);
    assert!(out.added.contains(&DataComponent::Damage(9)));
    assert_eq!(out.enchantments().unwrap().len(), 2);
}

type Place = (i32, i32, i32);

fn place(value: &Value) -> Place {
    (whole(&value[0]), whole(&value[1]), whole(&value[2]))
}

#[test]
fn shelves_count_from_their_places_while_nothing_is_in_between() {
    let recording = recording("shelves.json");
    let count: Vec<Place> = recording["alone"]
        .as_array()
        .unwrap()
        .iter()
        .map(place)
        .collect();
    assert_eq!(count.len(), 32);
    for x in -4..=4 {
        for y in -1..=3 {
            for z in -4..=4 {
                let here = shelves(|dx, dy, dz| (dx, dy, dz) == (x, y, z), |_, _, _| true);
                assert_eq!(here, i32::from(count.contains(&(x, y, z))), "{x} {y} {z}");
            }
        }
    }
    let blocked = recording["blocked"].as_array().unwrap().iter();
    let blocked: Vec<(Place, Place)> = blocked
        .map(|pair| (place(&pair[0]), place(&pair[1])))
        .collect();
    for shelf in &count {
        for x in -2..=2 {
            for y in 0..=2 {
                for z in -2..=2 {
                    let stone = (x, y, z);
                    if stone == (0, 0, 0) || stone == *shelf {
                        continue;
                    }
                    let here = shelves(
                        |dx, dy, dz| (dx, dy, dz) == *shelf,
                        |dx, dy, dz| (dx, dy, dz) != stone,
                    );
                    let real = !blocked.contains(&(*shelf, stone));
                    assert_eq!(here == 1, real, "shelf {shelf:?}, stone {stone:?}");
                }
            }
        }
    }
    for some in [1, 14, 15, 16, 20, 32] {
        let here = shelves(|x, y, z| count[..some].contains(&(x, y, z)), |_, _, _| true);
        assert_eq!(here, some.min(15) as i32);
    }
}
