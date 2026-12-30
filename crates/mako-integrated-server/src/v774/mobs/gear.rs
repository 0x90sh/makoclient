//! What zombies and skeletons wear and hold when they appear, and what of it a player gets.
//!
//! The chances are those of the Wiki (Difficulty, Zombie, Skeleton, Enchanting mechanics); the costs
//! and weights of the enchantments are those of the game's data files. Both were compared with
//! 76,050 monsters of the real server (`1.21.11-mob-gear` and `-2`, Oracle runs 52335942700 and
//! 52342336122).

use mako_protocol::Packet;
use mako_protocol::v774::entities::clientbound::EntityEvent;
use mako_protocol::v774::slot::clientbound::SetEquipment;
use mako_protocol::v774::slot::{DataComponent, Slot};
use mako_world_v774::ItemRegistry;

use super::super::item_data::{Budget, from_saved, to_saved};
use super::super::items::Rng;
use super::super::save::SavedSlotV774;
use super::{Difficulty, MobKind, armour_piece};

/// The main hand, feet, legs, chest and head in the packets.
const SLOTS: [u8; 5] = [0, 2, 3, 4, 5];
const HAND: usize = 0;
const HEAD: usize = 4;
/// The event that a helmet broke.
const HELMET_BREAKS: i8 = 49;
const PIECES: [&str; 5] = ["", "boots", "leggings", "chestplate", "helmet"];

/// Materials of armour with their share in percent and their enchantability.
const MATERIALS: [(&str, f64, u32); 6] = [
    ("golden", 33.29, 25),
    ("copper", 32.23, 8),
    ("leather", 23.60, 15),
    ("chainmail", 9.73, 12),
    ("iron", 1.10, 9),
    ("diamond", 0.04, 10),
];
const IRON_TOOL_ENCHANTABILITY: u32 = 14;
const BOW_ENCHANTABILITY: u32 = 1;

const ARMOUR_CHANCE: f64 = 0.15;
const ARMOUR_ENCHANTED: f64 = 0.5;
const WEAPON_ENCHANTED: f64 = 0.25;
const DROP_CHANCE: f64 = 0.085;
const DROP_CHANCE_PER_LOOTING: f64 = 0.01;
/// What a mob's equipment is enchanted with costs from 5 to 5 + 17 levels
/// (`enchantment_provider/mob_spawn_equipment.json`).
const LEAST_COST: u32 = 5;
const COST_SPAN: f64 = 17.0;

const FEET: u8 = 1 << 1;
const LEGS: u8 = 1 << 2;
const CHEST: u8 = 1 << 3;
const TOP: u8 = 1 << 4;
const SWORD: u8 = 1 << 5;
const SPEAR: u8 = 1 << 6;
const SHOVEL: u8 = 1 << 7;
const BOW: u8 = 1;
const WORN: u8 = FEET | LEGS | CHEST | TOP;
const BLADE: u8 = SWORD | SPEAR;

/// One enchantment of `#minecraft:on_mob_spawn_equipment` that fits one of the items above.
struct Enchantment {
    /// Its number in the real client's list.
    id: i32,
    weight: u32,
    most: i32,
    /// The least and the greatest cost of its first level, and what each further level adds.
    least: [i32; 2],
    greatest: [i32; 2],
    on: u8,
    /// Enchantments of the same group exclude each other; 0 is none.
    group: u8,
}

const fn enchantment(
    id: i32,
    weight: u32,
    most: i32,
    least: [i32; 2],
    greatest: [i32; 2],
    on: u8,
    group: u8,
) -> Enchantment {
    Enchantment {
        id,
        weight,
        most,
        least,
        greatest,
        on,
        group,
    }
}

const SHARPNESS: i32 = 33;
const PROTECTION: i32 = 28;

const ENCHANTMENTS: [Enchantment; 24] = [
    enchantment(PROTECTION, 10, 4, [1, 11], [12, 11], WORN, 1),
    // Fire, blast and projectile protection.
    enchantment(11, 5, 4, [10, 8], [18, 8], WORN, 1),
    enchantment(3, 2, 4, [5, 8], [13, 8], WORN, 1),
    enchantment(27, 5, 4, [3, 6], [9, 6], WORN, 1),
    // Feather falling, respiration, aqua affinity, thorns, depth strider.
    enchantment(9, 5, 4, [5, 6], [11, 6], FEET, 0),
    enchantment(31, 2, 3, [10, 10], [40, 10], TOP, 0),
    enchantment(0, 2, 1, [1, 0], [41, 0], TOP, 0),
    enchantment(39, 1, 3, [10, 20], [60, 20], CHEST, 0),
    enchantment(7, 2, 3, [10, 10], [25, 10], FEET, 0),
    enchantment(SHARPNESS, 10, 5, [1, 11], [21, 11], BLADE, 2),
    // Smite, bane of arthropods, knockback, fire aspect, looting, sweeping edge.
    enchantment(35, 5, 5, [5, 8], [25, 8], BLADE, 2),
    enchantment(1, 5, 5, [5, 8], [25, 8], BLADE, 2),
    enchantment(17, 5, 2, [5, 20], [55, 20], BLADE, 0),
    enchantment(10, 2, 2, [10, 20], [60, 20], BLADE, 0),
    enchantment(18, 2, 3, [15, 9], [65, 9], BLADE, 0),
    enchantment(37, 2, 3, [5, 9], [20, 9], SWORD, 0),
    // Efficiency, silk touch, fortune.
    enchantment(8, 10, 5, [1, 10], [51, 10], SHOVEL, 0),
    enchantment(34, 1, 1, [15, 0], [65, 0], SHOVEL, 3),
    enchantment(13, 2, 3, [15, 9], [65, 9], SHOVEL, 3),
    // Unbreaking, power, punch, flame, infinity, lunge.
    enchantment(40, 5, 3, [5, 8], [55, 8], WORN | BLADE | SHOVEL | BOW, 0),
    enchantment(26, 10, 5, [1, 10], [16, 10], BOW, 0),
    enchantment(29, 2, 2, [12, 20], [37, 20], BOW, 0),
    enchantment(12, 2, 1, [20, 0], [50, 0], BOW, 0),
    enchantment(16, 1, 1, [20, 0], [50, 0], BOW, 0),
];
const LUNGE: Enchantment = enchantment(21, 5, 3, [5, 8], [25, 8], SPEAR, 0);

/// How hard monsters are at this time of the world, from 0 to 1 (Wiki: Difficulty, clamped regional
/// difficulty). How long players have been in the chunk is left out, because the world does not
/// keep it.
pub fn hardship(difficulty: Difficulty, time_of_day: i64) -> f64 {
    const MOON: [f64; 8] = [1.0, 0.75, 0.5, 0.25, 0.0, 0.25, 0.5, 0.75];
    let level = f64::from(difficulty.index());
    let late = ((time_of_day as f64 - 72_000.0) / 1_440_000.0).clamp(0.0, 1.0) * 0.25;
    let day = time_of_day.div_euclid(super::DAY_LENGTH).rem_euclid(8);
    let mut moon = (MOON[day as usize] * 0.25).min(late);
    if difficulty == Difficulty::Easy {
        moon *= 0.5;
    }
    ((level * (0.75 + late + moon) - 2.0) / 2.0).clamp(0.0, 1.0)
}

fn below(rng: &mut Rng, count: u32) -> u32 {
    ((rng.unit() * f64::from(count)) as u32).min(count.saturating_sub(1))
}

/// The enchantments an item gets for `cost` levels (Wiki: Enchanting mechanics).
fn enchant(on: u8, enchantability: u32, cost: u32, rng: &mut Rng) -> Vec<(i32, i32)> {
    let part = enchantability / 4 + 1;
    let cost = cost + 1 + below(rng, part) + below(rng, part);
    let mut cost = ((f64::from(cost) * (1.0 + rng.triangle(0.15))).round() as i32).max(1);
    let mut fitting: Vec<(&Enchantment, i32)> = ENCHANTMENTS
        .iter()
        .chain(std::iter::once(&LUNGE))
        .filter(|one| one.on & on != 0)
        .filter_map(|one| {
            let at = |costs: [i32; 2], level: i32| costs[0] + (level - 1) * costs[1];
            let level = (1..=one.most)
                .rev()
                .find(|level| (at(one.least, *level)..=at(one.greatest, *level)).contains(&cost))?;
            Some((one, level))
        })
        .collect();
    let mut chosen = Vec::new();
    loop {
        let total: u32 = fitting.iter().map(|(one, _)| one.weight).sum();
        let mut roll = below(rng, total);
        let Some(&(one, level)) = fitting.iter().find(|(one, _)| {
            let hit = roll < one.weight;
            roll = roll.wrapping_sub(one.weight);
            hit
        }) else {
            return chosen;
        };
        chosen.push((one.id, level));
        fitting.retain(|(other, _)| {
            other.id != one.id && (other.group == 0 || other.group != one.group)
        });
        if below(rng, 50) as i32 > cost {
            return chosen;
        }
        cost /= 2;
    }
}

/// What one monster wears and holds.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Gear {
    worn: [Option<Slot>; 5],
    /// Armour points and toughness of all pieces.
    pub armour: (f32, f32),
}

impl Gear {
    fn of(worn: [Option<Slot>; 5], items: &ItemRegistry) -> Self {
        let mut armour = (0.0, 0.0);
        for piece in worn[1..].iter().flatten() {
            let name = u16::try_from(piece.item_id).ok();
            let name = name.and_then(|id| items.name(id)).unwrap_or_default();
            let (points, toughness) = armour_piece(name);
            armour.0 += points;
            armour.1 += toughness;
        }
        Self { worn, armour }
    }

    /// What a monster appears with. An item the registry does not know is left out.
    pub fn roll(
        kind: MobKind,
        difficulty: Difficulty,
        time_of_day: i64,
        items: &ItemRegistry,
        rng: &mut Rng,
    ) -> Self {
        let hardship = hardship(difficulty, time_of_day);
        let hard = difficulty == Difficulty::Hard;
        let mut worn: [Option<Slot>; 5] = Default::default();
        if !matches!(kind, MobKind::Zombie | MobKind::Skeleton) {
            return Self::default();
        }
        let dress = |name: &str, on: u8, enchantability: u32, chance: f64, rng: &mut Rng| {
            let mut piece = Slot {
                count: 1,
                item_id: i32::from(items.index(name)?),
                added: Vec::new(),
                removed: Vec::new(),
            };
            if rng.unit() < chance * hardship {
                let cost = LEAST_COST + below(rng, (COST_SPAN * hardship) as u32 + 1);
                let list = enchant(on, enchantability, cost, rng);
                if !list.is_empty() {
                    piece.added.push(DataComponent::Enchantments(list));
                }
            }
            Some(piece)
        };
        if rng.unit() < ARMOUR_CHANCE * hardship {
            let mut roll = rng.unit() * MATERIALS.iter().map(|(_, share, _)| share).sum::<f64>();
            let (material, _, enchantability) = *MATERIALS
                .iter()
                .find(|(_, share, _)| {
                    roll -= share;
                    roll < 0.0
                })
                .unwrap_or(&MATERIALS[0]);
            let another = if hard { 0.9 } else { 0.75 };
            for at in (1..=HEAD).rev() {
                let name = format!("minecraft:{material}_{}", PIECES[at]);
                worn[at] = dress(&name, 1 << at, enchantability, ARMOUR_ENCHANTED, rng);
                if rng.unit() >= another {
                    break;
                }
            }
        }
        let held = match kind {
            MobKind::Skeleton => Some(("minecraft:bow", BOW, BOW_ENCHANTABILITY)),
            _ if rng.unit() < if hard { 0.05 } else { 0.01 } => {
                let (name, on) = match below(rng, 6) {
                    0 => ("minecraft:iron_sword", SWORD),
                    1 => ("minecraft:iron_spear", SPEAR),
                    _ => ("minecraft:iron_shovel", SHOVEL),
                };
                Some((name, on, IRON_TOOL_ENCHANTABILITY))
            }
            _ => None,
        };
        if let Some((name, on, enchantability)) = held {
            worn[HAND] = dress(name, on, enchantability, WEAPON_ENCHANTED, rng);
        }
        Self::of(worn, items)
    }

    pub fn payload(&self, entity_id: i32) -> Option<Vec<u8>> {
        let slots: Vec<(u8, Slot)> = SLOTS
            .into_iter()
            .zip(&self.worn)
            .filter_map(|(slot, piece)| Some((slot, piece.clone()?)))
            .collect();
        if slots.is_empty() {
            return None;
        }
        (SetEquipment { entity_id, slots }).encode().ok()
    }

    pub fn has_helmet(&self) -> bool {
        self.worn[HEAD].is_some()
    }

    /// Wears the helmet down by one, or takes it away when it is worn out, and tells the clients
    /// (`1.21.11-mob-gear-3/b_hats`, Oracle run 52352841633: 28 helmets).
    pub fn wear_helmet(&mut self, entity_id: i32, items: &ItemRegistry) -> Vec<Vec<u8>> {
        let mut worn = std::mem::take(&mut self.worn);
        worn[HEAD] = worn[HEAD].take().and_then(|mut piece| {
            let damage = piece.damage().unwrap_or(0) + 1;
            set_damage(&mut piece, damage);
            (damage < durability(&piece, items)).then_some(piece)
        });
        *self = Self::of(worn, items);
        let broken = self.worn[HEAD].is_none().then_some(EntityEvent {
            entity_id,
            status: HELMET_BREAKS,
        });
        let helmet = self.worn[HEAD].clone().unwrap_or(Slot::empty());
        let slots = vec![(SLOTS[HEAD], helmet)];
        let shown = (SetEquipment { entity_id, slots }).encode().ok();
        let broken = broken.and_then(|event| event.encode().ok());
        broken.into_iter().chain(shown).collect()
    }

    /// What it adds to the damage of a blow.
    pub fn attack(&self, items: &ItemRegistry) -> f32 {
        let Some(weapon) = &self.worn[HAND] else {
            return 0.0;
        };
        let name = u16::try_from(weapon.item_id).ok();
        let base = match name.and_then(|id| items.name(id)) {
            Some("minecraft:iron_sword") => 5.0,
            Some("minecraft:iron_shovel") => 3.5,
            Some("minecraft:iron_spear") => 2.0,
            _ => return 0.0,
        };
        base + match level(weapon, SHARPNESS) {
            0 => 0.0,
            level => 0.5 * level as f32 + 0.5,
        }
    }

    /// The part of the damage its enchantments leave (Wiki: Armor, 4 % for each level of
    /// protection).
    pub fn protection(&self) -> f32 {
        let levels: i32 = self.worn[1..]
            .iter()
            .flatten()
            .map(|piece| level(piece, PROTECTION))
            .sum();
        1.0 - levels.clamp(0, 20) as f32 / 25.0
    }

    /// What falls down when a player killed the monster, still new, and the experience for what
    /// does not.
    pub fn drops(&self, looting: i32, rng: &mut Rng) -> (Vec<Slot>, i32) {
        let chance = DROP_CHANCE + DROP_CHANCE_PER_LOOTING * f64::from(looting);
        let mut dropped = Vec::new();
        let mut experience = 0;
        for piece in self.worn.iter().flatten() {
            if rng.unit() < chance {
                dropped.push(piece.clone());
            } else {
                experience += 1 + below(rng, 3) as i32;
            }
        }
        (dropped, experience)
    }

    pub fn to_saved(&self, items: &ItemRegistry, budget: &mut Budget) -> Vec<SavedSlotV774> {
        let pieces = SLOTS.into_iter().zip(&self.worn);
        pieces
            .filter_map(|(slot, piece)| {
                Some(SavedSlotV774 {
                    slot: i64::from(slot),
                    stack: to_saved(piece.as_ref()?, items, budget)?,
                })
            })
            .collect()
    }

    pub fn from_saved(saved: &[SavedSlotV774], items: &ItemRegistry) -> Self {
        let mut worn: [Option<Slot>; 5] = Default::default();
        for piece in saved {
            if let Some(at) = SLOTS.iter().position(|slot| i64::from(*slot) == piece.slot) {
                worn[at] = from_saved(&piece.stack, items);
            }
        }
        Self::of(worn, items)
    }
}

fn level(piece: &Slot, enchantment: i32) -> i32 {
    let list = piece.enchantments().unwrap_or_default();
    let found = list.iter().find(|(id, _)| *id == enchantment);
    found.map_or(0, |(_, level)| *level)
}

/// A dropped piece is worn: a random share of a random share of its durability is left.
pub fn wear(piece: &mut Slot, items: &ItemRegistry, rng: &mut Rng) {
    let most = durability(piece, items);
    if most <= 0 {
        return;
    }
    let share = 1 + below(rng, (most - 3).max(1).unsigned_abs());
    set_damage(piece, most - below(rng, share) as i32);
}

fn durability(piece: &Slot, items: &ItemRegistry) -> i32 {
    let entry = u16::try_from(piece.item_id).ok();
    let entry = entry.and_then(|id| items.item(id));
    entry.map_or(0, |entry| entry.max_damage)
}

fn set_damage(piece: &mut Slot, damage: i32) {
    piece
        .added
        .retain(|part| !matches!(part, DataComponent::Damage(_)));
    piece.added.insert(0, DataComponent::Damage(damage));
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::error::Error;

    use super::super::tests::{Fixture, player, quiet};
    use super::super::{DAMAGE_PLAYER_ATTACK, Mob, MobOutput, Mobs};
    use super::*;

    const TOOLS: [&str; 4] = ["bow", "iron_sword", "iron_spear", "iron_shovel"];

    fn items() -> ItemRegistry {
        let armour = MATERIALS.iter().flat_map(|(material, _, _)| {
            let pieces = PIECES[1..].iter();
            pieces.map(move |piece| format!("{material}_{piece}"))
        });
        let names: Vec<String> = armour.chain(TOOLS.map(str::to_owned)).collect();
        let entries: Vec<String> = names
            .iter()
            .map(|name| {
                format!(r#""minecraft:{name}": {{"components": {{"minecraft:max_damage": 165}}}}"#)
            })
            .collect();
        ItemRegistry::from_items_report(format!("{{{}}}", entries.join(",")).as_bytes()).unwrap()
    }

    fn count(gear: &Gear, items: &ItemRegistry, counts: &mut BTreeMap<String, f64>) {
        let mut add = |key: String| *counts.entry(key).or_default() += 1.0;
        let name = |piece: &Slot| {
            let name = items.name(piece.item_id as u16).unwrap();
            name.trim_start_matches("minecraft:").to_owned()
        };
        let pieces = gear.worn[1..].iter().flatten().count();
        add(format!("pieces {pieces}"));
        for (at, piece) in gear.worn.iter().enumerate() {
            let Some(piece) = piece else {
                if at == HAND {
                    add("held nothing".into());
                }
                continue;
            };
            let name = name(piece);
            let short = match name.rsplit_once('_') {
                Some((material, short)) if at != HAND => {
                    if at == HEAD {
                        add(format!("material {material}"));
                    }
                    short.to_owned()
                }
                _ => {
                    add(format!("held {name}"));
                    name
                }
            };
            let list = piece.enchantments().unwrap_or_default();
            let state = if list.is_empty() {
                "plain"
            } else {
                "enchanted"
            };
            add(format!("{state} {short}"));
            for (id, level) in list {
                add(format!("{short} {id} {level}"));
            }
        }
    }

    /// 57,750 monsters of the real server (Oracle run 52335942700) against ten times as many of
    /// ours: every count, from how much they wear to the level of each enchantment.
    #[test]
    fn monsters_are_dressed_as_often_and_as_well_as_the_real_ones() -> Result<(), Box<dyn Error>> {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../mako-difftest/traces/1.21.11-mob-gear/table.json"
        );
        let table: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path)?)?;
        let items = items();
        let mut rng = Rng::new(9);
        // Scenes of the same settings count as one.
        let mut settings: BTreeMap<_, (i64, BTreeMap<String, f64>)> = BTreeMap::new();
        for scene in table["scenes"].as_array().ok_or("scenes")? {
            let text = |key: &str| scene[key].as_str().ok_or("text");
            let time = scene["time"].as_i64().ok_or("time")?;
            let (monsters, counts) = settings
                .entry((text("kind")?, text("difficulty")?, time))
                .or_default();
            *monsters += scene["monsters"].as_i64().ok_or("monsters")?;
            for (key, count) in scene["counts"].as_object().ok_or("counts")? {
                *counts.entry(key.clone()).or_default() += count.as_f64().ok_or("count")?;
            }
        }
        for (setting, (monsters, real)) in &settings {
            let (kind, difficulty, time) = *setting;
            let kind = MobKind::from_name(kind).ok_or("kind")?;
            let difficulty = Difficulty::from_name(difficulty).ok_or("difficulty")?;
            let mut ours = BTreeMap::new();
            for _ in 0..monsters * 10 {
                let gear = Gear::roll(kind, difficulty, time, &items, &mut rng);
                count(&gear, &items, &mut ours);
            }
            let (mut chi, mut cells) = (0.0, 0.0);
            let keys: BTreeSet<&String> = ours.keys().chain(real.keys()).collect();
            for key in keys {
                let expected = ours.get(key).copied().unwrap_or(0.0) / 10.0;
                let found = real.get(key).copied().unwrap_or(0.0);
                if expected < 5.0 {
                    assert!(found < 20.0, "{setting:?} {key}: {found}, ours {expected}");
                    continue;
                }
                let off = (found - expected).powi(2) / (expected * 1.1);
                assert!(off < 16.0, "{setting:?} {key}: {found}, ours {expected}");
                chi += off;
                cells += 1.0;
            }
            println!("{setting:?}: chi square {chi:.0} for {cells} cells");
            assert!(chi < cells * 1.5 + 10.0, "{setting:?}: {chi} for {cells}");
        }
        Ok(())
    }

    /// 3,900 zombies in iron, killed with and without Looting III: how often each piece fell down and
    /// how worn it was (Kolmogorov and Smirnov, 1 % level).
    #[test]
    fn dropped_pieces_are_as_many_and_as_worn_as_the_real_ones() -> Result<(), Box<dyn Error>> {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../mako-difftest/traces/1.21.11-mob-gear/table.json"
        );
        let table: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path)?)?;
        let mut rng = Rng::new(3);
        let rows = table["drops"].as_array().ok_or("drops")?;
        assert_eq!(rows.len(), 10);
        for row in rows {
            let name = row["item"].as_str().ok_or("item")?;
            let most = row["durability"].as_i64().ok_or("durability")? as i32;
            let report = format!(
                r#"{{"minecraft:air": {{}}, "{name}": {{"components": {{"minecraft:max_damage": {most}}}}}}}"#
            );
            let items = ItemRegistry::from_items_report(report.as_bytes())?;
            let piece = Slot {
                count: 1,
                item_id: i32::from(items.index(name).ok_or("index")?),
                added: Vec::new(),
                removed: Vec::new(),
            };
            let gear = Gear::of([Some(piece), None, None, None, None], &items);
            let looting = row["looting"].as_i64().ok_or("looting")? as i32;
            let mut ours = Vec::new();
            const ROLLS: usize = 100_000;
            for _ in 0..ROLLS {
                for mut piece in gear.drops(looting, &mut rng).0 {
                    wear(&mut piece, &items, &mut rng);
                    ours.push(piece.damage().ok_or("damage")?);
                }
            }
            let real = row["damage"].as_array().ok_or("damage")?;
            let real: Vec<i32> = real
                .iter()
                .filter_map(|v| Some(v.as_i64()? as i32))
                .collect();
            let zombies = row["zombies"].as_f64().ok_or("zombies")?;
            let expected = ours.len() as f64 / ROLLS as f64 * zombies;
            let found = real.len() as f64;
            assert!(
                (found - expected).abs() < 3.0 * expected.sqrt(),
                "{name} {looting}: {found}, ours {expected}"
            );
            let share = |list: &[i32], most: i32| {
                list.iter().filter(|damage| **damage <= most).count() as f64 / list.len() as f64
            };
            let off = (0..=most)
                .map(|damage| (share(&real, damage) - share(&ours, damage)).abs())
                .fold(0.0, f64::max);
            assert!(
                off * found.sqrt() < 1.63,
                "{name} {looting}: {off} of {found}"
            );
        }
        Ok(())
    }

    /// What a player without armour lost by each blow (`1.21.11-mob-gear-3/a_weapons`, Oracle run
    /// 52352841633).
    #[test]
    fn a_weapon_adds_what_it_does_on_the_real_server() {
        const REAL: [(&str, [f32; 3]); 3] = [
            ("", [2.5, 3.0, 4.5]),
            ("iron_sword", [5.0, 8.0, 12.0]),
            ("iron_shovel", [4.25, 6.5, 9.75]),
        ];
        let items = items();
        for (weapon, real) in REAL {
            let mut worn: [Option<Slot>; 5] = Default::default();
            worn[HAND] = items
                .index(&format!("minecraft:{weapon}"))
                .map(|index| Slot {
                    count: 1,
                    item_id: i32::from(index),
                    added: Vec::new(),
                    removed: Vec::new(),
                });
            let blow = MobKind::Zombie.melee_damage() + Gear::of(worn, &items).attack(&items);
            let levels = [Difficulty::Easy, Difficulty::Normal, Difficulty::Hard];
            assert_eq!(levels.map(|level| level.scale(blow)), real, "{weapon}");
        }
    }

    /// 28 real helmets with five points left: each point is shown, and the fifth sends the event and
    /// an empty slot.
    #[test]
    fn a_worn_out_helmet_breaks_like_the_real_one() -> Result<(), Box<dyn Error>> {
        let items = items();
        let mut helmet = Slot {
            count: 1,
            item_id: i32::from(items.index("minecraft:iron_helmet").ok_or("helmet")?),
            added: Vec::new(),
            removed: Vec::new(),
        };
        set_damage(&mut helmet, 160);
        let mut gear = Gear::of([None, None, None, None, Some(helmet)], &items);
        for damage in 161..165 {
            let sent = gear.wear_helmet(7, &items);
            assert_eq!(sent.len(), 1);
            let shown = SetEquipment::decode(&sent[0])?;
            assert_eq!(shown.slots[0].1.damage(), Some(damage));
        }
        let sent = gear.wear_helmet(7, &items);
        assert_eq!(sent.len(), 2);
        let event = EntityEvent::decode(&sent[0])?;
        assert_eq!((event.entity_id, event.status), (7, 49));
        let shown = SetEquipment::decode(&sent[1])?;
        assert_eq!((shown.slots[0].0, shown.slots[0].1.count), (5, 0));
        assert!(!gear.has_helmet());
        assert_eq!(gear.armour, (0.0, 0.0));
        Ok(())
    }

    /// Six skeletons with helmets at noon: none caught fire in 300 ticks and none ran to the roof
    /// (`1.21.11-mobs-sun/sun_helmet`, run 52341356066). How fast helmets wear is from
    /// `1.21.11-mob-gear-2/d_sun`, run 52342336122: 740 times in 38,790 ticks.
    #[test]
    fn a_helmet_keeps_the_sun_off_and_nobody_runs_from_it() {
        let items = items();
        let mut fx = Fixture::new();
        let ground = fx.surface();
        let mut mobs = quiet();
        for x in 0..6 {
            mobs.spawn(MobKind::Skeleton, [f64::from(x) * 4.0, ground, 0.5], 0.0);
        }
        for mob in &mut mobs.list {
            let helmet = items.index("minecraft:iron_helmet").map(|index| Slot {
                count: 1,
                item_id: i32::from(index),
                added: Vec::new(),
                removed: Vec::new(),
            });
            mob.gear = Some(Gear::of([None, None, None, None, helmet], &items));
        }
        let players = [player([0.5, ground, -60.5])];
        for _ in 0..300 {
            let mut ctx = fx.ctx();
            ctx.items = &items;
            mobs.tick(&mut ctx, &players, 6000, &mut MobOutput::default());
            let calm = |mob: &Mob| mob.burning == 0 && mob.refuge.is_none();
            assert!(mobs.list.iter().all(calm));
        }
        let helmets = mobs.list.iter().filter_map(|mob| mob.gear.as_ref());
        let worn = helmets.map(|gear| gear.worn[HEAD].as_ref().and_then(Slot::damage));
        let worn: i32 = worn.map(Option::unwrap_or_default).sum();
        // 34 in the recording's proportion.
        assert!((18..=54).contains(&worn), "worn {worn} times");
    }

    /// What a player's blow of 4, 8 and 16 costs a zombie in no armour, five materials and iron with
    /// Protection IV (`1.21.11-mob-gear-2/e_armour`, Oracle run 52342336122, two zombies each).
    #[test]
    fn armour_softens_a_blow_as_on_the_real_server() {
        const REAL: [(&str, i32, [f32; 3]); 7] = [
            ("", 0, [3.936, 7.872, 15.744]),
            ("leather", 0, [2.88, 6.4, 14.848]),
            ("copper", 0, [2.4, 5.44, 13.44]),
            ("golden", 0, [2.24, 5.12, 12.8]),
            ("iron", 0, [1.6, 3.84, 10.24]),
            ("diamond", 0, [0.8, 1.6, 4.48]),
            ("iron", 4, [0.576, 1.3824, 3.6864]),
        ];
        let items = items();
        let mut mobs = Mobs::new(1);
        for (material, protection, real) in REAL {
            let mut worn: [Option<Slot>; 5] = Default::default();
            for (at, piece) in PIECES.iter().enumerate().skip(1) {
                let index = items.index(&format!("minecraft:{material}_{piece}"));
                worn[at] = index.map(|index| Slot {
                    count: 1,
                    item_id: i32::from(index),
                    added: vec![DataComponent::Enchantments(vec![(PROTECTION, protection)])],
                    removed: Vec::new(),
                });
            }
            for (amount, real) in [4.0, 8.0, 16.0].into_iter().zip(real) {
                let mut zombie = Mob::new(5, MobKind::Zombie, [0.0; 3], 0.0, 1);
                zombie.gear = Some(Gear::of(worn.clone(), &items));
                let mut out = MobOutput::default();
                mobs.damage_mob(
                    &mut zombie,
                    amount,
                    DAMAGE_PLAYER_ATTACK,
                    None,
                    None,
                    &mut out,
                );
                let lost = 20.0 - zombie.health;
                assert!(
                    (lost - real).abs() < 1e-4,
                    "{material} {amount}: {lost}, real {real}"
                );
            }
        }
    }
}
