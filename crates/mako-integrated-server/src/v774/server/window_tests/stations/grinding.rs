//! What a grindstone makes, and the experience it gives back.

use super::replay::plays_like_the_real_one;
use super::*;

/// The level event of a taken result; the client plays the sound.
const GROUND: i32 = 1042;
const SHARPNESS: i32 = 33;
const VANISHING_CURSE: i32 = 41;
const LOOTING: i32 = 18;

#[test]
fn a_grindstone_works_like_the_real_one() {
    plays_like_the_real_one(GRINDSTONE, &[("g1_repair", 115), ("g2_disenchant", 104)]);
}

/// Takes the result of these swords and returns the points the player collects.
fn ground(seat: &mut Seat, swords: &[Vec<(i32, i32)>]) -> i32 {
    let before = seat.server.session(OWNER).experience_total();
    let swords = swords
        .iter()
        .map(|all| vec![DataComponent::Enchantments(all.clone())]);
    let swords: Vec<Slot> = swords
        .map(|added| seat.with("iron_sword", 1, added))
        .collect();
    seat.order("clear @s");
    seat.give((HOTBAR..).zip(swords.iter().cloned()));
    for slot in 0..swords.len() {
        seat.click((30 + slot) as i16, LEFT, MODE_QUICK_MOVE);
    }
    seat.told.clear();
    seat.click(2, LEFT, MODE_QUICK_MOVE);
    let (x, z) = AT;
    let at = BlockPos {
        x,
        y: seat.server.y,
        z,
    };
    assert!(seat.told.contains(&Told::Event(GROUND, at)));
    for _ in 0..400 {
        if seat.server.state.mobs.orb_count() == 0 {
            break;
        }
        seat.server.state.tick();
    }
    seat.read();
    assert_eq!(
        seat.server.state.mobs.orb_count(),
        0,
        "every orb is collected"
    );
    seat.server.session(OWNER).experience_total() - before
}

/// With `sum` the `min_cost` of all enchantments but the curses, each at its level, the real server
/// gave from the rounded up half of it to just below twice that (101 kinds of swords with 40 samples
/// each, scene `grind`).
#[test]
fn the_experience_lies_in_the_range_of_the_real_one() {
    let mut seat = Seat::at(GRINDSTONE);
    seat.open();
    for (swords, least, most) in [
        (vec![vec![(SHARPNESS, 1)]], 1, 1),
        (vec![vec![(SHARPNESS, 3)]], 12, 23),
        (vec![vec![(SHARPNESS, 5), (VANISHING_CURSE, 1)]], 23, 45),
        (
            vec![vec![(SHARPNESS, 3)], vec![(SHARPNESS, 1), (LOOTING, 2)]],
            24,
            47,
        ),
        (
            vec![vec![(VANISHING_CURSE, 1)], vec![(VANISHING_CURSE, 1)]],
            0,
            0,
        ),
    ] {
        let given: Vec<i32> = (0..24).map(|_| ground(&mut seat, &swords)).collect();
        assert!(
            given.iter().all(|points| (least..=most).contains(points)),
            "{swords:?} gave {given:?}, real {least} to {most}"
        );
        // One series of 24 even draws in eight million stays in one of the two halves.
        if most > least + 1 {
            let middle = (least + most) / 2;
            assert!(given.iter().any(|&points| points <= middle), "{given:?}");
            assert!(given.iter().any(|&points| points > middle), "{given:?}");
        }
    }
}
