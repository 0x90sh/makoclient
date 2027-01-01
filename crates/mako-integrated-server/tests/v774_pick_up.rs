//! Where items go that a player picks up, is given or gets back from a window
//! (`1.21.11-own-pick-up`, run 53168524547).
#![allow(clippy::unwrap_used)]

mod own_player;

use std::time::Duration;

use mako_integrated_server::v774::LocalServer;
use mako_protocol::v774::entities::clientbound::RemoveEntities;
use mako_protocol::v774::slot::Slot;
use own_player::{AT, HOME, HOTBAR, OFF_HAND, Place, Player, all, ground, recorded};
use serde_json::Value;

const ANSWERS: &str = "1.21.11-own-pick-up/answers.json";
const STATES: [&str; 2] = [
    "chest[facing=north,type=single,waterlogged=false]",
    "crafting_table",
];
/// A stack on the ground can be taken after ten ticks.
const LIES: Duration = Duration::from_millis(750);

fn scene(name: &str) -> Value {
    recorded(ANSWERS)[name].clone()
}

fn numbers(value: &Value) -> Vec<(usize, i32)> {
    let entries = value.as_object().unwrap().iter();
    entries
        .map(|(slot, count)| (slot.parse().unwrap(), count.as_i64().unwrap() as i32))
        .collect()
}

/// A player who holds what the recorded one held.
fn start(place: &Place, server: &LocalServer, scene: &Value) -> Player {
    let player = Player::join(server, 1);
    for (slot, count) in numbers(&scene["layout"]) {
        let item = scene["item"].as_str().unwrap();
        player.put(slot as i16, &place.item(item, count));
    }
    player.select(scene["selected"].as_i64().unwrap() as i16);
    player.run("gamemode survival");
    player
}

fn holds(player: &Player) -> Vec<(usize, i32)> {
    let slots = (9..=45).map(|slot| (slot, player.own(slot).count));
    slots.filter(|&(_, count)| count > 0).collect()
}

/// What the recorded player held after each step.
fn steps(scene: &Value) -> Vec<(i32, Vec<(usize, i32)>)> {
    let mut held = numbers(&scene["layout"]);
    let mut steps = Vec::new();
    for step in scene["steps"].as_array().unwrap() {
        for (slot, count) in numbers(&step["slots"]) {
            held.retain(|&(at, _)| at != slot);
            if count > 0 {
                held.push((slot, count));
            }
        }
        held.sort_unstable();
        steps.push((step["adds"].as_i64().unwrap() as i32, held.clone()));
    }
    steps
}

/// Puts a stack on the floor: out of a chest that is broken in Creative and leaves nothing of itself.
fn lay_down(helper: &Player, item: &Slot) {
    helper.run(HOME);
    helper.run("setblock 0 -60 2 chest");
    helper.put(HOTBAR, item);
    helper.click_block(AT);
    helper.click(27 + 27, 0, 1);
    helper.close();
    assert_eq!(ground(&helper.break_block(AT)), std::slice::from_ref(item));
    helper.run("tp 6.5 -60 6.5");
    std::thread::sleep(LIES);
}

fn walk_over(player: &Player) {
    player.run("tp 0.5 -60 2.5");
    std::thread::sleep(Duration::from_millis(200));
    player.rest();
    player.run(HOME);
}

#[test]
fn what_is_picked_up_goes_to_the_stack_in_the_hand_first() {
    for name in ["70_pick_up", "78_pick_up_sixteen"] {
        let scene = scene(name);
        let place = Place::new(&STATES);
        let server = place.open();
        let player = start(&place, &server, &scene);
        let helper = Player::join(&server, 2);
        let item = scene["item"].as_str().unwrap();
        for (round, (adds, after)) in steps(&scene).into_iter().enumerate() {
            lay_down(&helper, &place.item(item, adds));
            walk_over(&player);
            assert_eq!(holds(&player), after, "{name}, step {round}");
        }
        drop((player, helper));
        server.shutdown().unwrap();
    }
}

#[test]
fn what_is_given_goes_the_same_way() {
    let scene = scene("71_give");
    let place = Place::new(&STATES);
    let server = place.open();
    let player = start(&place, &server, &scene);
    for (round, (adds, after)) in steps(&scene).into_iter().enumerate() {
        player.run(&format!("give @s minecraft:stone {adds}"));
        assert_eq!(holds(&player), after, "step {round}");
    }
    drop(player);
    server.shutdown().unwrap();
}

/// The stack on the cursor and the ones in the grid, when a window closes.
#[test]
fn what_a_window_hands_back_goes_the_same_way() {
    for (name, block, first, grid) in [
        ("72_close_chest", Some("chest"), 27, false),
        ("73_close_table_grid", Some("crafting_table"), 10, true),
        ("74_close_own", None, 9, false),
        ("75_close_own_grid", None, 9, true),
    ] {
        let scene = scene(name);
        let place = Place::new(&STATES);
        let server = place.open();
        let player = start(&place, &server, &scene);
        if let Some(block) = block {
            player.run(&format!("setblock 0 -60 2 {block}"));
        }
        for (round, (_, after)) in steps(&scene).into_iter().enumerate() {
            if block.is_some() {
                player.click_block(AT);
            }
            player.click(first + 20 + round as i16, 0, 0);
            if grid {
                player.click(1, 0, 0);
            }
            player.close();
            assert_eq!(holds(&player), after, "{name}, step {round}");
        }
        drop(player);
        server.shutdown().unwrap();
    }
}

/// Scene `76_pick_up_full`: the off hand takes what matches it, and is no empty place.
#[test]
fn a_full_player_fills_only_the_off_hand() {
    let place = Place::new(&STATES);
    let server = place.open();
    let player = Player::join(&server, 1);
    let helper = Player::join(&server, 2);
    for slot in 9..HOTBAR + 9 {
        player.put(slot, &place.item("dirt", 64));
    }
    player.run("gamemode survival");
    lay_down(&helper, &place.item("apple", 5));
    walk_over(&player);
    assert!(player.own(OFF_HAND as usize).is_empty());
    helper.run("kill @e[type=item]");
    player.run("gamemode creative");
    player.put(OFF_HAND, &place.item("apple", 60));
    player.run("gamemode survival");
    lay_down(&helper, &place.item("apple", 9));
    walk_over(&player);
    assert_eq!(player.own(OFF_HAND as usize).count, 64);
    drop((player, helper));
    server.shutdown().unwrap();
}

/// Scene `77_pick_up_full_creative`: who has no room in Creative takes it all the same, and it is gone.
#[test]
fn a_full_creative_player_makes_items_vanish() {
    let place = Place::new(&STATES);
    let server = place.open();
    let player = Player::join(&server, 1);
    let helper = Player::join(&server, 2);
    for slot in 9..HOTBAR + 9 {
        player.put(slot, &place.item("dirt", 64));
    }
    player.put(OFF_HAND, &place.item("dirt", 64));
    lay_down(&helper, &place.item("apple", 5));
    player.rest();
    player.run("tp 0.5 -60 2.5");
    std::thread::sleep(Duration::from_millis(200));
    let gone: usize = all::<RemoveEntities>(&player.rest())
        .iter()
        .map(|packet| packet.entity_ids.len())
        .sum();
    assert_eq!(gone, 1);
    assert!((9..HOTBAR + 9).all(|slot| player.own(slot as usize) == place.item("dirt", 64)));
    drop((player, helper));
    server.shutdown().unwrap();
}
