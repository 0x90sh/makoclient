//! The window of the anvil against the real 1.21.11 server: `traces/1.21.11-anvil/cases.json` has pairs
//! of stacks and names that `tools/server-probe/anvil.py` put into it, with what it asked, gave and
//! left. Its levels and its results come from `mako_world_v774::menu_results`, which the client uses
//! as well.

use mako_protocol::v774::play::serverbound::NameItem;
use mako_world_v774::menu_click::{MODE_SWAP, MODE_THROW};

use super::*;

const BLOCK_IDS: &[u8] = br#"{
    "minecraft:anvil": {"states": [
        {"id": 250, "default": true, "properties": {"facing": "north"}},
        {"id": 251, "properties": {"facing": "east"}}]},
    "minecraft:chipped_anvil": {"states": [
        {"id": 252, "default": true, "properties": {"facing": "north"}},
        {"id": 253, "properties": {"facing": "east"}}]},
    "minecraft:damaged_anvil": {"states": [
        {"id": 254, "default": true, "properties": {"facing": "north"}},
        {"id": 255, "properties": {"facing": "east"}}]}
}"#;
/// All three look east.
const ANVIL: u32 = 251;
const CHIPPED: u32 = 253;
const DAMAGED: u32 = 255;
const USED: i32 = 1030;
const BROKEN: i32 = 1029;
const RESULT: i16 = 2;

/// The game's items with their durability and its enchantments with their rules.
fn anvil_config() -> ServerConfig {
    let mut blocks: Map<String, Value> = serde_json::from_slice(BLOCKS).unwrap();
    blocks.extend(serde_json::from_slice::<Map<String, Value>>(BLOCK_IDS).unwrap());
    let blocks = serde_json::to_vec(&blocks).unwrap();
    let durability = recording("fixtures/item-durability-1211.json");
    let list = recording("traces/1.21.11-crafting/items.json");
    let mut names = Vec::new();
    let listing = list.as_array().unwrap().iter().map(|entry| {
        let name = entry["name"].as_str().unwrap().to_owned();
        names.push(name.clone());
        let mut components = Map::new();
        if let Some(most) = durability[&name].get("max_damage") {
            components.insert("minecraft:max_damage".into(), most.clone());
        }
        if let Some(material) = durability[&name].get("repairable") {
            components.insert("minecraft:repairable".into(), json!({ "items": material }));
        }
        (name, entry["max"].as_i64().unwrap() as i32, components)
    });
    let items = ItemRegistry::from_listing(listing.collect::<Vec<_>>());
    let rules = recording("fixtures/enchantment-rules-1211.json");
    let rules = rules.as_object().unwrap().clone();
    let rules = rules
        .into_iter()
        .map(|(name, rule)| (short(&name).to_owned(), rule));
    ServerConfig {
        data: Some(Arc::new(game_data_with(&names, rules))),
        items: Arc::new(items),
        blocks: Arc::new(BlockRegistry::from_blocks_report(&blocks).unwrap()),
        ..config()
    }
}

/// The enchantments by their numbers.
fn enchantment_names() -> Vec<String> {
    let names = registry_names().remove("minecraft:enchantment").unwrap();
    names.iter().map(|name| short(name).to_owned()).collect()
}

fn whole(value: &Value) -> i32 {
    value.as_i64().unwrap() as i32
}

/// A stack of the recording: `{"item", "n", "damage", "repair_cost", "name", "unbreakable", "ench", "stored"}`.
fn slot_of(seat: &Seat, names: &[String], value: &Value) -> Slot {
    let Some(item) = value["item"].as_str() else {
        return Slot::empty();
    };
    let list = |value: &Value| {
        let list = value.as_array().unwrap().iter();
        list.map(|one| {
            let name = one[0].as_str().unwrap();
            let number = names.iter().position(|known| known == name).unwrap();
            (number as i32, whole(&one[1]))
        })
        .collect::<Vec<_>>()
    };
    let mut added = Vec::new();
    for (key, value) in value.as_object().unwrap() {
        added.extend(match key.as_str() {
            "damage" => Some(DataComponent::Damage(whole(value))),
            "repair_cost" => Some(DataComponent::RepairCost(whole(value))),
            "unbreakable" => Some(DataComponent::Unbreakable),
            "name" => Some(DataComponent::CustomName(Nbt::String(
                value.as_str().unwrap().into(),
            ))),
            "ench" => Some(DataComponent::Enchantments(list(value))),
            "stored" => Some(DataComponent::StoredEnchantments(list(value))),
            _ => None,
        });
    }
    seat.with(item, whole(&value["n"]), added)
}

/// The same stack whatever the order of its components and enchantments.
fn plain(slot: &Slot) -> (i32, i32, Vec<String>) {
    if slot.is_empty() {
        return (0, 0, Vec::new());
    }
    let mut parts: Vec<String> = slot
        .added
        .iter()
        .filter_map(|component| match component {
            DataComponent::Damage(0) | DataComponent::RepairCost(0) => None,
            DataComponent::Enchantments(list) | DataComponent::StoredEnchantments(list) => {
                let mut list = list.clone();
                list.sort_unstable();
                (!list.is_empty()).then(|| format!("{} {list:?}", component.id()))
            }
            other => Some(format!("{other:?}")),
        })
        .collect();
    parts.sort_unstable();
    (slot.item_id, slot.count, parts)
}

impl Seat {
    fn at_an_anvil(block: u32) -> Self {
        Self::with_config(block, anvil_config())
    }

    fn put_in(&mut self, first: Slot, second: Slot) {
        self.put_in_as("survival", first, second);
    }

    /// The mode counts when something is put in, not when it changes afterwards.
    fn put_in_as(&mut self, mode: &str, first: Slot, second: Slot) {
        self.give([(HOTBAR, first), (HOTBAR + 1, second)]);
        self.order(&format!("gamemode {mode} @s"));
        self.click(0, 0, MODE_SWAP);
        self.click(1, 1, MODE_SWAP);
    }

    fn rename(&mut self, name: &str) {
        self.send(&NameItem { name: name.into() });
    }

    fn anvil_block(&mut self) -> u32 {
        let (x, z) = AT;
        let y = self.server.y;
        self.server.state.world.block(x, y, z).unwrap()
    }

    fn sword_and_book(&mut self) {
        let sword = self.stack("iron_sword", 1);
        let sharpness = vec![(33, 5)];
        let book = vec![DataComponent::StoredEnchantments(sharpness)];
        let book = self.with("enchanted_book", 1, book);
        self.put_in(sword, book);
    }

    fn levels_are(&self) -> i32 {
        self.server.session(OWNER).experience().0
    }
}

#[test]
fn an_anvil_opens_like_the_real_one() {
    for block in [ANVIL, CHIPPED, DAMAGED] {
        let mut seat = Seat::at_an_anvil(block);
        seat.open();
        let title = Nbt::String("container.repair".into());
        let title = Nbt::Compound(vec![("translate".into(), title)]);
        let told = [Told::Open(8, title), Told::Content, Told::Number(0, 0)];
        assert_eq!(seat.told, told);
        assert_eq!(seat.slots.len(), 3 + 36);
    }
}

#[test]
fn an_anvil_asks_gives_and_leaves_what_the_real_one_does() {
    let recording = recording("traces/1.21.11-anvil/cases.json");
    let rows = recording["rows"].as_array().unwrap();
    assert!(rows.len() >= 400);
    let names = enchantment_names();
    let mut seat = Seat::at_an_anvil(ANVIL);
    let mut wrong = Vec::new();
    for row in rows {
        let creative = row["creative"] == true;
        let (x, z) = AT;
        let y = seat.server.y;
        seat.server.state.world.set_block(x, y, z, ANVIL);
        // The anvil keeps the name it was sent last, so every case gets a new window.
        seat.open();
        let [first, second, result, left] =
            ["first", "second", "result", "left"].map(|key| slot_of(&seat, &names, &row[key]));
        seat.order("xp set @s 1000 levels");
        let mode = if creative { "creative" } else { "survival" };
        seat.put_in_as(mode, first.clone(), second.clone());
        if let Some(name) = row["name"].as_str() {
            seat.rename(name);
        }
        seat.ask();
        let cost = i32::from(seat.numbers[&0]);
        let gave = seat.slots[2].clone();
        seat.click(RESULT, 2, MODE_SWAP);
        seat.ask();
        let taken = !result.is_empty();
        let rest = if taken {
            [Slot::empty(), left]
        } else {
            [first, second]
        };
        let paid = whole(&row["paid"]);
        let same = cost == whole(&row["cost"])
            && plain(&gave) == plain(&result)
            && seat.slots[..2].iter().map(plain).eq(rest.iter().map(plain))
            && 1000 - seat.levels_are() == paid;
        if !same {
            wrong.push(format!(
                "{row}: asks {cost}, gives {gave:?}, leaves {:?}",
                &seat.slots[..2]
            ));
        }
        seat.close();
        seat.order("clear @s");
    }
    let some = wrong.iter().take(5).cloned().collect::<Vec<_>>().join("\n");
    assert!(
        wrong.is_empty(),
        "{} of {} are different:\n{some}",
        wrong.len(),
        rows.len()
    );
}

#[test]
fn without_enough_levels_nothing_is_taken() {
    for (creative, levels, paid) in [
        (false, 4, None),
        (false, 5, Some(5)),
        (false, 6, Some(5)),
        (true, 0, Some(0)),
        (true, 30, Some(0)),
    ] {
        let mut seat = Seat::at_an_anvil(ANVIL);
        seat.open();
        seat.sword_and_book();
        seat.order(&format!("xp set @s {levels} levels"));
        if creative {
            seat.order("gamemode creative @s");
        }
        seat.ask();
        assert_eq!(seat.numbers[&0], 5);
        assert!(!seat.slots[2].is_empty(), "it is shown all the same");
        seat.told.clear();
        seat.click(RESULT, LEFT, MODE_PICKUP);
        let heard = seat
            .told
            .iter()
            .filter(|told| matches!(told, Told::Event(..)))
            .count();
        seat.ask();
        let what = format!("{levels} levels, creative {creative}");
        assert_eq!(seat.levels_are(), levels - paid.unwrap_or(0), "{what}");
        assert_eq!(seat.cursor.is_empty(), paid.is_none(), "{what}");
        assert_eq!(seat.slots[0].is_empty(), paid.is_some(), "{what}");
        assert_eq!(heard, usize::from(paid.is_some()), "{what}");
    }
}

/// Names as the real server took them (part `rules`).
#[test]
fn names_are_cleaned_and_at_most_fifty_letters_long() {
    let long = |count: usize| "x".repeat(count);
    let cases: [(&str, Option<String>); 9] = [
        ("Mine", Some("Mine".into())),
        (" Mine ", Some(" Mine ".into())),
        ("\u{a7}cMine", Some("cMine".into())),
        ("a\nb\u{7f}c", Some("abc".into())),
        (&long(50), Some(long(50))),
        (&long(51), None),
        (&"\u{1f600}".repeat(25), Some("\u{1f600}".repeat(25))),
        (&"\u{1f600}".repeat(26), None),
        (" \u{a0} ", None),
    ];
    for (typed, name) in cases {
        let mut seat = Seat::at_an_anvil(ANVIL);
        seat.open();
        let stick = seat.stack("stick", 1);
        seat.put_in(stick.clone(), Slot::empty());
        seat.rename(typed);
        seat.ask();
        let named = name.map(|name| Slot {
            added: vec![DataComponent::CustomName(Nbt::String(name))],
            ..stick
        });
        assert_eq!(
            i32::from(seat.numbers[&0]),
            i32::from(named.is_some()),
            "{typed:?}"
        );
        assert_eq!(seat.slots[2], named.unwrap_or_default(), "{typed:?}");
    }
}

/// The name stays in the window when other things are put in.
#[test]
fn the_name_stays_for_the_next_item() {
    let mut seat = Seat::at_an_anvil(ANVIL);
    seat.open();
    let (stick, apple) = (seat.stack("stick", 1), seat.stack("apple", 1));
    seat.put_in(stick, Slot::empty());
    seat.rename("One");
    seat.put_in(apple.clone(), Slot::empty());
    seat.ask();
    let named = Slot {
        added: vec![DataComponent::CustomName(Nbt::String("One".into()))],
        ..apple
    };
    assert_eq!(seat.slots[2], named);
}

/// Each way of taking the result pays once.
#[test]
fn a_result_is_taken_by_every_click() {
    for (button, mode) in [
        (LEFT, MODE_PICKUP),
        (RIGHT, MODE_PICKUP),
        (LEFT, MODE_QUICK_MOVE),
        (2, MODE_SWAP),
        (0, MODE_THROW),
        (1, MODE_THROW),
    ] {
        let mut seat = Seat::at_an_anvil(ANVIL);
        seat.open();
        let sword = seat.with("iron_sword", 1, vec![DataComponent::Damage(200)]);
        let ingots = seat.stack("iron_ingot", 8);
        seat.put_in(sword, ingots);
        seat.order("xp set @s 30 levels");
        seat.click(RESULT, button, mode);
        seat.ask();
        let what = format!("button {button}, mode {mode}");
        assert_eq!(seat.levels_are(), 26, "{what}");
        assert!(
            seat.slots[0].is_empty() && seat.slots[2].is_empty(),
            "{what}"
        );
        assert_eq!(seat.slots[1].count, 4, "{what}");
    }
}

/// Every take may wear the anvil down by one stage. The real one did so 2,176 times
/// in 18,000, whatever the work was (run 53183404110, part `wear`).
#[test]
fn an_anvil_wears_as_often_as_the_real_one() {
    const TAKES: u32 = 4000;
    let mut seat = Seat::at_an_anvil(ANVIL);
    let (x, z) = AT;
    let y = seat.server.y;
    let mut worn = 0;
    for _ in 0..TAKES {
        seat.server.state.world.set_block(x, y, z, ANVIL);
        seat.open();
        let stick = seat.stack("stick", 1);
        seat.put_in(stick, Slot::empty());
        seat.order("xp set @s 30 levels");
        seat.rename("Mine");
        seat.click(RESULT, LEFT, MODE_QUICK_MOVE);
        match seat.anvil_block() {
            ANVIL => {}
            CHIPPED => worn += 1,
            other => panic!("the anvil became {other}"),
        }
        seat.close();
        seat.order("clear @s");
    }
    // Five times the usual spread on both sides.
    let share = f64::from(worn) / f64::from(TAKES);
    assert!((0.094..0.146).contains(&share), "{share}");
}

/// The stages come one after the other and look the same way; the last one leaves nothing, and the
/// window shuts. In Creative Mode an anvil lasts for ever.
#[test]
fn an_anvil_goes_through_its_stages_and_breaks() {
    let (x, z) = AT;
    let mut seat = Seat::at_an_anvil(ANVIL);
    let at = BlockPos {
        x,
        y: seat.server.y,
        z,
    };
    let mut stages = vec![ANVIL];
    for _ in 0..2000 {
        if seat.window == 0 {
            seat.open();
        }
        let stick = seat.stack("stick", 1);
        seat.put_in(stick, Slot::empty());
        seat.order("xp set @s 30 levels");
        seat.rename("Mine");
        seat.told.clear();
        seat.click(RESULT, LEFT, MODE_QUICK_MOVE);
        let now = seat.anvil_block();
        let event = if now == 0 { BROKEN } else { USED };
        assert!(
            seat.told.contains(&Told::Event(event, at)),
            "{:?}",
            seat.told
        );
        if *stages.last().unwrap() != now {
            stages.push(now);
        }
        if now == 0 {
            break;
        }
        seat.order("clear @s");
    }
    assert_eq!(stages, [ANVIL, CHIPPED, DAMAGED, 0]);
    seat.server.state.tick();
    seat.read();
    assert_eq!(seat.window, 0, "the window is shut");

    let mut seat = Seat::at_an_anvil(DAMAGED);
    seat.open();
    for _ in 0..300 {
        let stick = seat.stack("stick", 1);
        seat.put_in_as("creative", stick, Slot::empty());
        seat.rename("Mine");
        seat.click(RESULT, LEFT, MODE_QUICK_MOVE);
        seat.order("clear @s");
        assert_eq!(seat.anvil_block(), DAMAGED);
    }
}
