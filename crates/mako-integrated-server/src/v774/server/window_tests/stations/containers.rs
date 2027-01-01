//! Dispenser, dropper and crafter: windows whose slots belong to the block.

use super::replay::{TO_THE_END, plays_like_the_real_one};
use super::shared::{everything_is_saved_when_the_world_closes, nothing_is_lost_or_doubled};
use super::*;

const DISPENSER: u32 = 210;
const DROPPER: u32 = 212;
const CRAFTER: u32 = 213;
/// Where the hotbar starts behind nine slots and the rows.
const HOTBAR_HERE: i16 = 36;
const RESULT: usize = 45;

/// Seven arrows and three stones in the first two slots.
fn loaded(block: u32) -> Seat {
    let mut seat = Seat::at(block);
    let stacks = [seat.stack("arrow", 7), seat.stack("stone", 3)];
    seat.give((HOTBAR..).zip(stacks));
    seat.open();
    for slot in [0, 1] {
        seat.click(HOTBAR_HERE + slot, LEFT, MODE_QUICK_MOVE);
    }
    seat
}

#[test]
fn they_open_like_the_real_ones() {
    for (block, kind, title, numbers) in [
        (DISPENSER, 6, "container.dispenser", 0),
        (DROPPER, 6, "container.dropper", 0),
        (CRAFTER, 7, "container.crafter", 10),
    ] {
        let mut seat = Seat::at(block);
        let stone = seat.stack("stone", 3);
        seat.give([(HOTBAR, stone.clone())]);
        seat.open();
        let title = Nbt::Compound(vec![("translate".into(), Nbt::String(title.into()))]);
        let mut told = vec![Told::Open(kind, title), Told::Content];
        told.extend((0..numbers).map(|index| Told::Number(index, 0)));
        assert_eq!(seat.told, told, "{block}");
        assert_eq!(seat.state, 1);
        assert_eq!(seat.slots.len(), if block == CRAFTER { 46 } else { 45 });
        assert_eq!(seat.slots[HOTBAR_HERE as usize], stone);
    }
}

#[test]
fn they_keep_what_is_put_in_and_drop_it_when_broken() {
    let (x, z) = AT;
    for block in [DISPENSER, DROPPER, CRAFTER] {
        let mut seat = loaded(block);
        let kept = [seat.stack("arrow", 7), seat.stack("stone", 3)];
        seat.click(1, RIGHT, MODE_PICKUP);
        seat.close();
        seat.ask();
        assert_eq!(
            seat.slots[HOTBAR],
            seat.stack("stone", 2),
            "{block}: the cursor"
        );
        seat.open();
        assert_eq!(seat.slots[0], kept[0]);
        assert_eq!(seat.slots[1], seat.stack("stone", 1));
        seat.close();
        seat.order("gamemode creative @s");
        seat.send(&ent_sb::PlayerAction {
            status: 0,
            location: BlockPos {
                x,
                y: seat.server.y,
                z,
            },
            face: 1,
            sequence: 9,
        });
        let fallen = [
            ("minecraft:arrow".to_owned(), 7),
            ("minecraft:stone".to_owned(), 1),
        ];
        assert_eq!(seat.on_the_ground(), fallen, "{block}");
    }
}

/// The result behind the player's slots only shows what the crafter would make.
#[test]
fn a_crafter_works_like_the_real_one() {
    let scenes = [
        ("k1_crafter", TO_THE_END),
        ("k2_crafter", TO_THE_END),
        ("k3_crafter_slots", TO_THE_END),
    ];
    plays_like_the_real_one(CRAFTER, &scenes);
}

fn switch(seat: &mut Seat, slot: i32, on: bool) {
    let container_id = seat.window;
    seat.send(&play_sb::ContainerSlotStateChanged {
        slot_id: slot,
        container_id,
        state: on,
    });
}

/// Answers of the real server (scene `crafter`).
#[test]
fn only_an_empty_slot_of_the_grid_can_be_turned_off() {
    let mut seat = Seat::at(CRAFTER);
    let planks = seat.stack("oak_planks", 9);
    seat.give([(HOTBAR, planks)]);
    seat.open();
    for (slot, on, numbers) in [
        (0, false, vec![(0, 1)]),
        (0, false, vec![]),
        (0, true, vec![(0, 0)]),
        (8, false, vec![(8, 1)]),
        (9, false, vec![]),
        (45, false, vec![]),
        (-1, false, vec![]),
        (i32::MAX, false, vec![]),
    ] {
        seat.told.clear();
        switch(&mut seat, slot, on);
        let wanted: Vec<Told> = numbers
            .into_iter()
            .map(|(at, to)| Told::Number(at, to))
            .collect();
        assert_eq!(seat.told, wanted, "slot {slot} to {on}");
    }
    seat.click(HOTBAR_HERE, LEFT, MODE_QUICK_MOVE);
    seat.ask();
    assert_eq!(seat.slots[RESULT], seat.stack("oak_button", 1));
    switch(&mut seat, 0, false);
    assert_eq!(seat.numbers[&0], 0, "there are planks in it");
}

#[test]
fn a_crafter_keeps_its_switches_in_the_save() {
    let mut seat = Seat::at(CRAFTER);
    let planks = seat.stack("oak_planks", 9);
    seat.give([(HOTBAR, planks.clone())]);
    seat.open();
    switch(&mut seat, 2, false);
    switch(&mut seat, 7, false);
    seat.close();
    // Also with nothing in it.
    for full in [false, true] {
        if full {
            seat.open();
            seat.click(HOTBAR_HERE, LEFT, MODE_QUICK_MOVE);
            seat.close();
        }
        seat.save_and_load_containers();
        seat.open();
        let off: Vec<i16> = (0..9).filter(|slot| seat.numbers[slot] == 1).collect();
        assert_eq!(off, [2, 7], "full {full}");
        seat.close();
    }
    seat.open();
    assert_eq!(seat.slots[0], planks);
    // A new crafter in its place has none turned off.
    let (x, z) = AT;
    for block in ["air", "crafter"] {
        seat.order(&format!("setblock {x} {} {z} {block}", seat.server.y));
    }
    seat.open();
    assert!(seat.numbers.values().all(|&number| number == 0));
}

#[test]
fn two_players_neither_lose_nor_double_anything() {
    for block in [DISPENSER, CRAFTER] {
        nothing_is_lost_or_doubled(block, 9, &["stone", "oak_planks", "arrow", "iron_sword"]);
    }
}

#[test]
fn a_closed_world_has_everything() {
    for block in [DISPENSER, DROPPER, CRAFTER] {
        let put_in = [(0, "arrow", 7), (8, "stone", 3)];
        everything_is_saved_when_the_world_closes(block, HOTBAR_HERE, &put_in, ("diamond", 9));
    }
}
