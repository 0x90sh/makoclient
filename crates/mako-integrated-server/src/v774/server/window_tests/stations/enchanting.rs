//! The window of the enchanting table: what it takes, when its offers change, what it costs. The rules
//! for offers and enchantments are tested without a window in `v774/enchanting/tests.rs`. The world of
//! these tests has the six enchantments of `traces/1.21.11-enchanting/own.json`, which are ours.

use mako_protocol::v774::play::serverbound as play_sb;
use mako_world_v774::menu_click::MODE_SWAP;

use super::*;

const SHELF: u32 = 241;
const ENCHANTING: u32 = 240;
const GRASS: u32 = 242;
const TORCH: u32 = 243;
const HOLDS: &[u8] = br#"{
    "minecraft:enchanting_table": {"states": [{"id": 240, "default": true}]},
    "minecraft:bookshelf": {"states": [{"id": 241, "default": true}]},
    "minecraft:short_grass": {"states": [{"id": 242, "default": true}]},
    "minecraft:torch": {"states": [{"id": 243, "default": true}]}
}"#;
/// The places a shelf counts from, as the probe filled them, one after the other.
fn ring() -> Vec<(i32, i32, i32)> {
    let side = -2..=2;
    let places = (0..=1).flat_map(|y| side.clone().map(move |x| (x, y)));
    places
        .flat_map(|(x, y)| (-2..=2).map(move |z| (x, y, z)))
        .filter(|&(x, _, z): &(i32, i32, i32)| x.abs().max(z.abs()) == 2)
        .collect()
}

const ITEMS: [(&str, i32); 5] = [
    ("iron_sword", 1),
    ("stone_sword", 10),
    ("golden_sword", 23),
    ("iron_axe", 40),
    ("book", 1),
];

/// The registries of a world whose only enchantments are those of the recording. The swords of the
/// recording are one item with different `enchantable`; here they are different items.
fn own_config(recording: &Value) -> ServerConfig {
    let mut config = station_config();
    let mut blocks: Map<String, Value> = serde_json::from_slice(BLOCKS).unwrap();
    blocks.extend(serde_json::from_slice::<Map<String, Value>>(HOLDS).unwrap());
    let report = serde_json::to_vec(&blocks).unwrap();
    config.blocks = Arc::new(BlockRegistry::from_blocks_report(&report).unwrap());

    let more = ["enchanted_book", "lapis_lazuli", "stick", "dirt", "diamond"];
    let plain = more.iter().map(|name| (*name, Map::new()));
    let listing = ITEMS.iter().map(|(name, value)| {
        let value = json!({ "minecraft:enchantable": { "value": value } });
        (*name, value.as_object().unwrap().clone())
    });
    let listing: Vec<_> = listing
        .chain(plain)
        .map(|(name, mut components)| {
            let most = if components.is_empty() || name == "book" {
                64
            } else {
                1
            };
            if name.ends_with("sword") || name.ends_with("axe") {
                components.insert("minecraft:max_damage".into(), json!(250));
            }
            (format!("minecraft:{name}"), most, components)
        })
        .collect();
    let items: Vec<String> = listing.iter().map(|(name, ..)| name.clone()).collect();
    config.items = Arc::new(ItemRegistry::from_listing(listing));

    let mut first: Vec<(u64, &String)> = blocks
        .iter()
        .map(|(name, block)| {
            let states = block["states"].as_array().unwrap().iter();
            (
                states
                    .map(|state| state["id"].as_u64().unwrap())
                    .min()
                    .unwrap(),
                name,
            )
        })
        .collect();
    first.sort_unstable();
    let numbers = first.into_iter().map(|(_, name)| name.clone()).collect();
    config.data = Some(Arc::new(own_data(recording, &items, numbers)));
    config
}

fn own_data(recording: &Value, items: &[String], blocks: Vec<String>) -> GameData {
    let mut names = registry_names();
    let rules = recording["enchantments"].as_object().unwrap();
    names.insert(
        "minecraft:enchantment".into(),
        rules
            .keys()
            .map(|name| format!("minecraft:{name}"))
            .collect(),
    );
    let mut files = HashMap::new();
    let mut add = |path: String, value: Value| {
        files.insert(
            format!("data/minecraft/{path}.json"),
            serde_json::to_vec(&value).unwrap(),
        );
    };
    for (name, rule) in rules {
        let cost = |key: &str| json!({"base": rule[key][0], "per_level_above_first": rule[key][1]});
        let swords = ["iron_sword", "stone_sword", "golden_sword", "iron_axe"];
        let mut file = json!({
            "description": name, "slots": ["any"], "anvil_cost": 1,
            "supported_items": swords.map(|item| format!("minecraft:{item}")),
            "weight": rule["weight"], "max_level": rule["max_level"],
            "min_cost": cost("min_cost"), "max_cost": cost("max_cost"),
        });
        if rule.get("exclusive_set").is_some() {
            file["exclusive_set"] = json!("#minecraft:pair");
        }
        if rule.get("primary_items").is_some() {
            file["primary_items"] = json!("#minecraft:axes");
        }
        add(format!("enchantment/{name}"), file);
    }
    let table = rules.keys().filter(|name| *name != "aside");
    let table: Vec<_> = table.map(|name| format!("minecraft:{name}")).collect();
    let pair = ["minecraft:often", "minecraft:never_with_often"];
    add(
        "tags/enchantment/in_enchanting_table".into(),
        json!({ "values": table }),
    );
    add("tags/enchantment/pair".into(), json!({ "values": pair }));
    add(
        "tags/item/axes".into(),
        json!({ "values": ["minecraft:iron_axe"] }),
    );
    let shelves = json!({ "values": ["minecraft:bookshelf"] });
    add("tags/block/enchantment_power_provider".into(), shelves);
    let open = json!({ "values": ["minecraft:air", "minecraft:short_grass"] });
    add("tags/block/enchantment_power_transmitter".into(), open);
    let built_in = BUILT_IN.map(|registry| match registry {
        "minecraft:item" => items.to_vec(),
        "minecraft:block" => blocks.clone(),
        REGISTRY_ENTITY_TYPE => EntityIds::own_names().map(str::to_owned).collect(),
        _ => vec!["minecraft:one".to_owned()],
    });
    GameData::read(&paths_of(&names), &files, &built_in).unwrap()
}

const ITEM: i16 = 0;
const LAPIS: i16 = 1;
/// Number 3 of the window: the last 16 bits of the seed.
const SEED: i16 = 3;

/// A player at a table with this many shelves around it, in the order of [`ring`].
fn at_a_table(shelves: usize) -> Seat {
    let recording = recording("traces/1.21.11-enchanting/own.json");
    let mut seat = Seat::with_config(ENCHANTING, own_config(&recording));
    let (x, z) = AT;
    let y = seat.server.y;
    let places =
        (0..=1).flat_map(|dy| (-2..=2).flat_map(move |dx| (-2..=2).map(move |dz| (dx, dy, dz))));
    let shelved = &ring()[..shelves];
    for (dx, dy, dz) in places.filter(|&place| place != (0, 0, 0)) {
        let block = if shelved.contains(&(dx, dy, dz)) {
            SHELF
        } else {
            0
        };
        seat.server
            .state
            .world
            .set_block(x + dx, y + dy, z + dz, block);
    }
    seat
}

/// Puts a block into the eight places around the table, on both heights.
fn between(seat: &mut Seat, block: u32) {
    let (x, z) = AT;
    let y = seat.server.y;
    for dy in 0..=1 {
        for (dx, dz) in [
            (-1, -1),
            (-1, 0),
            (-1, 1),
            (0, -1),
            (0, 1),
            (1, -1),
            (1, 0),
            (1, 1),
        ] {
            seat.server
                .state
                .world
                .set_block(x + dx, y + dy, z + dz, block);
        }
    }
}

impl Seat {
    /// The first slots of the hotbar change places with the item and the lapis.
    fn lay(&mut self, item: Slot, lapis: i32) {
        let lapis = match lapis {
            0 => Slot::empty(),
            count => self.stack("lapis_lazuli", count),
        };
        self.give([(HOTBAR, item), (HOTBAR + 1, lapis)]);
        self.click(ITEM, 0, MODE_SWAP);
        self.click(LAPIS, 1, MODE_SWAP);
        self.ask();
    }

    fn press_row(&mut self, button: i8) {
        let container_id = self.window;
        self.send(&play_sb::ContainerButtonClick {
            container_id,
            button,
        });
    }

    fn prices(&self) -> [i16; 3] {
        [0, 1, 2].map(|row| self.numbers[&row])
    }

    fn all_numbers(&self) -> Vec<i16> {
        self.numbers.values().copied().collect()
    }

    fn levels(&mut self, levels: i32) {
        self.order(&format!("xp set @s {levels} levels"));
    }

    fn level(&self) -> i32 {
        self.server.session(OWNER).experience().0
    }
}

fn enchanted(slot: &Slot) -> usize {
    let stored = slot.added.iter().find_map(|component| match component {
        DataComponent::StoredEnchantments(list) => Some(list.len()),
        _ => None,
    });
    stored
        .or_else(|| Some(slot.enchantments()?.len()))
        .unwrap_or(0)
}

#[test]
fn a_table_opens_without_offers() {
    let mut seat = at_a_table(15);
    seat.open();
    let title = vec![("translate".into(), Nbt::String("container.enchant".into()))];
    let mut told = vec![Told::Open(13, Nbt::Compound(title)), Told::Content];
    // The seed of a new player is 0 until the first enchantment.
    let numbers = [0, 0, 0, 0, -1, -1, -1, -1, -1, -1];
    told.extend(
        (0..)
            .zip(numbers)
            .map(|(index, value)| Told::Number(index, value)),
    );
    assert_eq!(seat.told, told);
    assert_eq!(seat.slots.len(), 2 + 36);
}

#[test]
fn the_offers_follow_the_shelves_and_what_lies_between() {
    for (shelves, block, least, most) in [
        (0, 0, 1, 8),
        (15, 0, 30, 30),
        (32, 0, 30, 30),
        (15, GRASS, 30, 30),
        (32, TORCH, 1, 8),
    ] {
        let mut seat = at_a_table(shelves);
        between(&mut seat, block);
        seat.open();
        let sword = seat.stack("golden_sword", 1);
        seat.lay(sword, 0);
        let bottom = seat.prices()[2];
        // With a price below 3 the last row has no offer.
        let fits = (least..=most).contains(&bottom) || least == 1 && bottom == 0;
        assert!(fits, "{shelves} shelves with {block} between: {bottom}");
    }
}

/// Shelves are counted when something in the window changes, not when one is placed.
#[test]
fn a_new_shelf_counts_when_the_window_changes() {
    let mut seat = at_a_table(0);
    seat.open();
    let sword = seat.stack("golden_sword", 1);
    seat.lay(sword, 1);
    assert!(seat.prices()[2] <= 8);
    let (x, z) = AT;
    for (dx, dy, dz) in &ring()[..15] {
        let y = seat.server.y;
        seat.server
            .state
            .world
            .set_block(x + dx, y + dy, z + dz, SHELF);
    }
    seat.ask();
    assert!(seat.prices()[2] <= 8);
    seat.click(LAPIS, LEFT, MODE_PICKUP);
    seat.ask();
    assert_eq!(seat.prices()[2], 30);
}

#[test]
fn the_offers_stay_until_something_is_enchanted() {
    let mut seat = at_a_table(15);
    seat.open();
    let (sword, axe) = (seat.stack("golden_sword", 1), seat.stack("iron_axe", 1));
    seat.lay(sword.clone(), 3);
    let first = seat.all_numbers();
    seat.lay(axe, 3);
    assert_eq!(
        seat.prices()[..],
        first[..3],
        "the prices don't depend on the item"
    );
    seat.close();
    seat.open();
    seat.lay(sword.clone(), 3);
    assert_eq!(seat.all_numbers(), first);
    seat.levels(60);
    seat.press_row(2);
    seat.ask();
    assert!(enchanted(&seat.slots[0]) > 0);
    assert_eq!(seat.prices(), [0; 3]);
    assert_ne!(seat.numbers[&SEED], first[3]);
    let second = seat.numbers[&SEED];
    seat.lay(sword, 3);
    assert_eq!(seat.numbers[&SEED], second);
}

/// One try: item and lapis in, levels set, the button pressed.
struct Try {
    creative: bool,
    /// Levels above the price of the row (survival) or in all.
    spare: i32,
    lapis: i32,
    row: i8,
    /// Levels and lapis that are gone afterwards; `None` if nothing happens.
    paid: Option<(i32, i32)>,
}

/// As the real server answered in run 53178996359, part `survival`: a row asks for the levels it
/// shows and takes one, two or three of them and as much lapis.
#[test]
fn a_row_takes_its_lapis_and_its_levels() {
    let t = |creative, spare, lapis, row, paid| Try {
        creative,
        spare,
        lapis,
        row,
        paid,
    };
    let mut tries = Vec::new();
    for row in 0..3 {
        let cost = i32::from(row) + 1;
        tries.extend([
            t(false, 20, 10, row, Some((cost, cost))),
            t(false, 20, cost, row, Some((cost, cost))),
            t(false, 20, cost - 1, row, None),
            t(false, -1, 10, row, None),
            t(false, 0, 10, row, Some((cost, cost))),
            // In Creative Mode nothing is needed, but the levels go down all the same.
            t(true, 20, 10, row, Some((cost, 0))),
            t(true, 20, 0, row, Some((cost, 0))),
            t(true, -100, 0, row, Some((0, 0))),
        ]);
    }
    for row in [3, 4, 100, -1] {
        tries.push(t(false, 20, 10, row, None));
    }
    for one in tries {
        let mut seat = at_a_table(15);
        seat.open();
        let sword = seat.stack("golden_sword", 1);
        seat.lay(sword, one.lapis);
        let price = match one.row {
            row @ 0..3 => i32::from(seat.prices()[row as usize]),
            _ => 30,
        };
        assert!(price > 0);
        let levels = (price + one.spare).max(0);
        seat.levels(levels);
        if one.creative {
            seat.order("gamemode creative @s");
        }
        let before = seat.all_numbers();
        seat.told.clear();
        seat.press_row(one.row);
        let sounds: Vec<Told> = seat
            .told
            .drain(..)
            .filter(|told| matches!(told, Told::Sound { .. }))
            .collect();
        seat.ask();
        let Try {
            creative,
            lapis,
            row,
            ..
        } = one;
        let what = format!("row {row}, {levels} levels, {lapis} lapis, creative {creative}");
        let Some((paid, used)) = one.paid else {
            assert_eq!(seat.level(), levels, "{what}");
            assert_eq!(seat.all_numbers(), before, "{what}");
            assert_eq!(enchanted(&seat.slots[0]), 0, "{what}");
            assert_eq!(seat.slots[1].count.max(0), lapis, "{what}");
            assert!(sounds.is_empty(), "{what}");
            continue;
        };
        assert_eq!(seat.level(), levels - paid, "{what}");
        assert!(enchanted(&seat.slots[0]) > 0, "{what}");
        assert_eq!(seat.slots[1].count.max(0), lapis - used, "{what}");
        assert_eq!(
            seat.prices(),
            [0; 3],
            "an enchanted item has no offers: {what}"
        );
        let [
            Told::Sound {
                name,
                category,
                volume,
                pitch,
                ..
            },
        ] = &sounds[..]
        else {
            panic!("{what}: {sounds:?}");
        };
        assert!(name.ends_with("block.enchantment_table.use"), "{name}");
        assert_eq!((*category, *volume), (4, 1.0));
        assert!((0.9..1.0).contains(pitch), "{pitch}");
    }
}

/// The bar between two levels stays as full as it was.
#[test]
fn the_points_between_two_levels_stay() {
    let mut seat = at_a_table(15);
    seat.open();
    let sword = seat.stack("golden_sword", 1);
    seat.lay(sword, 3);
    seat.levels(60);
    seat.order("xp set @s 191 points");
    seat.press_row(2);
    // Half of the 382 points of level 60, half of the 355 of level 57.
    let (level, points) = seat.server.session(OWNER).experience();
    assert_eq!(level, 57);
    assert!((177..=178).contains(&points), "{points}");
}

#[test]
fn a_second_table_has_the_same_offers() {
    let mut seat = at_a_table(15);
    let (x, z) = AT;
    let y = seat.server.y;
    seat.open();
    let book = seat.stack("book", 1);
    seat.lay(book.clone(), 3);
    let first = seat.all_numbers();
    seat.close();
    let (x2, z2) = (x, z - 4);
    for (dx, dy, dz) in &ring()[..15] {
        seat.server
            .state
            .world
            .set_block(x2 + dx, y + dy, z2 + dz, SHELF);
    }
    seat.server.state.world.set_block(x2, y, z2, ENCHANTING);
    for (dx, dz) in [
        (-1, -1),
        (-1, 0),
        (-1, 1),
        (0, -1),
        (0, 1),
        (1, -1),
        (1, 0),
        (1, 1),
    ] {
        for dy in 0..=1 {
            seat.server
                .state
                .world
                .set_block(x2 + dx, y + dy, z2 + dz, 0);
        }
    }
    seat.send(&use_on(x2, y, z2));
    assert_ne!(seat.window, 0);
    seat.lay(book, 3);
    assert_eq!(seat.all_numbers(), first);
}

/// The owner leaves and comes back.
fn join_again(seat: &mut Seat) {
    seat.server.state.handle(Inbound::Close(OWNER));
    let (tx, owner) = crossbeam_channel::unbounded();
    let outlet = Outlet::new(tx, None);
    seat.server.state.handle(Inbound::Open(OWNER, outlet, None));
    seat.server.owner = owner;
    seat.server.join(OWNER, "Owner", 7);
    seat.window = 0;
    seat.read();
}

/// Run 53178996359, part `seeds`: a new player has the seed 0 until something is enchanted. One who
/// joins with 0 gets another, every other seed stays.
#[test]
fn the_seed_is_saved_with_the_player() {
    let temp = tempfile::tempdir().unwrap();
    let saves = SavesV774::new(Some(temp.path().join("saves")));
    let (folder, _) = saves
        .create("Test", 0, GameMode::Survival, WorldTypeV774::Flat, now_ms())
        .unwrap();
    let mut seat = at_a_table(15);
    let config = seat.server.state.config.clone();
    let target = saves.open_locked(&folder, config.blocks.clone(), config.items.clone());
    seat.server.state.save = Some(target.unwrap());
    let look = |seat: &mut Seat| {
        seat.open();
        let sword = seat.stack("golden_sword", 1);
        seat.lay(sword, 3);
        seat.all_numbers()
    };
    assert_eq!(look(&mut seat)[3], 0);
    join_again(&mut seat);
    let second = look(&mut seat);
    assert_ne!(second[3], 0);
    join_again(&mut seat);
    assert_eq!(look(&mut seat), second);
    seat.levels(60);
    seat.press_row(0);
    seat.close();
    let third = look(&mut seat);
    assert_ne!(third[3], second[3]);
    join_again(&mut seat);
    assert_eq!(look(&mut seat), third);
}

/// Every player draws seeds of their own, and not the same ones after each start of the world.
#[test]
fn two_worlds_do_not_give_the_same_seeds() {
    let drawn = || {
        let mut seat = at_a_table(15);
        seat.open();
        (0..4)
            .map(|_| {
                let sword = seat.stack("golden_sword", 1);
                seat.lay(sword, 3);
                seat.levels(60);
                seat.press_row(0);
                seat.ask();
                seat.numbers[&SEED]
            })
            .collect::<Vec<_>>()
    };
    let first = drawn();
    assert!(first.iter().any(|&seed| seed != 0));
    assert_ne!(first, drawn());
}
