//! What a player's hand does with its item, seen from outside: how the arms go and which model of
//! the item shows (a raised shield, the stages of a bow, a crossbow and a brush).

use mako_assets::InUse;
use mako_protocol::v774::metadata::EntityDataValue;
use mako_protocol::v774::slot::Slot;
use mako_render::first_person::HandUse;
use mako_render::v774::spear_mobs::MobSpear;
use mako_render::v774::use_arms::{ArmUse, SpearUse};
use mako_world_v774::{Entity, World};

use super::LIVING_FLAGS;
use super::dropped::{MAIN_HAND, OFF_HAND};
use crate::v774_hand::use_model;
use crate::v774_item_use::{
    crossbow_charge_ticks, loaded_crossbow_model, spear_use, spear_windows,
};

/// How long the use of a brush lasts, in ticks.
const BRUSH_TICKS: f32 = 200.0;

/// The hand in use, if the entity data says one is.
pub fn active_hand(entity: &Entity) -> Option<u8> {
    match entity.metadata.get(&LIVING_FLAGS) {
        Some(EntityDataValue::Byte(flags)) if flags & 1 != 0 => {
            Some(if flags & 2 != 0 { OFF_HAND } else { MAIN_HAND })
        }
        _ => None,
    }
}

/// The items in the main and the off hand.
pub fn held_items<'a>(world: &'a World, entity: &Entity) -> [Option<&'a str>; 2] {
    [MAIN_HAND, OFF_HAND].map(|hand| world.item_name(entity.equipment.get(&hand)?.item_id))
}

/// What `entity` does with the stacks in its main and its off hand, as item definitions ask for it.
/// `using` is how long the active hand is in use, and `cast` says whose line is out.
pub fn in_use(world: &World, entity: &Entity, using: Option<f32>, cast: [bool; 2]) -> [InUse; 2] {
    let active = using.and_then(|ticks| Some((active_hand(entity)?, ticks.floor())));
    let mut hands = cast.map(|cast| InUse {
        cast,
        ..InUse::default()
    });
    if let Some((hand, ticks)) = active {
        let used = &mut hands[usize::from(hand == OFF_HAND)];
        used.ticks = Some(ticks);
        if let Some(stack) = entity.equipment.get(&hand)
            && world.item_name(stack.item_id) == Some("minecraft:crossbow")
        {
            used.pull = (ticks / charge_ticks(world, stack)).min(1.0);
        }
    }
    hands
}

/// The ticks until the crossbow `stack` is drawn.
fn charge_ticks(world: &World, stack: &Slot) -> f32 {
    let enchantment = |id| world.registries.name("minecraft:enchantment", id);
    crossbow_charge_ticks(stack, enchantment).max(1) as f32
}

/// Whether a crossbow, which may be loaded, is in one of the hands.
pub fn holds_crossbow(world: &World, entity: &Entity) -> bool {
    [MAIN_HAND, OFF_HAND].iter().any(|hand| {
        let stack = entity.equipment.get(hand);
        stack.is_some_and(|stack| world.item_name(stack.item_id) == Some("minecraft:crossbow"))
    })
}

/// Whether `item` (the name of its model) in a hand moves the arm. A pillager only does it for a crossbow and lets
/// both arms hang with anything else (`1.21.11-shots-mob-spears/ms_others`, oracle run 52307558600).
pub fn lifts_arm(name: &str, item: Option<&str>) -> bool {
    item.is_some_and(|item| name != "minecraft:pillager" || item.starts_with("minecraft:crossbow"))
}

/// The spear in `hand` while it is used.
pub fn spear_in_use(
    world: &World,
    entity: &Entity,
    hand: u8,
    using: Option<f32>,
) -> Option<SpearUse> {
    let ticks = using.filter(|_| active_hand(entity) == Some(hand))?;
    let stack = entity.equipment.get(&hand)?;
    let windows = spear_windows(world.item_name(stack.item_id)?, stack)?;
    Some(spear_use(windows, ticks))
}

/// The spear in the main hand of a mob, `None` for a mob whose arms take no notice of it (a vindicator and a
/// pillager: `1.21.11-mobs28c`, oracle run 52307558600).
pub fn mob_spear(
    world: &World,
    entity: &Entity,
    name: &str,
    left_handed: bool,
    using: Option<f32>,
) -> Option<MobSpear> {
    let crossed = match name {
        "minecraft:zombie" | "minecraft:husk" | "minecraft:drowned" => true,
        "minecraft:zombie_villager"
        | "minecraft:zombified_piglin"
        | "minecraft:piglin"
        | "minecraft:piglin_brute"
        | "minecraft:skeleton"
        | "minecraft:stray"
        | "minecraft:bogged"
        | "minecraft:parched"
        | "minecraft:wither_skeleton" => false,
        _ => return None,
    };
    let spear_in = |hand| {
        let stack = entity.equipment.get(&hand)?;
        spear_windows(world.item_name(stack.item_id)?, stack)
    };
    spear_in(MAIN_HAND)?;
    let charge = spear_in_use(world, entity, MAIN_HAND, using);
    Some(MobSpear {
        // With two spears every kind does (`1.21.11-shots-mob-spears/a_mt_*`, oracle run 52315337461).
        crossed: crossed || spear_in(OFF_HAND).is_some(),
        used: charge.is_some(),
        using: charge.filter(|_| !left_handed),
    })
}

/// The arm of `hand` and the model its item shows instead of its own while it is used. `using` is
/// how long the active hand is in use.
pub fn hand_use<'a>(
    world: &'a World,
    entity: &Entity,
    hand: u8,
    using: Option<f32>,
) -> Option<(ArmUse, Option<&'a str>)> {
    let stack = entity
        .equipment
        .get(&hand)
        .filter(|stack| !stack.is_empty())?;
    let name = world.item_name(stack.item_id)?;
    if let Some(loaded) = loaded_crossbow_model(name, stack, |id| world.item_name(id)) {
        return Some((ArmUse::Loaded, Some(loaded)));
    }
    let ticks = using.filter(|_| active_hand(entity) == Some(hand));
    if spear_windows(name, stack).is_some() {
        // The arms of a left-handed player stay at rest, whichever hand holds the spear.
        let using =
            spear_in_use(world, entity, hand, using).filter(|_| !super::left_handed(entity));
        return Some((ArmUse::Spear(using), None));
    }
    let (arm, using) = match ticks {
        Some(ticks) => of_item(world, stack, name, ticks),
        None => (ArmUse::None, HandUse::None),
    };
    Some((arm, use_model(name, using)))
}

fn of_item(world: &World, stack: &Slot, name: &str, ticks: f32) -> (ArmUse, HandUse) {
    match name {
        "minecraft:shield" => (ArmUse::Block, HandUse::Block),
        "minecraft:bow" => (ArmUse::Bow, HandUse::Bow { drawn: ticks }),
        "minecraft:trident" => (ArmUse::Trident, HandUse::Trident { drawn: ticks }),
        "minecraft:crossbow" => {
            let charge = charge_ticks(world, stack);
            let using = HandUse::Crossbow {
                drawn: ticks,
                charge,
            };
            (ArmUse::Load((ticks / charge).min(1.0)), using)
        }
        "minecraft:goat_horn" => (ArmUse::Horn, HandUse::Horn),
        "minecraft:brush" => {
            let remaining = BRUSH_TICKS - ticks;
            (ArmUse::Brush, HandUse::Brush { remaining })
        }
        _ => (ArmUse::None, HandUse::None),
    }
}

#[cfg(test)]
mod tests {
    use mako_protocol::v774::entities::clientbound::SpawnEntity;

    use super::*;

    /// A chosen look asks for these, whose stages come after 13 and 18 ticks for a bow and by the
    /// share of its 25 ticks for a crossbow.
    #[test]
    fn the_hand_in_use_says_for_how_long_and_how_far_it_is_drawn() {
        let mut world = World::new(mako_world_v774::Dimension::OVERWORLD);
        let items = ["minecraft:air", "minecraft:bow", "minecraft:crossbow"].map(String::from);
        world.registries.set_names("minecraft:item", &items);
        world.entities.spawn(&SpawnEntity {
            entity_id: 1,
            uuid: 1,
            kind: 0,
            position: [0.0; 3],
            velocity: Default::default(),
            pitch: 0,
            yaw: 0,
            head_yaw: 0,
            data: 0,
        });
        let mut used = |flags: i8, ticks| {
            let entity = world.entities.get_mut(1).unwrap();
            for (hand, item_id) in [(MAIN_HAND, 1), (OFF_HAND, 2)] {
                let stack = Slot {
                    item_id,
                    count: 1,
                    ..Slot::empty()
                };
                entity.equipment.insert(hand, stack);
            }
            let flags = EntityDataValue::Byte(flags);
            entity.metadata.insert(LIVING_FLAGS, flags);
            in_use(&world, world.entities.get(1).unwrap(), ticks, [true, false])
        };
        let [idle, rest] = [true, false].map(|cast| InUse {
            cast,
            ..InUse::default()
        });
        assert_eq!(used(0, None), [idle, rest]);
        assert_eq!(used(0, Some(4.0)), [idle, rest]);
        let bow = InUse {
            ticks: Some(12.0),
            ..idle
        };
        assert_eq!(used(1, Some(12.9)), [bow, rest]);
        let crossbow = |ticks, pull| InUse {
            ticks: Some(ticks),
            pull,
            cast: false,
        };
        assert_eq!(used(3, Some(20.5)), [idle, crossbow(20.0, 0.8)]);
        assert_eq!(used(3, Some(400.0)), [idle, crossbow(400.0, 1.0)]);
    }

    #[test]
    fn a_pillager_lifts_its_arms_only_for_a_crossbow() {
        let pillager = |item| lifts_arm("minecraft:pillager", item);
        assert!(pillager(Some("minecraft:crossbow")) && pillager(Some("minecraft:crossbow_arrow")));
        assert!(!pillager(Some("minecraft:iron_spear")) && !pillager(None));
        assert!(lifts_arm("minecraft:zombie", Some("minecraft:iron_spear")));
    }
}
