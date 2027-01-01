//! Blocks placed from the off hand (`1.21.11-own-off-hand`, run 53168524547). The client clicks with
//! the main hand first and with the other one in the same tick when that did nothing.
#![allow(clippy::unwrap_used)]

mod own_player;

use mako_integrated_server::v774::LocalServer;
use mako_protocol::v774::entities::clientbound::OpenScreen;
use mako_protocol::v774::play::BlockPos;
use mako_protocol::v774::play::serverbound::PlayerInput;
use mako_protocol::v774::screens::clientbound::OpenSignEditor;
use mako_protocol::v774::slot::{DataComponent, Slot};
use own_player::{AT, Came, FLOOR, HOTBAR, OFF_HAND, Place, Player, all, ground};

const SNEAK: u8 = 0x20;
const STATES: [&str; 7] = [
    "torch",
    "oak_sign[rotation=8,waterlogged=false]",
    "chest[facing=north,type=single,waterlogged=false]",
    "crafting_table",
    "barrel[facing=up,open=false]",
    "barrel[facing=up,open=true]",
    "furnace[facing=north,lit=false]",
];
/// Three spots of the floor, as the recorded player looked ahead, to the right and to the left.
const SPOTS: [BlockPos; 3] = [
    FLOOR,
    BlockPos {
        x: -2,
        z: 0,
        ..FLOOR
    },
    BlockPos {
        x: 2,
        z: 0,
        ..FLOOR
    },
];

fn above(at: BlockPos) -> BlockPos {
    BlockPos { y: at.y + 1, ..at }
}

/// Both clicks of one press of the use key.
fn both(player: &Player, at: BlockPos, face: i32) -> Came {
    let mut came = player.use_on(0, at, face);
    came.extend(player.use_on(1, at, face));
    came
}

/// What the hands hold in a mode, and what is left of it and placed after three presses.
struct Case {
    scene: &'static str,
    mode: &'static str,
    main: Option<(&'static str, i32)>,
    off: (&'static str, i32),
    left: i32,
    placed: [&'static str; 3],
}

const CASES: [Case; 6] = [
    Case {
        scene: "60_off_pick_torch",
        mode: "survival",
        main: Some(("iron_pickaxe", 1)),
        off: ("torch", 2),
        left: 0,
        placed: ["torch", "torch", "air"],
    },
    Case {
        scene: "60_off_empty_stone",
        mode: "survival",
        main: None,
        off: ("stone", 2),
        left: 0,
        placed: ["stone", "stone", "air"],
    },
    Case {
        scene: "60_off_sword_last_stone",
        mode: "survival",
        main: Some(("iron_sword", 1)),
        off: ("stone", 1),
        left: 0,
        placed: ["stone", "air", "air"],
    },
    Case {
        scene: "60_off_creative",
        mode: "creative",
        main: Some(("iron_pickaxe", 1)),
        off: ("torch", 1),
        left: 1,
        placed: ["torch", "torch", "torch"],
    },
    Case {
        scene: "60_off_adventure",
        mode: "adventure",
        main: Some(("iron_pickaxe", 1)),
        off: ("torch", 1),
        left: 1,
        placed: ["air", "air", "air"],
    },
    Case {
        scene: "60_off_bread_full",
        mode: "survival",
        main: Some(("bread", 3)),
        off: ("torch", 3),
        left: 0,
        placed: ["torch", "torch", "torch"],
    },
];

fn set_up(place: &Place, case: &Case) -> (LocalServer, Player) {
    let server = place.open();
    let player = Player::join(&server, 1);
    let main = case.main.map(|(name, count)| place.item(name, count));
    player.put(HOTBAR, &main.unwrap_or_else(Slot::empty));
    player.put(OFF_HAND, &place.item(case.off.0, case.off.1));
    player.run(&format!("gamemode {}", case.mode));
    (server, player)
}

#[test]
fn a_block_in_the_off_hand_is_placed_and_used_up() {
    for case in &CASES {
        let place = Place::new(&STATES);
        let (server, player) = set_up(&place, case);
        for at in SPOTS {
            both(&player, at, 1);
        }
        let placed = SPOTS.map(|at| place.block_name(&server, above(at)));
        assert_eq!(placed, case.placed, "{}", case.scene);
        let left = player.own(OFF_HAND as usize);
        assert_eq!(left.count, case.left, "{}", case.scene);
        let main = player.own(HOTBAR as usize).count;
        assert_eq!(main, case.main.map_or(0, |(_, count)| count));
        drop(player);
        server.shutdown().unwrap();
    }
}

/// Scene `60_off_sign`.
#[test]
fn a_sign_from_the_off_hand_asks_for_its_text() {
    let place = Place::new(&STATES);
    let server = place.open();
    let player = Player::join(&server, 1);
    player.put(HOTBAR, &place.item("stick", 1));
    player.put(OFF_HAND, &place.item("oak_sign", 2));
    player.run("gamemode survival");
    let came = both(&player, FLOOR, 1);
    assert_eq!(place.block_name(&server, AT), "oak_sign");
    let editor = all::<OpenSignEditor>(&came);
    assert_eq!(editor.len(), 1);
    assert_eq!(editor[0].pos, AT);
    assert_eq!(player.own(OFF_HAND as usize).count, 1);
    drop(player);
    server.shutdown().unwrap();
}

/// Scene `61_off_at_chest`: the chest opens, and with sneak the torch goes against it.
#[test]
fn a_chest_opens_before_the_off_hand_has_its_turn() {
    let place = Place::new(&STATES);
    let server = place.open();
    let player = Player::join(&server, 1);
    player.run("setblock 0 -60 2 chest");
    player.put(HOTBAR, &place.item("iron_pickaxe", 1));
    player.put(OFF_HAND, &place.item("stone", 3));
    player.run("gamemode survival");
    let came = player.click_block(AT);
    assert_eq!(all::<OpenScreen>(&came).len(), 1);
    player.close();
    player.send(&PlayerInput { inputs: SNEAK });
    let came = both(&player, AT, 2);
    assert!(all::<OpenScreen>(&came).is_empty());
    let front = BlockPos { z: 1, ..AT };
    assert_eq!(place.block_name(&server, front), "stone");
    assert_eq!(player.own(OFF_HAND as usize).count, 2);
    drop(player);
    server.shutdown().unwrap();
}

/// With sneak a crafting table stays shut too when there is something in a hand
/// (`1.21.11-placement-special/sneak_crafting_table_stone`), so the block goes against it.
#[test]
fn a_crafting_table_opens_or_gets_a_block_but_not_both() {
    let place = Place::new(&STATES);
    let front = BlockPos { z: 1, ..AT };
    for (main, off) in [(1, 0), (0, 3), (1, 3)] {
        let server = place.open();
        let player = Player::join(&server, 1);
        player.run("setblock 0 -60 1 air");
        player.run("setblock 0 -60 2 crafting_table");
        player.put(HOTBAR, &place.item("stone", main));
        player.put(OFF_HAND, &place.item("stone", off));
        player.run("gamemode survival");
        player.send(&PlayerInput { inputs: SNEAK });
        let came = if main > 0 {
            player.use_on(0, AT, 2)
        } else {
            both(&player, AT, 2)
        };
        assert!(all::<OpenScreen>(&came).is_empty(), "{main} {off}");
        assert_eq!(place.block_name(&server, front), "stone", "{main} {off}");
        // Without sneak it opens, whatever the hands hold.
        player.run("gamemode creative");
        player.run("setblock 0 -60 1 air");
        player.put(OFF_HAND, &place.item("stone", 3));
        player.send(&PlayerInput { inputs: 0 });
        let came = player.click_block(AT);
        assert_eq!(all::<OpenScreen>(&came).len(), 1, "{main} {off}");
        player.close();
        drop(player);
        server.shutdown().unwrap();
    }
}

/// Ours: nobody recorded a click of the off hand alone. It opens nothing.
#[test]
fn the_off_hand_opens_no_window() {
    let place = Place::new(&STATES);
    let server = place.open();
    let player = Player::join(&server, 1);
    for block in ["chest", "barrel", "furnace", "crafting_table"] {
        player.run("setblock 0 -60 1 air");
        player.run(&format!("setblock 0 -60 2 {block}"));
        let came = player.use_on(1, AT, 2);
        assert!(all::<OpenScreen>(&came).is_empty(), "{block}");
        let came = player.use_on(0, AT, 2);
        assert_eq!(all::<OpenScreen>(&came).len(), 1, "{block}");
        player.close();
    }
    drop(player);
    server.shutdown().unwrap();
}

/// Scenes `60_off_box` and `60_off_box_creative`: what is in a box must not get lost on this way either.
#[test]
fn a_full_box_from_the_off_hand_keeps_what_is_in_it() {
    for (mode, left) in [("survival", 0), ("creative", 1)] {
        let place = Place::new(&["red_shulker_box[facing=up]"]);
        let server = place.open();
        let player = Player::join(&server, 1);
        let full = Slot {
            added: vec![DataComponent::Container(vec![place.item("apple", 5)])],
            ..place.item("red_shulker_box", 1)
        };
        player.put(OFF_HAND, &full);
        player.run(&format!("gamemode {mode}"));
        both(&player, FLOOR, 1);
        assert_eq!(place.block_name(&server, AT), "red_shulker_box", "{mode}");
        assert_eq!(player.own(OFF_HAND as usize).count, left, "{mode}");
        let dropped = ground(&player.run("setblock 0 -60 2 air destroy"));
        assert_eq!(dropped, [full], "{mode}");
        drop(player);
        server.shutdown().unwrap();
    }
}
