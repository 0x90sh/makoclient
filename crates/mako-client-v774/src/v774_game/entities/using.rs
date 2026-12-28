//! What a player's hand does with its item, seen from outside: how the arms go and which model of
//! the item shows (a raised shield, the stages of a bow, a crossbow and a brush).

use mako_protocol::v774::metadata::EntityDataValue;
use mako_protocol::v774::slot::Slot;
use mako_render::first_person::HandUse;
use mako_render::v774::IllagerArms;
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

/// Whether a crossbow, which may be loaded, is in one of the hands.
pub fn holds_crossbow(world: &World, entity: &Entity) -> bool {
    [MAIN_HAND, OFF_HAND].iter().any(|hand| {
        let stack = entity.equipment.get(hand);
        stack.is_some_and(|stack| world.item_name(stack.item_id) == Some("minecraft:crossbow"))
    })
}

/// Entity data 16 of a raider says that it celebrates, 17 what an evoker or an illusioner casts and
/// whether a pillager loads its crossbow.
const RAIDER_CELEBRATES: u8 = 16;
const ILLAGER_ACTS: u8 = 17;
const AGGRESSIVE: i8 = 4;

/// What an illager does with its arms (`1.21.11-model-illagers`, oracle run 52334807539).
pub fn illager_arms(world: &World, name: &str, entity: &Entity) -> IllagerArms {
    let data = |index: u8| entity.metadata.get(&index);
    let on = |index: u8| matches!(data(index), Some(EntityDataValue::Boolean(true)));
    let angry = matches!(data(15), Some(EntityDataValue::Byte(flags)) if flags & AGGRESSIVE != 0);
    let casts = matches!(data(ILLAGER_ACTS), Some(EntityDataValue::Byte(spell)) if *spell != 0);
    match name {
        "minecraft:pillager" if on(ILLAGER_ACTS) => IllagerArms::LoadsCrossbow,
        "minecraft:pillager" if holds_crossbow(world, entity) => IllagerArms::HoldsCrossbow,
        "minecraft:pillager" if angry => IllagerArms::Attacks,
        "minecraft:pillager" => IllagerArms::Hanging,
        "minecraft:vindicator" if angry => IllagerArms::Attacks,
        "minecraft:evoker" | "minecraft:illusioner" if casts => IllagerArms::Casts,
        "minecraft:illusioner" if angry => IllagerArms::Aims,
        "minecraft:vindicator" | "minecraft:evoker" if on(RAIDER_CELEBRATES) => {
            IllagerArms::Celebrates
        }
        "minecraft:vindicator" | "minecraft:evoker" | "minecraft:illusioner" => {
            IllagerArms::Crossed
        }
        _ => IllagerArms::Hanging,
    }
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
            let charge = crossbow_charge_ticks(stack, |id| {
                world.registries.name("minecraft:enchantment", id)
            })
            .max(1) as f32;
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
    use super::lifts_arm;

    #[test]
    fn a_pillager_lifts_its_arms_only_for_a_crossbow() {
        let pillager = |item| lifts_arm("minecraft:pillager", item);
        assert!(pillager(Some("minecraft:crossbow")) && pillager(Some("minecraft:crossbow_arrow")));
        assert!(!pillager(Some("minecraft:iron_spear")) && !pillager(None));
        assert!(lifts_arm("minecraft:zombie", Some("minecraft:iron_spear")));
    }
}
