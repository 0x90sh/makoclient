use mako_world::World;

use super::{Mobs, Species};
use crate::survival::Survival;
use crate::survival::special::face_step;

pub const SPAWN_EGG: u16 = 383;
const SPAWNER: u16 = 52;
const FACE_UP: u8 = 1;
const FENCES: [u16; 7] = [85, 113, 188, 189, 190, 191, 192];
const FENCE_LIFT: f64 = 0.5;
const ACTIVATED: &[u16] = &[
    23, 25, 26, 54, 58, 61, 62, 64, 69, 71, 77, 84, 92, 93, 94, 96, 107, 116, 117, 118, 122, 130,
    137, 138, 140, 143, 145, 146, 149, 150, 151, 154, 158, 178, 183, 184, 185, 186, 187, 193, 194,
    195, 196, 197,
];

fn held_species(world: &World) -> Option<Species> {
    let held = world.inventory.held()?;
    if held.item != SPAWN_EGG {
        return None;
    }
    u8::try_from(held.damage)
        .ok()
        .and_then(Species::from_entity_kind)
}

fn consume(world: &mut World, survival: &Survival) {
    if !survival.is_survival() {
        return;
    }
    let emptied = world.inventory.held_mut().is_some_and(|held| {
        held.count = held.count.saturating_sub(1);
        held.count == 0
    });
    if emptied {
        world.inventory.clear_held();
    }
}

fn activates(id: u16) -> bool {
    ACTIVATED.contains(&id)
}

pub fn use_on_block(
    mobs: &mut Mobs,
    survival: &Survival,
    world: &mut World,
    block: [i32; 3],
    face: u8,
    sneaking: bool,
    adventure: bool,
) -> bool {
    if adventure {
        return false;
    }
    let Some(species) = held_species(world) else {
        return false;
    };
    let clicked = world.block(block[0], block[1], block[2]).id();
    if clicked == SPAWNER || (!sneaking && activates(clicked)) {
        return false;
    }
    let Some(at) = face_step(block, face) else {
        return false;
    };
    let lift = if face == FACE_UP && FENCES.contains(&clicked) {
        FENCE_LIFT
    } else {
        0.0
    };
    let spot = [
        f64::from(at[0]) + 0.5,
        f64::from(at[1]) + lift,
        f64::from(at[2]) + 0.5,
    ];
    if mobs.spawn_egg(species, spot, false).is_none() {
        return false;
    }
    consume(world, survival);
    true
}

pub fn use_on_mob(
    mobs: &mut Mobs,
    survival: &Survival,
    world: &mut World,
    id: i32,
    adventure: bool,
) -> bool {
    if adventure {
        return false;
    }
    let Some(egg) = held_species(world) else {
        return false;
    };
    let Some((species, at)) = mobs.mob_at(id) else {
        return false;
    };
    if species != egg || !species.is_ageable() || mobs.spawn_egg(species, at, true).is_none() {
        return false;
    }
    consume(world, survival);
    true
}

#[cfg(test)]
mod tests {
    use mako_world::inventory::HOTBAR_START;
    use mako_world::{BlockState, ItemStack};

    use super::super::testing::flat;
    use super::*;
    use crate::survival::{Mode, Rng};

    const PIG: i16 = 90;
    const COW: i16 = 92;
    const VILLAGER: i16 = 120;

    fn kit(mode: Mode, damage: i16, count: u8) -> (World, Survival, Mobs) {
        let mut world = flat(0);
        let egg = ItemStack::new(SPAWN_EGG, count, damage);
        assert!(world.inventory.set_slot(HOTBAR_START, Some(egg)));
        world.inventory.select(0);
        let survival = Survival::new(mode, [8.5, 64.0, 8.5], Some(6000));
        (world, survival, Mobs::seeded(Rng::new(1)))
    }

    fn held_count(world: &World) -> Option<u8> {
        world.inventory.held().map(|held| held.count)
    }

    #[test]
    fn an_egg_spawns_the_mob_on_the_clicked_face_and_uses_one_egg() {
        let (mut world, survival, mut mobs) = kit(Mode::Survival, PIG, 3);
        assert!(use_on_block(
            &mut mobs,
            &survival,
            &mut world,
            [4, 63, 4],
            1,
            false,
            false
        ));
        assert_eq!(mobs.len(), 1);
        assert_eq!(
            mobs.mob_at(0x5000_0000),
            Some((Species::Pig, [4.5, 64.0, 4.5]))
        );
        assert_eq!(held_count(&world), Some(2));
        assert!(use_on_block(
            &mut mobs,
            &survival,
            &mut world,
            [4, 63, 4],
            5,
            false,
            false
        ));
        assert_eq!(
            mobs.mob_at(0x5000_0001),
            Some((Species::Pig, [5.5, 63.0, 4.5]))
        );
    }

    #[test]
    fn the_last_egg_leaves_the_hand_empty_in_survival() {
        let (mut world, survival, mut mobs) = kit(Mode::Survival, COW, 1);
        assert!(use_on_block(
            &mut mobs,
            &survival,
            &mut world,
            [4, 63, 4],
            1,
            false,
            false
        ));
        assert_eq!(held_count(&world), None);
    }

    #[test]
    fn creative_mode_keeps_the_eggs() {
        let (mut world, survival, mut mobs) = kit(Mode::Creative, PIG, 1);
        for _ in 0..3 {
            assert!(use_on_block(
                &mut mobs,
                &survival,
                &mut world,
                [4, 63, 4],
                1,
                false,
                false
            ));
        }
        assert_eq!(mobs.len(), 3);
        assert_eq!(held_count(&world), Some(1));
    }

    #[test]
    fn a_fence_top_lifts_the_mob_half_a_block() {
        let (mut world, survival, mut mobs) = kit(Mode::Creative, PIG, 1);
        world.set_block(6, 64, 6, BlockState::new(85, 0));
        assert!(use_on_block(
            &mut mobs,
            &survival,
            &mut world,
            [6, 64, 6],
            1,
            false,
            false
        ));
        assert_eq!(
            mobs.mob_at(0x5000_0000),
            Some((Species::Pig, [6.5, 65.5, 6.5]))
        );
    }

    #[test]
    fn doors_and_chests_take_the_click_unless_sneaking() {
        let (mut world, survival, mut mobs) = kit(Mode::Survival, PIG, 2);
        world.set_block(6, 64, 6, BlockState::new(64, 0));
        assert!(!use_on_block(
            &mut mobs,
            &survival,
            &mut world,
            [6, 64, 6],
            5,
            false,
            false
        ));
        assert_eq!(mobs.len(), 0);
        assert_eq!(held_count(&world), Some(2));
        assert!(use_on_block(
            &mut mobs,
            &survival,
            &mut world,
            [6, 64, 6],
            5,
            true,
            false
        ));
        assert_eq!(mobs.len(), 1);
    }

    #[test]
    fn mobs_the_client_cannot_run_yet_keep_their_egg() {
        let (mut world, survival, mut mobs) = kit(Mode::Survival, VILLAGER, 2);
        assert!(!use_on_block(
            &mut mobs,
            &survival,
            &mut world,
            [4, 63, 4],
            1,
            false,
            false
        ));
        assert_eq!(mobs.len(), 0);
        assert_eq!(held_count(&world), Some(2));
    }

    #[test]
    fn adventure_players_cannot_use_eggs() {
        let (mut world, survival, mut mobs) = kit(Mode::Survival, PIG, 2);
        assert!(!use_on_block(
            &mut mobs,
            &survival,
            &mut world,
            [4, 63, 4],
            1,
            false,
            true
        ));
        let id = mobs.add(Species::Pig, [3.5, 64.0, 3.5]).expect("room");
        assert!(!use_on_mob(&mut mobs, &survival, &mut world, id, true));
        assert_eq!(held_count(&world), Some(2));
    }

    #[test]
    fn another_item_in_the_hand_does_nothing() {
        let (mut world, survival, mut mobs) = kit(Mode::Survival, PIG, 2);
        let stone = ItemStack::new(1, 2, 0);
        assert!(world.inventory.set_slot(HOTBAR_START, Some(stone)));
        assert!(!use_on_block(
            &mut mobs,
            &survival,
            &mut world,
            [4, 63, 4],
            1,
            false,
            false
        ));
        assert_eq!(mobs.len(), 0);
    }

    #[test]
    fn an_egg_on_a_matching_animal_spawns_a_baby_at_its_side() {
        let (mut world, survival, mut mobs) = kit(Mode::Survival, PIG, 2);
        let id = mobs.add(Species::Pig, [3.5, 64.0, 3.5]).expect("room");
        assert!(use_on_mob(&mut mobs, &survival, &mut world, id, false));
        assert_eq!(mobs.len(), 2);
        let baby = mobs.list.iter().find(|mob| mob.id != id).expect("baby");
        assert!(baby.is_baby());
        assert_eq!(baby.body.pos, [3.5, 64.0, 3.5]);
        assert!(
            !mobs
                .list
                .iter()
                .find(|mob| mob.id == id)
                .expect("parent")
                .is_baby()
        );
        assert_eq!(held_count(&world), Some(1));
    }

    #[test]
    fn an_egg_of_another_kind_or_on_a_monster_spawns_no_baby() {
        let (mut world, survival, mut mobs) = kit(Mode::Survival, PIG, 2);
        let cow = mobs.add(Species::Cow, [3.5, 64.0, 3.5]).expect("room");
        let zombie = mobs.add(Species::Zombie, [6.5, 64.0, 6.5]).expect("room");
        assert!(!use_on_mob(&mut mobs, &survival, &mut world, cow, false));
        assert!(!use_on_mob(&mut mobs, &survival, &mut world, zombie, false));
        assert!(!use_on_mob(&mut mobs, &survival, &mut world, 99, false));
        assert_eq!(mobs.len(), 2);
        assert_eq!(held_count(&world), Some(2));
    }

    #[test]
    fn creative_baby_eggs_are_free() {
        let (mut world, survival, mut mobs) = kit(Mode::Creative, PIG, 1);
        let id = mobs.add(Species::Pig, [3.5, 64.0, 3.5]).expect("room");
        assert!(use_on_mob(&mut mobs, &survival, &mut world, id, false));
        assert_eq!(held_count(&world), Some(1));
    }
}
