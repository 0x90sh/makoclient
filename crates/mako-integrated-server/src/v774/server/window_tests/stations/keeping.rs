//! Nothing that lies at a station or is clicked there gets lost or doubled.

use mako_protocol::v774::play::serverbound::{ContainerButtonClick, NameItem};
use mako_world_v774::menu_click::MODE_QUICK_CRAFT;
use mako_world_v774::menu_results::banner_layers;

use super::super::super::super::guests::Guest as Known;
use super::super::super::super::items::Rng;
use super::super::super::hostile_tests::Guest;
use super::anvil::{RESULT, USED};
use super::enchanting::at_a_table;
use super::*;

const GUEST: u64 = 2;
const ROUNDS: usize = 12;
const CLICKS: usize = 150;
const NOWHERE: i16 = -999;
/// The buttons that begin a drag with the left button, add a slot and end it.
const DRAG: [i8; 3] = [0, 1, 2];
const NAMES: [&str; 5] = [
    "",
    "Mine",
    "Yours",
    "\u{a7}cMine",
    "a name that is longer than the fifty letters an anvil takes",
];

/// What is made of something is worth as much as that, so the sum only changes when something is
/// lost or doubled.
fn worth(seat: &Seat, stack: &Slot) -> i64 {
    let config = &seat.server.state.config;
    let map = |id| {
        let maps = config.maps.lock().unwrap();
        let locked = if maps.is_locked(id) { 1_000 } else { 0 };
        1_000_000 + i64::from(maps.scale(id).unwrap()) + locked
    };
    let item = config.items.name(stack.item_id as u16).unwrap();
    let one = match short(item) {
        "stone" | "andesite" | "copper_block" | "oak_planks" => 4,
        "stone_button" | "oak_button" | "stone_brick_stairs" | "chiseled_stone_bricks" => 4,
        "stone_slab" | "stone_brick_slab" | "andesite_slab" => 2,
        "copper_grate" | "chiseled_copper" => 1,
        "netherite_upgrade_smithing_template" => 1_000,
        "diamond_sword" => 1_000_000,
        "netherite_ingot" => 1_000_000_000,
        "netherite_sword" => 1_001_001_000,
        "iron_sword" => SWORD,
        "enchanted_book" | "book" => 1,
        "golden_sword" | "iron_axe" => SWORD,
        "iron_ingot" => 1_000_000,
        "lapis_lazuli" => LAPIS,
        // A dye is in the banner afterwards.
        "red_dye" | "blue_dye" => 1,
        "white_banner" => 1_000_000 + banner_layers(stack) as i64,
        "creeper_banner_pattern" => 1_000_000_000,
        // So are paper and glass in a map. The empty one only comes to the map 0.
        "paper" => 1,
        "glass_pane" => 1_000,
        "map" => map(0),
        "filled_map" => match stack.added.first() {
            Some(&DataComponent::MapId(id)) => map(id),
            _ => panic!("{stack:?} has no number"),
        },
        other => panic!("{other} has no worth"),
    };
    one * i64::from(stack.count)
}

const SWORD: i64 = 1_000;
const LAPIS: i64 = 1_000_000;
/// `min_cost` of Sharpness III.
const SHARPNESS_COST: i32 = 23;

/// The largest stack of an item for the random play.
fn some(seat: &Seat, item: &str) -> Slot {
    let sharp = vec![(33, 3)];
    let (most, added) = match item {
        "diamond_sword" | "golden_sword" => (1, vec![]),
        "iron_sword" => (1, vec![DataComponent::Enchantments(sharp)]),
        "iron_axe" => (1, vec![DataComponent::Damage(200)]),
        "enchanted_book" => (1, vec![DataComponent::StoredEnchantments(sharp)]),
        "white_banner" => (16, vec![]),
        "filled_map" => (64, vec![DataComponent::MapId(0)]),
        _ => (64, vec![]),
    };
    seat.with(item, most, added)
}

/// The worth of all there is: at the player, on the cursor, at the station but for its result, and
/// on the ground.
fn everything(seat: &Seat, own: usize, result: usize) -> i64 {
    let inventory = seat.server.session(OWNER).inventory();
    // The own menu has the grid and its result before the armour.
    let (own, result) = if seat.window == 0 {
        (5, 0)
    } else {
        (own, result)
    };
    let put_in = (0..own).filter(|&slot| slot != result);
    let put_in = put_in.map(|slot| &seat.slots[slot]);
    let carried = inventory.player_slots[5..].iter();
    let ground = seat.server.state.items.iter().map(|item| &item.stack);
    let all = carried.chain([&inventory.cursor]).chain(put_in);
    all.chain(ground)
        .filter(|slot| !slot.is_empty())
        .map(|slot| {
            assert!(slot.count > 0);
            worth(seat, slot)
        })
        .sum()
}

/// The points the player has and those that lie around.
fn experience(seat: &Seat) -> i32 {
    seat.server.session(OWNER).experience_total() + seat.server.state.mobs.orb_points()
}

/// The player and the window before a click.
struct Before {
    slots: Vec<Slot>,
    price: i32,
    experience: i32,
    level: i32,
}

impl Before {
    fn of(seat: &Seat) -> Self {
        Self {
            slots: seat.slots.clone(),
            price: seat.numbers.get(&0).copied().unwrap_or_default().into(),
            experience: experience(seat),
            level: seat.server.session(OWNER).experience().0,
        }
    }
}

/// The worth that the last click used up for good. Checks that the player got or paid the
/// experience for it, and none without it.
fn used_up(before: &Before, seat: &Seat, what: &str) -> i64 {
    let now = Before::of(seat);
    let points = now.experience - before.experience;
    let paid = before.level - now.level;
    let told = |wanted: &dyn Fn(&Told) -> bool| seat.told.iter().any(wanted);
    // Of two swords the grindstone makes one, and the enchantments of both become experience.
    if told(&|told| matches!(told, Told::Event(1042, _))) {
        let inputs = before.slots[..2].iter().filter(|slot| !slot.is_empty());
        let enchanted = inputs.clone().filter(|slot| !slot.added.is_empty()).count();
        let cost = SHARPNESS_COST * enchanted as i32;
        let half = cost / 2 + cost % 2;
        let range = half..=(2 * half - 1).max(0);
        assert!(range.contains(&points), "{what}: {points} points");
        return if inputs.count() == 2 { SWORD } else { 0 };
    }
    // An enchantment takes as much lapis as levels.
    let enchants = "minecraft:block.enchantment_table.use";
    if told(&|told| matches!(told, Told::Sound { name, .. } if name == enchants)) {
        assert!((1..=3).contains(&paid), "{what}: {paid} levels");
        return i64::from(paid) * LAPIS;
    }
    // An anvil takes its price, the first item and what it needs of the second.
    if told(&|told| matches!(told, Told::Event(USED, _))) {
        assert_eq!(paid, before.price, "{what}");
        assert!(now.slots[0].is_empty(), "{what}");
        let second = [&before.slots[1], &now.slots[1]].map(|slot| match slot.is_empty() {
            true => 0,
            false => worth(seat, slot),
        });
        assert!(second[1] <= second[0], "{what}");
        return second[0] - second[1];
    }
    assert_eq!((points, paid), (0, 0), "{what}");
    0
}

/// Every kind of click with many buttons on any slot, also on ones that are not there, buttons of the
/// window, old state numbers and wrong claims about what changed.
#[test]
fn random_clicks_neither_lose_nor_double_anything() {
    let cut = ["stone", "andesite", "copper_block", "stone_slab"];
    let smithed = [
        "netherite_upgrade_smithing_template",
        "diamond_sword",
        "netherite_ingot",
        "stone",
    ];
    let crafted = ["stone", "oak_planks", "andesite", "stone_slab"];
    let ground = ["iron_sword", "iron_sword", "enchanted_book", "stone"];
    let woven = [
        "white_banner",
        "red_dye",
        "blue_dye",
        "creeper_banner_pattern",
    ];
    let changed = ["filled_map", "paper", "glass_pane", "stone"];
    let copied = ["filled_map", "map", "filled_map", "stone"];
    let enchanted = ["golden_sword", "book", "lapis_lazuli", "lapis_lazuli"];
    let mended = ["iron_axe", "iron_axe", "iron_ingot", "enchanted_book"];
    for (block, own, result, items) in [
        (STONECUTTER, 2, 1, cut),
        (SMITHING, 4, 3, smithed),
        (CRAFTING_TABLE, 10, 0, crafted),
        (GRINDSTONE, 3, 2, ground),
        (LOOM, 4, 3, woven),
        (CARTOGRAPHY, 3, 2, changed),
        (CARTOGRAPHY, 3, 2, copied),
        // It has no result.
        (ENCHANTING, 2, 2, enchanted),
        (ANVIL, 3, 2, mended),
    ] {
        let mut seat = match block {
            ENCHANTING => at_a_table(15),
            ANVIL => Seat::at_an_anvil(ANVIL),
            _ => Seat::at(block),
        };
        // The map 0.
        seat.server.state.config.maps.lock().unwrap().zoom_out(-1);
        let mut rng = Rng::new(block.into());
        let mut below = move |end: usize| (rng.unit() * end as f64) as usize;
        for round in 0..ROUNDS {
            seat.close();
            seat.order("clear @s");
            seat.server.state.items = ItemEntities::new();
            collect_orbs(&mut seat);
            // Every other round the inventory is full.
            let most = if round % 2 == 0 {
                9
            } else {
                OFF_HAND - FIRST_OWN + 1
            };
            let mut stacks = Vec::new();
            for slot in FIRST_OWN..FIRST_OWN + most {
                let mut stack = some(&seat, items[below(items.len())]);
                stack.count = 1 + below(stack.count as usize) as i32;
                stacks.push((slot, stack));
            }
            seat.give(stacks);
            seat.order("xp set @s 60 levels");
            seat.open();
            seat.ask();
            let mut all = everything(&seat, own, result);
            for step in 0..CLICKS {
                if block == ANVIL {
                    // It would break.
                    let (x, z) = AT;
                    let y = seat.server.y;
                    seat.server.state.world.set_block(x, y, z, ANVIL);
                }
                let before = Before::of(&seat);
                seat.told.clear();
                let what = match below(20) {
                    0 => {
                        let button = below(9) as i8 - 2;
                        let container_id = seat.window;
                        seat.send(&ContainerButtonClick {
                            container_id,
                            button,
                        });
                        format!("button {button}")
                    }
                    1 if seat.window != 0 => {
                        seat.close();
                        "close".into()
                    }
                    2 => {
                        seat.open();
                        "open".into()
                    }
                    3 => {
                        let name = NAMES[below(NAMES.len())];
                        seat.send(&NameItem { name: name.into() });
                        format!("name {name}")
                    }
                    _ => {
                        let slot = match below(12) {
                            0 => NOWHERE,
                            1 => result as i16,
                            2..5 => below(own) as i16,
                            _ => below(own + 40) as i16 - 1,
                        };
                        let claims = [0, result as i16, 45, 46, -1, 300];
                        let click = ent_sb::ContainerClick {
                            container_id: seat.window,
                            state_id: seat.state - i32::from(below(6) == 0),
                            slot,
                            button: [0, 0, 0, 1, 1, 2, 4, 5, 6, 40][below(10)],
                            mode: below(8) as i32,
                            changed_slots: claims.map(|slot| (slot, None)).into(),
                            cursor: None,
                        };
                        seat.send(&click);
                        format!("{click:?}")
                    }
                };
                let what = format!("{block}, round {round}, step {step}: {what}");
                // What the player was told unasked is all there is to know.
                let (slots, cursor) = (seat.slots.clone(), seat.cursor.clone());
                let numbers = seat.numbers.clone();
                seat.ask();
                assert_eq!(seat.slots, slots, "{what}");
                assert_eq!(seat.cursor, cursor, "{what}");
                assert_eq!(seat.numbers, numbers, "{what}");
                all -= used_up(&before, &seat, &what);
                assert_eq!(everything(&seat, own, result), all, "{what}");
            }
        }
    }
}

/// Waits until the player has every orb.
fn collect_orbs(seat: &mut Seat) {
    for _ in 0..400 {
        if seat.server.state.mobs.orb_count() == 0 {
            break;
        }
        seat.server.state.tick();
    }
    assert_eq!(seat.server.state.mobs.orb_count(), 0);
    seat.read();
}

/// How many there are of each item.
fn sums(stacks: impl IntoIterator<Item = (String, i64)>) -> BTreeMap<String, i64> {
    let mut sums = BTreeMap::new();
    for (item, count) in stacks {
        *sums.entry(item).or_default() += count;
    }
    sums
}

fn named(seat: &Seat, stacks: &[Slot]) -> Vec<(String, i64)> {
    let items = &seat.server.state.config.items;
    let name = |slot: &Slot| items.name(slot.item_id as u16).unwrap().to_owned();
    let stacks = stacks.iter();
    stacks
        .map(|slot| (name(slot), i64::from(slot.count)))
        .collect()
}

fn fill_up(seat: &mut Seat) -> Vec<Slot> {
    let dirt = vec![seat.stack("dirt", 64); OFF_HAND - FIRST_OWN];
    seat.give((FIRST_OWN..).zip(dirt.iter().cloned()));
    dirt
}

#[test]
fn who_dies_at_a_station_drops_what_lies_in_it() {
    for (block, _, _, own, _) in WINDOWS {
        for full in [false, true] {
            let (mut seat, mut all) = filled(block, own);
            if full {
                all.extend(fill_up(&mut seat));
            }
            let window = seat.window;
            seat.order("kill @s");
            let dropped = sums(seat.on_the_ground());
            assert_eq!(dropped, sums(named(&seat, &all)), "{block}, full {full}");
            // The client may still click in it and close it.
            seat.window = window;
            seat.click(0, LEFT, MODE_QUICK_MOVE);
            seat.close();
            seat.send(&ClientCommand {
                action: PERFORM_RESPAWN,
            });
            assert!(hotbar_of(&mut seat).is_empty());
            assert_eq!(sums(seat.on_the_ground()), dropped);
        }
    }
}

#[test]
fn what_lies_at_a_station_is_saved_when_the_player_leaves() {
    for (block, _, _, own, _) in WINDOWS {
        for (full, shutdown) in [(false, false), (false, true), (true, false), (true, true)] {
            let temp = tempfile::tempdir().unwrap();
            let saves = SavesV774::new(Some(temp.path().join("saves")));
            let (folder, _) = saves
                .create("Test", 0, GameMode::Survival, WorldTypeV774::Flat, now_ms())
                .unwrap();
            let (mut seat, mut all) = filled(block, own);
            let config = seat.server.state.config.clone();
            let open = || {
                let (blocks, items) = (config.blocks.clone(), config.items.clone());
                saves.open_locked(&folder, blocks, items).unwrap()
            };
            seat.server.state.save = Some(open());
            if full {
                all.extend(fill_up(&mut seat));
            }
            let wanted = sums(named(&seat, &all));
            let file = seat.server.session(OWNER).file();
            seat.server.state.handle(if shutdown {
                Inbound::Shutdown
            } else {
                Inbound::Close(OWNER)
            });
            assert!(seat.server.state.save_error.is_none());
            drop(seat);

            let saved = open();
            let inventory = saved.load_player(file).unwrap().unwrap().inventory;
            let carried = inventory.iter().map(|slot| &slot.stack);
            let ground = saved.item_entities.iter().map(|item| &item.stack);
            assert_eq!(saved.item_entities.is_empty(), !full);
            let kept = carried.chain(ground);
            let kept = sums(kept.map(|stack| (stack.item.clone(), stack.count)));
            assert_eq!(kept, wanted, "{block}, full {full}, shutdown {shutdown}");
        }
    }
}

/// Each has a window of their own (scene `two`), and both shut when the block goes away.
#[test]
fn two_players_at_a_station_do_not_share_it() {
    let shown = |guest: &Guest| {
        let content = guest.rx.try_iter();
        let content = content.filter_map(|p| ContainerSetContent::decode(&p).ok());
        content.last().unwrap()
    };
    let (x, z) = AT;
    for (block, _, _, own, _) in WINDOWS {
        let (mut seat, back) = filled(block, own);
        let (slots, y) = (seat.slots.clone(), seat.server.y);
        let known = Known::new("Guest".into(), None);
        let server = &mut seat.server;
        let guest = server.guest_known(known, GUEST, PlayerMode::Survival, false);
        seat.order(&format!("tp Guest 1.5 {y} 0.5"));
        seat.order("clear Guest");
        seat.server.send(GUEST, &use_on(x, y, z));
        let content = shown(&guest);
        assert_eq!(content.items.len(), own + 36);
        assert!(content.items.iter().all(Slot::is_empty), "{block}");
        let click = ContainerClick {
            container_id: content.container_id,
            state_id: content.state_id,
            slot: 0,
            button: LEFT,
            mode: MODE_QUICK_MOVE,
            changed_slots: vec![(0, None)],
            cursor: None,
        };
        seat.server.send(GUEST, &click);
        seat.ask();
        assert_eq!(seat.slots, slots, "{block}");

        seat.order(&format!("setblock {x} {y} {z} air"));
        let content = shown(&guest);
        assert_eq!(content.container_id, 0);
        assert!(content.items.iter().all(Slot::is_empty), "{block}");
        assert_eq!(hotbar_of(&mut seat), back, "{block}");
    }
}

/// An anvil that gets worse stays open. When it breaks, both players have their things back.
#[test]
fn nobody_loses_anything_when_an_anvil_breaks() {
    let mut seat = Seat::at_an_anvil(ANVIL);
    let (x, z) = AT;
    let y = seat.server.y;
    let known = Known::new("Guest".into(), None);
    let server = &mut seat.server;
    let guest = server.guest_known(known, GUEST, PlayerMode::Survival, false);
    seat.order(&format!("tp Guest 1.5 {y} 0.5"));
    seat.order("clear Guest");
    seat.order("give Guest iron_ingot 3");
    seat.server.send(GUEST, &use_on(x, y, z));
    let last = |guest: &Guest| {
        let content = guest.rx.try_iter();
        let content = content.filter_map(|p| ContainerSetContent::decode(&p).ok());
        content.last()
    };
    let ingots = seat.stack("iron_ingot", 3);
    let content = last(&guest).unwrap();
    let held = content.items.iter().position(|slot| *slot == ingots);
    let click = ContainerClick {
        container_id: content.container_id,
        state_id: content.state_id,
        slot: held.unwrap() as i16,
        button: LEFT,
        mode: MODE_QUICK_MOVE,
        changed_slots: Vec::new(),
        cursor: None,
    };
    seat.server.send(GUEST, &click);

    let (mut worse, mut broke) = (0, false);
    for _ in 0..2_000 {
        seat.open();
        let before = seat.anvil_block();
        let sword = seat.with("iron_sword", 1, vec![DataComponent::Damage(200)]);
        let more = seat.stack("iron_ingot", 8);
        seat.put_in(sword, more);
        seat.order("xp set @s 30 levels");
        seat.click(RESULT, LEFT, MODE_PICKUP);
        let now = seat.anvil_block();
        broke = now == 0;
        if broke {
            break;
        }
        worse += usize::from(now != before);
        seat.ask();
        assert_ne!(seat.window, 0, "the anvil {before} became {now}");
        assert_eq!((seat.cursor.count, seat.slots[1].count), (1, 4));
        seat.close();
        seat.order("clear @s");
    }
    assert_eq!((worse, broke), (2, true));
    let back = hotbar_of(&mut seat);
    let back: Vec<_> = named(&seat, &back);
    let (sword, ingot) = ("minecraft:iron_sword", "minecraft:iron_ingot");
    assert_eq!(back, [(sword.to_owned(), 1), (ingot.to_owned(), 4)]);
    assert!(seat.on_the_ground().is_empty());
    let content = last(&guest).unwrap();
    assert_eq!(content.container_id, 0);
    let back = content.items.iter().filter(|slot| !slot.is_empty());
    assert_eq!(back.collect::<Vec<_>>(), [&ingots]);
}

/// The own menu has more slots than a station.
#[test]
fn a_drag_ends_with_the_window_it_began_in() {
    for block in [STONECUTTER, CRAFTING_TABLE] {
        let mut seat = Seat::at(block);
        let stone = seat.stack("stone", 5);
        seat.give([(HOTBAR, stone.clone())]);
        seat.click(HOTBAR as i16, LEFT, MODE_PICKUP);
        let [start, add, end] = DRAG;
        seat.click(NOWHERE, start, MODE_QUICK_CRAFT);
        for slot in [OFF_HAND, OFF_HAND - 1] {
            seat.click(slot as i16, add, MODE_QUICK_CRAFT);
        }
        seat.open();
        seat.click(NOWHERE, end, MODE_QUICK_CRAFT);
        seat.close();
        assert_eq!(hotbar_of(&mut seat), [stone]);
    }
}
