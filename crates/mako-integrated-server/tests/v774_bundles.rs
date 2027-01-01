//! Bundles emptied by hand, and the item chosen with the wheel (`1.21.11-bundle-use` and
//! `1.21.11-own-bundles`, run 53168524547).
#![allow(clippy::unwrap_used)]

mod own_player;

use std::time::{Duration, Instant};

use mako_protocol::v774::entities::clientbound::SpawnEntity;
use mako_protocol::v774::entities::serverbound::{PlayerAction, UseItem};
use mako_protocol::v774::hud::SoundHolder;
use mako_protocol::v774::hud::clientbound::Sound;
use mako_protocol::v774::play::BlockPos;
use mako_protocol::v774::play::serverbound::PlayerInput;
use mako_protocol::v774::slot::serverbound::SelectBundleItem;
use mako_protocol::v774::slot::{DataComponent, Slot};
use own_player::{AT, HOTBAR, OFF_HAND, Place, Player, all, ground, packet, recorded};

const RELEASE_USE: i32 = 5;
const DROP_CONTENTS: i32 = 235;
const PLAYERS: i32 = 7;
const MENU_FIRST: i16 = 9;
const RIGHT: i8 = 1;
const SNEAK: u8 = 0x20;
/// The eight stacks of the scene `bundle_hold`, the one put in last first.
const HELD: [&str; 8] = [
    "stone", "dirt", "sand", "gravel", "clay", "bricks", "ice", "glass",
];

fn bundle(place: &Place, held: &[Slot]) -> Slot {
    Slot {
        added: vec![DataComponent::BundleContents(held.to_vec())],
        ..place.item("bundle", 1)
    }
}

fn contents(stack: &Slot) -> Vec<Slot> {
    let held = stack.added.iter().find_map(|component| match component {
        DataComponent::BundleContents(held) => Some(held.clone()),
        _ => None,
    });
    held.unwrap_or_default()
}

fn use_item(player: &Player, hand: i32) {
    player.send(&UseItem {
        hand,
        sequence: 1,
        yaw: 0.0,
        pitch: -30.0,
    });
}

fn release(player: &Player) {
    player.send(&PlayerAction {
        status: RELEASE_USE,
        location: BlockPos { x: 0, y: 0, z: 0 },
        face: 0,
        sequence: 0,
    });
}

/// The stacks thrown until `count` lie there, and after how long each came.
fn thrown(player: &Player, count: usize, began: Instant) -> Vec<(Slot, Duration)> {
    let mut seen = Vec::new();
    while seen.len() < count && began.elapsed() < Duration::from_secs(6) {
        for stack in ground(&player.rest()) {
            seen.push((stack, began.elapsed()));
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    seen
}

/// Scene `bundle_hold`: the first stack at once, the second after 12 ticks, then one every 2.
#[test]
fn a_bundle_in_use_throws_out_what_it_holds() {
    for (slot, hand) in [(HOTBAR, 0), (OFF_HAND, 1)] {
        let place = Place::new(&[]);
        let server = place.open();
        let player = Player::join(&server, 1);
        let held = HELD.map(|name| place.item(name, 1));
        player.put(slot, &bundle(&place, &held));
        player.run("gamemode survival");
        let began = Instant::now();
        use_item(&player, hand);
        let came = player.rest();
        assert_eq!(ground(&came), held[..1], "at once");
        assert_eq!(contents(&player.own(slot as usize)), held[1..]);
        let sound = all::<Sound>(&came);
        let sound = sound
            .iter()
            .find(|sound| matches!(sound.sound, SoundHolder::Registry(DROP_CONTENTS)))
            .expect("a sound");
        assert_eq!((sound.source, sound.volume), (PLAYERS, 0.8));
        assert!((0.8..=1.2).contains(&sound.pitch), "{}", sound.pitch);
        // The middle of the block the player stands in.
        assert_eq!([sound.x, sound.y, sound.z], [4, -60 * 8 + 4, 4]);

        let rest = thrown(&player, 7, began);
        let stacks: Vec<Slot> = rest.iter().map(|(stack, _)| stack.clone()).collect();
        assert_eq!(stacks, held[1..], "hand {hand}");
        // 12 ticks are 600 ms and 24 are 1200; a busy machine is late, never early.
        let (second, last) = (rest[0].1, rest[6].1);
        assert!(second >= Duration::from_millis(540), "{second:?}");
        assert!(last >= Duration::from_millis(1100), "{last:?}");
        assert!(last < Duration::from_secs(4), "{last:?}");
        let left = player.own(slot as usize);
        assert_eq!(left, place.item("bundle", 1), "the bundle stays");
        drop(player);
        server.shutdown().unwrap();
    }
}

/// How far above the feet each stack of a recorded scene came into the world. The player stood at 4.
fn recorded_heights(scene: &str) -> Vec<f64> {
    let trace = recorded(&format!("1.21.11-bundle-use/{scene}.json"));
    let ticks = trace["ticks"].as_array().unwrap();
    let packets = ticks.iter().filter_map(|tick| tick["packets"].as_array());
    let thrown = packets
        .flatten()
        .filter(|packet| packet["type"] == "recv_add_entity");
    thrown
        .map(|thrown| packet::<SpawnEntity>(thrown["wire"].as_str().unwrap()).position[1] - 4.0)
        .collect()
}

/// Scenes `bundle_hold` and `bundle_sneak`.
#[test]
fn the_stacks_leave_lower_while_the_player_sneaks() {
    for (scene, inputs) in [("bundle_hold", 0), ("bundle_sneak", SNEAK)] {
        let heights = recorded_heights(scene);
        assert_eq!(heights.len(), 8, "{scene}");
        let place = Place::new(&[]);
        let server = place.open();
        let player = Player::join(&server, 1);
        player.put(HOTBAR, &bundle(&place, &[place.item("stone", 1)]));
        player.run("gamemode survival");
        player.send(&PlayerInput { inputs });
        use_item(&player, 0);
        let came = all::<SpawnEntity>(&player.rest());
        assert_eq!(came.len(), 1, "{scene}");
        let height = came[0].position[1] + 60.0;
        for recorded in heights {
            assert!(
                (height - recorded).abs() < 1e-6,
                "{scene}: {height}, not {recorded}"
            );
        }
        drop(player);
        server.shutdown().unwrap();
    }
}

/// Scenes `bundle_clicks` and `bundle_short`: one click, one stack. Creative loses them too
/// (`bundle_creative`).
#[test]
fn a_click_throws_one_stack() {
    for mode in ["survival", "creative", "adventure"] {
        let place = Place::new(&[]);
        let server = place.open();
        let player = Player::join(&server, 1);
        let held = [("stone", 2), ("dirt", 3), ("sand", 4)];
        let held = held.map(|(name, count)| place.item(name, count));
        player.put(HOTBAR, &bundle(&place, &held));
        player.run(&format!("gamemode {mode}"));
        for (round, stack) in held.iter().enumerate() {
            use_item(&player, 0);
            release(&player);
            assert_eq!(
                ground(&player.rest()),
                std::slice::from_ref(stack),
                "{mode}"
            );
            // Longer than the pause after the first stack.
            std::thread::sleep(Duration::from_millis(750));
            assert!(ground(&player.rest()).is_empty(), "{mode}: let go");
            assert_eq!(contents(&player.own(HOTBAR as usize)), held[round + 1..]);
        }
        use_item(&player, 0);
        release(&player);
        assert!(ground(&player.rest()).is_empty(), "{mode}: it is empty");
        drop(player);
        server.shutdown().unwrap();
    }
}

/// Scenes `bundle_switch` and `bundle_taken`.
#[test]
fn a_bundle_that_leaves_the_hand_throws_no_more() {
    let place = Place::new(&[]);
    let server = place.open();
    let player = Player::join(&server, 1);
    let held = HELD.map(|name| place.item(name, 1));
    player.put(HOTBAR, &bundle(&place, &held));
    player.run("gamemode survival");
    use_item(&player, 0);
    assert_eq!(ground(&player.rest()).len(), 1);
    player.select(1);
    player.select(0);
    std::thread::sleep(Duration::from_millis(900));
    assert!(ground(&player.rest()).is_empty(), "another slot was chosen");
    assert_eq!(contents(&player.own(HOTBAR as usize)), held[1..]);
    use_item(&player, 0);
    assert_eq!(ground(&player.rest()).len(), 1);
    player.run("clear @s");
    std::thread::sleep(Duration::from_millis(900));
    assert!(ground(&player.rest()).is_empty(), "it was taken away");
    drop(player);
    server.shutdown().unwrap();
}

/// Scenes `90_bundle_wheel_own` and `91_bundle_wheel_chest`: the wheel chooses, the right click takes.
/// At a crafting table it is the same menu one slot further on, which is not recorded.
#[test]
fn the_right_click_takes_what_the_wheel_chose() {
    const CHEST: &str = "chest[facing=north,type=single,waterlogged=false]";
    for (block, first) in [
        (None, MENU_FIRST),
        (Some("chest"), 27),
        (Some("crafting_table"), 10),
    ] {
        let place = Place::new(&[CHEST, "crafting_table"]);
        let server = place.open();
        let player = Player::join(&server, 1);
        let held = [("stone", 3), ("dirt", 4), ("apple", 5)];
        let [stone, dirt, apple] = held.map(|(name, count)| place.item(name, count));
        player.put(
            MENU_FIRST,
            &bundle(&place, &[stone.clone(), dirt.clone(), apple.clone()]),
        );
        if let Some(block) = block {
            player.run(&format!("setblock 0 -60 2 {block}"));
        }
        player.run("gamemode survival");
        if block.is_some() {
            player.click_block(AT);
        }
        // The stack that is chosen last, what the click takes, where it is put.
        for (chosen, takes, to) in [
            (vec![0], &stone, 3),
            (vec![0, 1], &apple, 4),
            (Vec::new(), &dirt, 2),
        ] {
            for index in chosen {
                player.send(&SelectBundleItem {
                    slot_id: i32::from(first),
                    selected_item_index: index,
                });
            }
            player.click(first, RIGHT, 0);
            player.click(first + to, 0, 0);
            if block.is_some() {
                player.close();
                player.click_block(AT);
            }
            let found = player.own((MENU_FIRST + to) as usize);
            assert_eq!(&found, takes, "{block:?}");
        }
        player.close();
        assert!(contents(&player.own(MENU_FIRST as usize)).is_empty());
        // Nonsense from a client chooses nothing and ends nothing.
        for (slot_id, selected_item_index) in [(-1, 0), (9999, 3), (9, 9999), (9, -7)] {
            player.send(&SelectBundleItem {
                slot_id,
                selected_item_index,
            });
        }
        player.rest();
        drop(player);
        server.shutdown().unwrap();
    }
}
