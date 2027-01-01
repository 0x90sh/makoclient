//! What weapons and their enchantments do to the mobs of an own world of 1.8.9, against
//! `mako-difftest/traces/1.8.9-weapons.json`: the real server, asked with `tools/server-probe/hoe189.py`.

use std::collections::BTreeMap;

use mako_integrated_server::{GameMode, SavedMob};
use mako_world::{Enchantment, ItemStack};
use serde_json::Value;

use super::own_hand::OwnWorld;
use super::*;
use crate::mobs::Species;

const DIAMOND_SWORD: u16 = 276;
const SHARPNESS: i16 = 16;
const KNOCKBACK: i16 = 19;
const FIRE_ASPECT: i16 = 20;
const LOOTING: i16 = 21;

fn recording() -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../mako-difftest/traces/1.8.9-weapons.json");
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

fn species(name: &str) -> Species {
    match name {
        "Pig" => Species::Pig,
        "Cow" => Species::Cow,
        "Sheep" => Species::Sheep,
        "Chicken" => Species::Chicken,
        "Squid" => Species::Squid,
        "Wolf" => Species::Wolf,
        "MushroomCow" => Species::Mooshroom,
        "Ozelot" => Species::Ocelot,
        "EntityHorse" => Species::Horse,
        "Rabbit" => Species::Rabbit,
        "Zombie" => Species::Zombie,
        "Skeleton" => Species::Skeleton,
        "Creeper" => Species::Creeper,
        "Spider" => Species::Spider,
        other => panic!("{other}"),
    }
}

fn weapon(item: u16, enchantments: &[(i16, i16)]) -> ItemStack {
    let mut stack = ItemStack::new(item, 1, 0);
    stack.enchantments = enchantments
        .iter()
        .map(|&(id, level)| Enchantment { id, level })
        .collect();
    stack
}

/// An arena of stone at night, without other mobs, and whether the player sprints when they hit.
struct Arena(OwnWorld, bool);

impl Arena {
    fn new() -> Self {
        let mut own = OwnWorld::new(GameMode::Survival);
        own.app.survival.as_mut().unwrap().set_time(18_000);
        let mut arena = Self(own, false);
        arena.empty();
        arena
    }

    /// No mob is left, also not as a body that still moves to its place. Orbs go too: until O6 is fixed they
    /// take the numbers of mobs.
    fn empty(&mut self) {
        let app = &mut self.0.app;
        app.mobs.clear();
        app.mobs.set_spawning(false);
        let bodies: Vec<i32> = app
            .world
            .entities
            .iter()
            .filter(|(_, entity)| {
                matches!(
                    entity.kind,
                    EntityKind::Mob { .. } | EntityKind::XpOrb { .. }
                )
            })
            .map(|(id, _)| *id)
            .collect();
        for id in bodies {
            app.world.entities.remove(id);
        }
    }

    fn place(&self) -> [f64; 3] {
        self.0.at([0, 0, 2]).map(f64::from)
    }

    fn mob(&self) -> Option<SavedMob> {
        self.0.app.mobs.saved(self.place()).mobs.first().cloned()
    }

    /// One blow at a fresh mob two blocks away; the mob after it, or nothing when it died.
    fn strike(&mut self, species: Species, weapon: Option<ItemStack>) -> Option<SavedMob> {
        self.empty();
        let own = &mut self.0;
        own.stand();
        own.hold(weapon);
        let [x, y, z] = own.at([0, 0, 2]).map(f64::from);
        own.app
            .mobs
            .spawn_egg(species, [x + 0.5, y, z + 0.1], false)
            .unwrap();
        own.ticks(1);
        let at = self.mob().unwrap().position;
        let middle = species.size().1 / 2.0;
        let own = &mut self.0;
        own.aim([at[0] - x, at[1] - y + middle, at[2] - z + 2.0]);
        own.app.sim.player.sprinting = self.1;
        own.app.clicks = 1;
        own.ticks(1);
        self.mob()
    }

    fn lost(&mut self, species: Species, weapon: Option<ItemStack>) -> f64 {
        f64::from(species.max_health()) - self.strike(species, weapon).map_or(0.0, |mob| mob.health)
    }

    /// Every item that lies there or was picked up, but not the weapon. Items on the ground join each other.
    fn items(&self) -> BTreeMap<u16, u32> {
        let mut found = BTreeMap::new();
        let world = &self.0.app.world;
        for (_, entity) in world.entities.iter() {
            if let (EntityKind::Object { kind: 2, .. }, Some(stack)) =
                (entity.kind, &entity.equipment[mako_world::SLOT_HELD])
            {
                *found.entry(stack.item).or_insert(0) += u32::from(entity.count);
            }
        }
        for slot in 0..mako_world::inventory::PLAYER_WINDOW_SLOTS {
            if let Some(stack) = world
                .inventory
                .slot(slot)
                .filter(|s| s.item != DIAMOND_SWORD)
            {
                *found.entry(stack.item).or_insert(0) += u32::from(stack.count);
            }
        }
        found
    }
}

/// "Zombie, diamond sword Smite 3", "Zombie, fist", "Skeleton, 267" or "Zombie, 261 Sharpness 5".
fn parse(key: &str) -> (Species, Option<ItemStack>) {
    let (mob, held) = key.split_once(", ").unwrap();
    let held = held.replace("diamond sword", "276");
    let words: Vec<&str> = held.split(' ').collect();
    let enchantments: Vec<_> = words[1..]
        .chunks(2)
        .map(|pair| {
            let id = match pair[0] {
                "Sharpness" => SHARPNESS,
                "Smite" => 17,
                "Bane" => 18,
                other => panic!("{other}"),
            };
            (id, pair[1].parse().unwrap())
        })
        .collect();
    let stack = (words[0] != "fist").then(|| weapon(words[0].parse().unwrap(), &enchantments));
    (species(mob), stack)
}

#[test]
fn every_weapon_hurts_as_much_as_on_the_real_server() {
    let recording = recording();
    let mut arena = Arena::new();
    let mut wrong = Vec::new();
    for (key, real) in recording["damage"].as_object().unwrap() {
        let (species, stack) = parse(key);
        let real = real.as_f64().unwrap().min(f64::from(species.max_health()));
        let ours = arena.lost(species, stack);
        if (ours - real).abs() > 0.01 {
            wrong.push(format!("{key}: ours {ours:.2}, real {real:.2}"));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} wrong\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

#[test]
fn fire_aspect_sets_a_mob_on_fire() {
    for (level, real) in recording()["fire"].as_object().unwrap() {
        let level: i16 = level.parse().unwrap();
        let stack = weapon(294, &[(FIRE_ASPECT, level)]);
        let burning = Arena::new()
            .strike(Species::Cow, Some(stack))
            .unwrap()
            .burning;
        let real = real.as_i64().unwrap();
        assert!(
            (burning - real).abs() <= 2,
            "level {level}: ours {burning}, real {real}"
        );
    }
}

#[test]
fn a_blow_wears_weapons_but_not_hoes() {
    for (item, real) in recording()["wear of ten blows"].as_object().unwrap() {
        let item: u16 = item.parse().unwrap();
        let mut arena = Arena::new();
        arena.strike(Species::Cow, Some(weapon(item, &[])));
        let worn = i64::from(arena.0.held().unwrap().damage);
        assert_eq!(worn * 10, real.as_i64().unwrap(), "item {item}");
    }
}

#[test]
fn looting_raises_what_a_kill_leaves() {
    const KILLS: u32 = 300;
    let recording = recording();
    let mut wrong = Vec::new();
    for (key, items) in recording["looting"].as_object().unwrap() {
        let (mob, level) = key.split_once(' ').unwrap();
        let (species, level) = (species(mob), level.parse::<i16>().unwrap());
        let mut arena = Arena::new();
        for _ in 0..KILLS {
            let sword = weapon(DIAMOND_SWORD, &[(SHARPNESS, 40), (LOOTING, level)]);
            arena.strike(species, Some(sword));
            arena.0.ticks(1);
        }
        let sums = arena.items();
        for (item, real) in items.as_object().unwrap() {
            let real = real.as_f64().unwrap();
            let item: u16 = item.parse().unwrap();
            let ours = f64::from(sums.get(&item).copied().unwrap_or(0)) / f64::from(KILLS);
            // A kill spreads by about one item, so 300 kills by 0.06 to 0.08; five times that.
            if (ours - real).abs() > 0.4 {
                wrong.push(format!(
                    "{key}, item {item}: ours {ours:.2}, real {real:.2}"
                ));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} wrong\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// How far a cow flies in the first tick after a blow, in blocks.
fn push(level: i16, sprinting: bool) -> f64 {
    let mut arena = Arena::new();
    let list: Vec<_> = (level > 0)
        .then_some((KNOCKBACK, level))
        .into_iter()
        .collect();
    arena.1 = sprinting;
    let after = arena
        .strike(Species::Cow, Some(weapon(294, &list)))
        .unwrap();
    arena.0.ticks(1);
    arena.mob().unwrap().position[2] - after.position[2]
}

#[test]
fn sprinting_and_knockback_push_as_far_as_on_the_real_server() {
    // The speed a standing target gets there, in blocks a tick.
    let plain = push(0, false);
    for (level, sprinting, real) in [
        (0, true, 0.9),
        (1, false, 0.9),
        (1, true, 1.4),
        (2, false, 1.4),
        (2, true, 1.9),
    ] {
        let ours = push(level, sprinting) / plain * 0.4;
        assert!(
            (ours - real).abs() < 0.03,
            "Knockback {level}, {sprinting}: {ours}"
        );
    }
}

/// A zombie beside the player; what its first hit takes.
fn bitten(blocking: bool) -> f32 {
    let mut arena = Arena::new();
    let own = &mut arena.0;
    own.hold(Some(weapon(DIAMOND_SWORD, &[])));
    let [x, y, z] = own.at([0, 0, 0]).map(f64::from);
    own.app
        .mobs
        .spawn_egg(Species::Zombie, [x + 0.5, y, z + 1.4], false)
        .unwrap();
    own.aim([0.5, 1.6, -5.0]);
    own.app.use_held = blocking;
    for _ in 0..200 {
        own.ticks(1);
        let health = own.app.survival.as_ref().unwrap().vitals().health();
        if health < 20.0 {
            return 20.0 - health;
        }
    }
    panic!("the zombie never hit");
}

#[test]
fn a_blocking_sword_halves_a_hit_and_adds_half_a_point() {
    // Real server: 1, 2, 5, 10 and 15 damage become 1, 1.5, 3, 5.5 and 8.
    let open = bitten(false);
    let blocked = bitten(true);
    assert!(
        (blocked - (1.0 + open) / 2.0).abs() < 1e-4,
        "{open} {blocked}"
    );
}

#[test]
fn thorns_hurt_who_hits() {
    // Real server: 262 of 600 and 300 blows at one piece with level 3 came back, with 1 to 4 damage.
    const THORNS: i16 = 7;
    const BLOWS: u32 = 80;
    let mut arena = Arena::new();
    let [x, y, z] = arena.0.at([0, 0, 0]).map(f64::from);
    let (mut blows, mut pricks) = (0, 0);
    while blows < BLOWS {
        arena.empty();
        let own = &mut arena.0;
        let chest = mako_world::inventory::ARMOR_START + 1;
        let plate = weapon(311, &[(THORNS, 3)]);
        own.app.world.inventory.set_slot(chest, Some(plate));
        own.app.survival.as_mut().unwrap().heal(20.0);
        own.stand();
        own.app
            .mobs
            .spawn_egg(Species::Zombie, [x + 0.5, y, z + 1.4], false)
            .unwrap();
        let mut waited = 0;
        while own.app.survival.as_ref().unwrap().vitals().health() >= 20.0 {
            own.ticks(1);
            waited += 1;
            assert!(waited < 400, "the zombie never hit");
        }
        blows += 1;
        let zombie = own.app.mobs.saved([x, y, z]).mobs[0].health;
        if zombie < 20.0 {
            pricks += 1;
            assert!((0.9..=4.0).contains(&(20.0 - zombie)), "{zombie}");
        }
        own.ticks(20);
    }
    let share = f64::from(pricks) / f64::from(BLOWS);
    assert!((share - 0.45).abs() < 0.25, "{share}");
}
