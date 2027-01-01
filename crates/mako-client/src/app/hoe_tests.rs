//! What a hoe does in an own world of 1.8.9. The numbers are from the real server and client, see the scenes
//! `1.8.9-hand-sounds` and `tools/server-probe/hoe189.py`.

use mako_integrated_server::GameMode;
use mako_world::{Enchantment, ItemStack};

use super::own_hand::{OwnWorld, Scene};

const GROUND: [i32; 3] = [0, -1, 2];
const TOP: [f64; 3] = [0.5, 0.0, 2.5];
const DIAMOND_HOE: u16 = 293;
const HOES: [u16; 5] = [290, 291, 292, 293, 294];
const FARMLAND: (u16, u8) = (60, 0);

fn tilled(mode: GameMode, hoe: u16, ground: (u16, u8), above: (u16, u8)) -> OwnWorld {
    let mut own = OwnWorld::new(mode);
    own.set([0, -2, 2], 1, 0);
    own.set(GROUND, ground.0, ground.1);
    own.set([0, 0, 2], above.0, above.1);
    own.hold(Some(ItemStack::new(hoe, 1, 0)));
    own.use_at(TOP);
    own
}

#[test]
fn every_hoe_makes_farmland_of_grass_and_dirt_and_wears_by_one() {
    for hoe in HOES {
        for ground in [(2, 0), (3, 0)] {
            let own = tilled(GameMode::Survival, hoe, ground, (0, 0));
            assert_eq!(own.block(GROUND), FARMLAND, "hoe {hoe} on {ground:?}");
            assert_eq!(own.held().unwrap().damage, 1, "hoe {hoe} on {ground:?}");
        }
    }
}

#[test]
fn coarse_dirt_becomes_dirt_first() {
    let mut own = tilled(GameMode::Survival, DIAMOND_HOE, (3, 1), (0, 0));
    assert_eq!(own.block(GROUND), (3, 0));
    assert_eq!(own.held().unwrap().damage, 1);
    own.use_at(TOP);
    assert_eq!(own.block(GROUND), FARMLAND);
    assert_eq!(own.held().unwrap().damage, 2);
}

#[test]
fn a_player_hears_the_hoe_as_in_the_real_game() {
    for scene in Scene::all("hoe_") {
        let mut own = OwnWorld::new(GameMode::Survival);
        let heard = scene.play(&mut own);
        scene.compare(&heard).unwrap();
        for (cell, state) in scene.left() {
            assert_eq!(own.block(cell), state, "{} {cell:?}", scene.name());
        }
    }
}

#[test]
fn a_creative_player_does_not_wear_the_hoe() {
    let own = tilled(GameMode::Creative, DIAMOND_HOE, (2, 0), (0, 0));
    assert_eq!(own.block(GROUND), FARMLAND);
    assert_eq!(own.held().unwrap().damage, 0);
}

#[test]
fn a_hoe_is_gone_after_its_last_use() {
    let mut own = OwnWorld::new(GameMode::Survival);
    for (damage, left) in [(58, Some(59)), (59, None)] {
        own.set(GROUND, 2, 0);
        own.hold(Some(ItemStack::new(290, 1, damage)));
        own.use_at(TOP);
        assert_eq!(own.block(GROUND), FARMLAND, "damage {damage}");
        assert_eq!(own.held().map(|hoe| hoe.damage), left, "damage {damage}");
    }
}

#[test]
fn other_ground_stays_as_it_is() {
    for ground in [(3, 2), (110, 0), (60, 0), (60, 7), (12, 0), (82, 0), (1, 0)] {
        let own = tilled(GameMode::Survival, DIAMOND_HOE, ground, (0, 0));
        assert_eq!(own.block(GROUND), ground);
        assert_eq!(own.held().unwrap().damage, 0, "on {ground:?}");
    }
}

#[test]
fn nothing_may_stand_on_the_ground() {
    for above in [(31, 1), (78, 0), (20, 0), (72, 0)] {
        let mut own = OwnWorld::new(GameMode::Survival);
        own.set(GROUND, 2, 0);
        own.set([0, 0, 2], above.0, above.1);
        own.set([0, -1, 1], 0, 0);
        own.set([0, -2, 1], 1, 0);
        own.hold(Some(ItemStack::new(DIAMOND_HOE, 1, 0)));
        // At the side of the ground, past the edge of the cell in front of it.
        own.use_at([0.5, -0.5, 2.0]);
        assert_ne!(own.block(GROUND).0, 60, "under {above:?}");
        assert_eq!(own.held().unwrap().damage, 0, "under {above:?}");
    }
}

#[test]
fn the_side_of_the_ground_can_be_tilled_too() {
    let mut own = OwnWorld::new(GameMode::Survival);
    own.set([0, 0, 2], 2, 0);
    own.hold(Some(ItemStack::new(DIAMOND_HOE, 1, 0)));
    own.use_at([0.5, 0.5, 2.0]);
    assert_eq!(own.block([0, 0, 2]), FARMLAND);
    assert_eq!(own.held().unwrap().damage, 1);
}

#[test]
fn unbreaking_saves_most_uses() {
    // Real server: 686 uses each, damage 328 with level 1, 224 with level 2, 162 of 684 with level 3.
    for (level, real) in [(1, 0.478), (2, 0.327), (3, 0.237)] {
        let mut own = OwnWorld::new(GameMode::Survival);
        let mut hoe = ItemStack::new(DIAMOND_HOE, 1, 0);
        hoe.enchantments.push(Enchantment { id: 34, level });
        own.hold(Some(hoe));
        const USES: u32 = 400;
        for _ in 0..USES {
            own.set(GROUND, 2, 0);
            own.use_at(TOP);
        }
        let share = f64::from(own.held().unwrap().damage) / f64::from(USES);
        // Five times the spread of 400 uses.
        assert!((share - real).abs() < 0.125, "level {level}: {share}");
    }
}

#[test]
fn tilled_ground_and_the_worn_hoe_are_still_there_when_the_world_is_opened_again() {
    let mut own = tilled(GameMode::Survival, DIAMOND_HOE, (2, 0), (0, 0));
    own.reopen();
    // A random tick may have turned dry ground back to dirt, but never to grass.
    assert!(matches!(own.block(GROUND), FARMLAND | (3, 0)));
    assert_eq!(own.held().unwrap().damage, 1);
}
