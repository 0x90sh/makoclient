//! The attributes of a player: what its equipment, its keys, its mode and the cold add to the
//! numbers it begins with, and when everybody hears of it. What is told when is what the real
//! server did (`traces/1.21.11-server-attributes`, runs 53168766407 and 53171357394).

use std::borrow::Cow;

use mako_physics_v774::attributes::attribute_value;
use mako_protocol::v774::entities::clientbound::{
    AttributeModifier, EntityAttribute, UpdateAttributes,
};
use mako_protocol::v774::slot::{DataComponent, Slot};
use mako_world_v774::{AttributeInstance, ItemRegistry};
use serde_json::Value;

use super::body::equipment_of;
use super::{FREEZE_TICKS, Output, PlayerMode, Session, SessionError};

/// The attributes in the order of the game's registry, and where a player begins. Those without a
/// number are never told to anybody.
const ATTRIBUTES: [(&str, Option<f64>); 35] = [
    ("minecraft:armor", Some(0.0)),
    ("minecraft:armor_toughness", Some(0.0)),
    ("minecraft:attack_damage", None),
    ("minecraft:attack_knockback", None),
    ("minecraft:attack_speed", Some(4.0)),
    ("minecraft:block_break_speed", Some(1.0)),
    ("minecraft:block_interaction_range", Some(4.5)),
    ("minecraft:burning_time", Some(1.0)),
    ("minecraft:camera_distance", Some(4.0)),
    ("minecraft:explosion_knockback_resistance", Some(0.0)),
    ("minecraft:entity_interaction_range", Some(3.0)),
    ("minecraft:fall_damage_multiplier", Some(1.0)),
    ("minecraft:flying_speed", None),
    ("minecraft:follow_range", None),
    ("minecraft:gravity", Some(0.08)),
    ("minecraft:jump_strength", Some(0.42_f32 as f64)),
    ("minecraft:knockback_resistance", None),
    ("minecraft:luck", Some(0.0)),
    ("minecraft:max_absorption", Some(0.0)),
    ("minecraft:max_health", Some(20.0)),
    ("minecraft:mining_efficiency", Some(0.0)),
    ("minecraft:movement_efficiency", Some(0.0)),
    ("minecraft:movement_speed", Some(0.1_f32 as f64)),
    ("minecraft:oxygen_bonus", Some(0.0)),
    ("minecraft:safe_fall_distance", Some(3.0)),
    ("minecraft:scale", Some(1.0)),
    ("minecraft:sneaking_speed", Some(0.3)),
    ("minecraft:spawn_reinforcements", None),
    ("minecraft:step_height", Some(0.6)),
    ("minecraft:submerged_mining_speed", Some(0.2)),
    ("minecraft:sweeping_damage_ratio", Some(0.0)),
    ("minecraft:tempt_range", None),
    ("minecraft:water_movement_efficiency", Some(0.0)),
    ("minecraft:waypoint_transmit_range", None),
    ("minecraft:waypoint_receive_range", None),
];
const ATTACK_DAMAGE: i32 = 2;
const ATTACK_SPEED: i32 = 4;
pub(super) const BLOCK_BREAK_SPEED: i32 = 5;
pub(super) const BLOCK_RANGE: i32 = 6;
pub(super) const ENTITY_RANGE: i32 = 10;
const MAX_ABSORPTION: i32 = 18;
const MAX_HEALTH: i32 = 19;
pub(super) const MINING_EFFICIENCY: i32 = 20;
pub(super) const MOVEMENT_SPEED: i32 = 22;
const SAFE_FALL_DISTANCE: i32 = 24;
pub(super) const SUBMERGED_MINING_SPEED: i32 = 29;
/// Counted like the others, but no player is ever told (scenes `modifiers_strength` and
/// `modifiers_weakness`, run 53172094533).
const SECRET: (i32, f64) = (ATTACK_DAMAGE, 1.0);
/// What every player is told as soon as it joins.
const TOLD_AT_ONCE: [i32; 3] = [MOVEMENT_SPEED, BLOCK_RANGE, ENTITY_RANGE];

pub(super) const ADD: i8 = 0;
pub(super) const MULTIPLY_TOTAL: i8 = 2;
const OPERATIONS: [&str; 3] = ["add_value", "add_multiplied_base", "add_multiplied_total"];

/// The groups of places a modifier can be for, as the component numbers them. Nothing lies on a
/// player's `body` and `saddle`.
const GROUPS: [&str; 11] = [
    "any", "mainhand", "offhand", "hand", "feet", "legs", "chest", "head", "armor", "body",
    "saddle",
];
const ANY: usize = 0;
/// The groups of each place, in the order of [`Session::equipment`].
const GROUPS_OF: [[usize; 3]; 6] = [
    [ANY, 1, 3],
    [ANY, 2, 3],
    [ANY, 4, 8],
    [ANY, 5, 8],
    [ANY, 6, 8],
    [ANY, 7, 8],
];
const MODIFIERS_ID: i32 = 16;
const MODIFIERS_KEY: &str = "minecraft:attribute_modifiers";

/// A stack with more than this changes nothing: a limit of ours.
const MAX_MODIFIERS: usize = 128;
const MAX_ID_BYTES: usize = 8 * 1024;

const SPRINTING: &str = "minecraft:sprinting";
const SPRINT_SPEED: f64 = 0.3_f32 as f64;
const WALKING_SPEED: f64 = 0.1_f32 as f64;

/// How often changes go out that come without a change of the entity data.
const TELL_TICKS: u64 = 2;

/// Amount and operation.
pub(super) type Change = (f64, i8);

#[derive(Debug)]
struct Known {
    attribute: EntityAttribute,
    /// What base and modifiers come to.
    value: f64,
    changed: bool,
}

impl Known {
    fn count(&mut self) {
        let modifiers = self.attribute.modifiers.iter();
        let modifiers = modifiers.map(|m| (m.id.clone(), (m.amount, m.operation)));
        let instance = AttributeInstance {
            base: self.attribute.base,
            modifiers: modifiers.collect(),
        };
        self.value = attribute_value(name_of(self.attribute.id), &instance);
    }

    fn is_told(&self) -> bool {
        self.attribute.id != SECRET.0
    }
}

fn name_of(id: i32) -> &'static str {
    let entry = usize::try_from(id).ok().and_then(|id| ATTRIBUTES.get(id));
    entry.map_or("", |(name, _)| *name)
}

fn base_of(id: i32) -> Option<f64> {
    if id == SECRET.0 {
        return Some(SECRET.1);
    }
    ATTRIBUTES.get(usize::try_from(id).ok()?)?.1
}

#[derive(Debug)]
pub(super) struct Attributes {
    /// Every attribute the player was ever told about.
    known: Vec<Known>,
    /// A life has begun, and its first packet has the plain numbers.
    begins: bool,
    /// The equipment whose modifiers are in `known`.
    worn: [Slot; 6],
}

impl Default for Attributes {
    fn default() -> Self {
        let mut new = Self {
            known: Vec::new(),
            begins: true,
            worn: Default::default(),
        };
        for id in TOLD_AT_ONCE {
            new.know(id);
        }
        new
    }
}

/// One modifier of a stack: the attribute, and the modifier's id, amount and operation.
type Given<'a> = (i32, &'a str, Change);

/// What `stack` gives in the place `at` of the equipment.
fn given<'a>(items: &'a ItemRegistry, stack: &'a Slot, at: usize) -> Vec<Given<'a>> {
    let groups = GROUPS_OF[at];
    let mut all: Vec<Given<'a>> = Vec::new();
    if stack.is_empty() {
        return all;
    }
    let own = stack.added.iter().find_map(|component| match component {
        DataComponent::AttributeModifiers(list) => Some(list),
        _ => None,
    });
    if let Some(list) = own {
        if list.len() > MAX_MODIFIERS
            || list.iter().map(|m| m.id.len()).sum::<usize>() > MAX_ID_BYTES
        {
            return all;
        }
        let here = list
            .iter()
            .filter(|m| usize::try_from(m.slot).is_ok_and(|group| groups.contains(&group)));
        all.extend(here.filter_map(|m| {
            let operation = i8::try_from(m.operation).ok()?;
            Some((m.attribute_id, m.id.as_str(), (m.value, operation)))
        }));
    } else if !stack.removed.contains(&MODIFIERS_ID) {
        let item = u16::try_from(stack.item_id).ok();
        let item = item.and_then(|id| items.item(id));
        let list = item.and_then(|item| item.components.get(MODIFIERS_KEY)?.as_array());
        all.extend(list.into_iter().flatten().filter_map(|m| {
            let word = |key: &str| m.get(key).and_then(Value::as_str);
            let number = |list: &[&str], word: &str| list.iter().position(|name| *name == word);
            let group = word("slot").map_or(Some(ANY), |slot| number(&GROUPS, slot))?;
            let attribute = word("type")?;
            let attribute = ATTRIBUTES.iter().position(|(name, _)| *name == attribute)?;
            let operation = number(&OPERATIONS, word("operation")?)?;
            let change = (m.get("amount")?.as_f64()?, operation as i8);
            let given = (attribute as i32, word("id")?, change);
            groups.contains(&group).then_some(given)
        }));
    }
    all.retain(|(_, _, (amount, operation))| {
        amount.is_finite() && (0..OPERATIONS.len() as i8).contains(operation)
    });
    all
}

impl Attributes {
    /// The attribute `id`, which the player is told about from now on, if anybody ever is.
    fn know(&mut self, id: i32) -> Option<&mut Known> {
        if let Some(at) = self.known.iter().position(|known| known.attribute.id == id) {
            return self.known.get_mut(at);
        }
        let base = base_of(id)?;
        let modifiers = Vec::new();
        self.known.push(Known {
            attribute: EntityAttribute {
                id,
                base,
                modifiers,
            },
            value: base,
            changed: false,
        });
        self.known.last_mut()
    }

    /// Gives an attribute the modifier `id`, changes it or takes it away. The same again changes
    /// nothing. A modifier is there once, whoever gave it.
    pub(super) fn set(&mut self, attribute: i32, id: &str, change: Option<Change>) {
        if change.is_none() && !self.known.iter().any(|k| k.attribute.id == attribute) {
            return;
        }
        let Some(known) = self.know(attribute) else {
            return;
        };
        // A client reads both as the same.
        let id = match id.contains(':') {
            true => Cow::Borrowed(id),
            false => Cow::Owned(format!("minecraft:{id}")),
        };
        let modifiers = &mut known.attribute.modifiers;
        let at = modifiers.iter().position(|modifier| modifier.id == id);
        let before = at.map(|at| (modifiers[at].amount, modifiers[at].operation));
        if before == change {
            return;
        }
        if let Some(at) = at {
            modifiers.remove(at);
        }
        modifiers.extend(change.map(|(amount, operation)| AttributeModifier {
            id: id.into_owned(),
            amount,
            operation,
        }));
        known.changed = true;
        known.count();
    }

    fn sprints(&self) -> bool {
        let speed = self.known.iter().find(|k| k.attribute.id == MOVEMENT_SPEED);
        speed.is_some_and(|k| k.attribute.modifiers.iter().any(|m| m.id == SPRINTING))
    }

    /// What the attribute comes to, with everything the player has.
    pub(super) fn value(&self, id: i32) -> f64 {
        let known = self.known.iter().find(|known| known.attribute.id == id);
        known.map_or_else(|| base_of(id).unwrap_or(0.0), |known| known.value)
    }

    /// Takes the modifiers of all stacks away that are no longer where they were, and then adds
    /// those of the new ones. The real server does it in this order: two stacks with the same
    /// modifier that change hands keep one of them.
    fn follow(&mut self, items: &ItemRegistry, now: [&Slot; 6]) {
        let changed = std::array::from_fn::<_, 6, _>(|at| self.worn[at] != *now[at]);
        if changed == [false; 6] {
            return;
        }
        let mut worn = std::mem::take(&mut self.worn);
        for at in (0..6).filter(|&at| changed[at]) {
            for (attribute, id, _) in given(items, &worn[at], at) {
                self.set(attribute, id, None);
            }
        }
        for at in (0..6).filter(|&at| changed[at]) {
            for (attribute, id, change) in given(items, now[at], at) {
                self.set(attribute, id, Some(change));
            }
            worn[at].clone_from(now[at]);
        }
        self.worn = worn;
    }

    /// A new life has none of the modifiers of the last one.
    pub(super) fn begin(&mut self) {
        self.begins = true;
        self.worn = Default::default();
        for known in &mut self.known {
            known.attribute.modifiers.clear();
            known.count();
        }
    }

    fn whole(&self) -> Vec<EntityAttribute> {
        let all = self.known.iter().filter(|known| known.is_told());
        all.map(|known| known.attribute.clone()).collect()
    }

    fn changes(&mut self) -> Vec<EntityAttribute> {
        let changed = self.known.iter_mut().filter(|known| known.is_told());
        let changed = changed.filter_map(|known| {
            std::mem::take(&mut known.changed).then(|| known.attribute.clone())
        });
        changed.collect()
    }
}

impl Session {
    /// What gives the player a modifier beside its equipment: the attribute, the modifier's id, and
    /// its amount and operation as long as it is there. Another one needs a line here and nothing
    /// else.
    fn modifiers(&self) -> [(i32, &'static str, Option<Change>); 4] {
        let creative = self.mode == PlayerMode::Creative;
        let cold = -0.05_f32 * (self.frozen as f32 / FREEZE_TICKS as f32);
        let when = |on: bool, amount: f64, operation: i8| on.then_some((amount, operation));
        [
            (
                MOVEMENT_SPEED,
                SPRINTING,
                when(self.sprinting, SPRINT_SPEED, MULTIPLY_TOTAL),
            ),
            (
                MOVEMENT_SPEED,
                "minecraft:powder_snow",
                when(self.frozen > 0, f64::from(cold), ADD),
            ),
            (
                BLOCK_RANGE,
                "minecraft:creative_mode_block_range",
                when(creative, 0.5, ADD),
            ),
            (
                ENTITY_RANGE,
                "minecraft:creative_mode_entity_range",
                when(creative, 2.0, ADD),
            ),
        ]
    }

    fn follow_equipment(&mut self) {
        let equipment = equipment_of(&self.inventory);
        self.attributes.follow(&self.config.items, equipment);
        self.follow_attributes();
    }

    /// Brings up to date what the body has from its attributes. Who can have less health or golden
    /// hearts now than it has loses the rest at once.
    pub(super) fn follow_attributes(&mut self) {
        let value = |id: i32| self.attributes.value(id);
        let speed = value(MOVEMENT_SPEED);
        let walking = if self.attributes.sprints() {
            speed / (1.0 + SPRINT_SPEED)
        } else {
            speed
        };
        let vitals = &mut self.vitals;
        vitals.safe_fall = value(SAFE_FALL_DISTANCE);
        vitals.pace = walking / WALKING_SPEED;
        vitals.max_health = value(MAX_HEALTH) as f32;
        vitals.absorption = vitals.absorption.min(value(MAX_ABSORPTION) as f32);
        if vitals.health > vitals.max_health {
            vitals.health = vitals.max_health;
            self.health_untold = true;
        }
    }

    /// Damage and attack speed of a blow with what the player holds now.
    pub(crate) fn blow(&mut self) -> (f32, f32) {
        self.follow_equipment();
        let value = |id: i32| self.attributes.value(id) as f32;
        (value(ATTACK_DAMAGE), value(ATTACK_SPEED))
    }

    fn told_attributes(&self, attributes: Vec<EntityAttribute>) -> UpdateAttributes {
        UpdateAttributes {
            entity_id: self.entity_id,
            attributes,
        }
    }

    /// All attributes with their modifiers, for somebody who hears of this player for the first time.
    pub fn whole_attributes(&self) -> UpdateAttributes {
        self.told_attributes(self.attributes.whole())
    }

    /// Tells everybody, the player too, what changed about the attributes: `at_once`, or in every
    /// second tick.
    pub(super) fn tell_attributes(
        &mut self,
        at_once: bool,
        out: &mut Output,
    ) -> Result<(), SessionError> {
        if std::mem::take(&mut self.attributes.begins) {
            self.attributes.changes();
            let whole = self.whole_attributes();
            out.send(&whole)?;
        }
        for (attribute, id, change) in self.modifiers() {
            self.attributes.set(attribute, id, change);
        }
        self.follow_equipment();
        if !at_once && !self.ticks.is_multiple_of(TELL_TICKS) {
            return Ok(());
        }
        let changes = self.attributes.changes();
        if changes.is_empty() {
            return Ok(());
        }
        let changes = self.told_attributes(changes);
        out.send(&changes)?;
        out.send_others(&changes)
    }
}

#[cfg(test)]
mod tests {
    use mako_protocol::packet::Packet;
    use mako_protocol::v774::slot::{AttributeModifierEntry, ModifierDisplay};
    use serde_json::Value;

    use super::super::ServerConfig;
    use super::*;
    use crate::v774::effects::{Effect, Kind};

    const LUCK: i32 = 17;
    const MAIN: usize = 0;
    const OFF: usize = 1;

    fn entry(attribute_id: i32, id: &str, value: f64, slot: usize) -> AttributeModifierEntry {
        AttributeModifierEntry {
            attribute_id,
            id: id.into(),
            value,
            operation: 0,
            slot: slot as i32,
            display: ModifierDisplay::Default,
        }
    }

    fn stick(modifiers: Vec<AttributeModifierEntry>) -> Slot {
        Slot {
            count: 1,
            item_id: 1,
            added: vec![DataComponent::AttributeModifiers(modifiers)],
            removed: Vec::new(),
        }
    }

    fn lucky(amount: f64) -> Slot {
        stick(vec![entry(LUCK, "mako:lucky", amount, ANY)])
    }

    /// What is told about the luck of somebody who has one thing after the other.
    fn told(steps: &[[&Slot; 6]]) -> Vec<Vec<(String, f64)>> {
        let items = ItemRegistry::default();
        let mut attributes = Attributes::default();
        let told = steps.iter().map(|worn| {
            attributes.follow(&items, *worn);
            let mut changes = attributes.changes().into_iter();
            let luck = changes.find(|attribute| attribute.id == LUCK);
            let modifiers = luck.map(|luck| luck.modifiers).unwrap_or_default();
            modifiers.into_iter().map(|m| (m.id, m.amount)).collect()
        });
        told.collect()
    }

    #[test]
    fn the_attributes_have_the_numbers_of_the_game() {
        let registries: Value = serde_json::from_str(include_str!(
            "../../../../mako-difftest/traces/1.21.11-tooltips/static-registries.json"
        ))
        .unwrap();
        let names = registries["minecraft:attribute"].as_array().unwrap();
        let ours = ATTRIBUTES.map(|(name, _)| Value::from(name));
        assert_eq!(names.as_slice(), ours);
        let scene: Value = serde_json::from_str(include_str!(
            "../../../../mako-difftest/traces/1.21.11-server-attributes/scene.json"
        ))
        .unwrap();
        let told = ATTRIBUTES.iter().enumerate();
        let told = told.filter_map(|(id, (_, base))| Some(Value::from(vec![id as f64, (*base)?])));
        let real = scene["bases"].as_array().unwrap().iter();
        let real = real.map(|pair| {
            let pair = pair.as_array().unwrap().iter();
            Value::from(pair.map(|n| n.as_f64().unwrap()).collect::<Vec<_>>())
        });
        assert!(told.eq(real));
        for (id, name) in [
            (MOVEMENT_SPEED, "minecraft:movement_speed"),
            (BLOCK_RANGE, "minecraft:block_interaction_range"),
            (ENTITY_RANGE, "minecraft:entity_interaction_range"),
        ] {
            assert_eq!(ATTRIBUTES[id as usize].0, name);
        }
    }

    /// The numbers of the weapons are those of the items report. With an effect a fist and an iron sword
    /// take as much from a zombie as on the real server: scenes `modifiers_strength` and
    /// `modifiers_weakness` of run 53172094533.
    #[test]
    fn a_blow_counts_the_weapon_and_the_effects() {
        let weapon = |damage: f64, speed: f32| {
            serde_json::json!({"components": {MODIFIERS_KEY: [
                {"type": "minecraft:attack_damage", "id": "minecraft:base_attack_damage",
                    "amount": damage, "operation": "add_value", "slot": "mainhand"},
                {"type": "minecraft:attack_speed", "id": "minecraft:base_attack_speed",
                    "amount": f64::from(speed), "operation": "add_value", "slot": "mainhand"}]}})
        };
        let report = serde_json::json!({
            "minecraft:air": {},
            "minecraft:dirt": {"components": {}},
            "minecraft:diamond_sword": weapon(6.0, -2.4),
            "minecraft:stone_axe": weapon(8.0, -3.2),
            "minecraft:iron_pickaxe": weapon(3.0, -2.8),
            "minecraft:iron_sword": weapon(5.0, -2.4),
        });
        let items = ItemRegistry::from_items_report(report.to_string().as_bytes()).unwrap();
        let items = std::sync::Arc::new(items);
        let blow = |item: &str, effect: Option<(Kind, u8)>| {
            let mut session = Session::new(ServerConfig {
                items: items.clone(),
                ..ServerConfig::default()
            });
            session.inventory.player_slots[36] = Slot {
                count: 1,
                item_id: items.index(&format!("minecraft:{item}")).unwrap().into(),
                ..Slot::empty()
            };
            if let Some((kind, amplifier)) = effect {
                let effect = Effect::new(kind, amplifier, 100);
                let out = &mut Output::default();
                session.give_effect(effect, out).unwrap();
            }
            let (damage, speed) = session.blow();
            (damage, (speed * 1000.0).round() / 1000.0)
        };
        for (item, damage, speed) in [
            ("dirt", 1.0, 4.0),
            ("diamond_sword", 7.0, 1.6),
            ("stone_axe", 9.0, 0.8),
            ("iron_pickaxe", 4.0, 1.2),
        ] {
            assert_eq!(blow(item, None), (damage, speed), "{item}");
        }
        for (item, strength, damage) in [
            ("dirt", Some((Kind::Strength, 0)), 4.0),
            ("dirt", Some((Kind::Strength, 1)), 7.0),
            ("dirt", Some((Kind::Weakness, 0)), 0.0),
            ("iron_sword", None, 6.0),
            ("iron_sword", Some((Kind::Strength, 0)), 9.0),
            ("iron_sword", Some((Kind::Strength, 1)), 12.0),
            ("iron_sword", Some((Kind::Weakness, 0)), 2.0),
        ] {
            assert_eq!(blow(item, strength).0, damage, "{item}, {strength:?}");
        }
        assert_eq!(blow("dirt", Some((Kind::Haste, 0))).1, 4.4);
        assert_eq!(blow("dirt", Some((Kind::MiningFatigue, 1))).1, 3.2);
    }

    #[test]
    fn a_new_life_begins_without_modifiers() {
        let none = Slot::empty();
        let stack = lucky(1.0);
        let mut worn = [&none; 6];
        worn[MAIN] = &stack;
        let mut attributes = Attributes::default();
        attributes.follow(&ItemRegistry::default(), worn);
        let given = |attributes: &Attributes| {
            let whole = attributes.whole().into_iter();
            whole
                .map(|attribute| attribute.modifiers.len())
                .sum::<usize>()
        };
        assert_eq!(given(&attributes), 1);
        attributes.begin();
        assert_eq!(given(&attributes), 0);
        // What the player kept counts again.
        attributes.follow(&ItemRegistry::default(), worn);
        assert_eq!(given(&attributes), 1);
    }

    /// Run 53171357394: all eleven groups in all six places.
    #[test]
    fn a_modifier_counts_in_the_places_of_its_group() {
        let none = Slot::empty();
        for (group, places) in [
            ("any", &[0, 1, 2, 3, 4, 5][..]),
            ("mainhand", &[0]),
            ("offhand", &[1]),
            ("hand", &[0, 1]),
            ("feet", &[2]),
            ("legs", &[3]),
            ("chest", &[4]),
            ("head", &[5]),
            ("armor", &[2, 3, 4, 5]),
            ("body", &[]),
            ("saddle", &[]),
        ] {
            let number = GROUPS.iter().position(|name| *name == group).unwrap();
            let stack = stick(vec![entry(LUCK, "mako:lucky", 1.0, number)]);
            let counts = |at: &usize| {
                let mut worn = [&none; 6];
                worn[*at] = &stack;
                !told(&[worn])[0].is_empty()
            };
            let counted: Vec<usize> = (0..6).filter(counts).collect();
            assert_eq!(counted, places, "{group}");
        }
    }

    /// Run 53171357394: two stacks with a modifier of the same id.
    #[test]
    fn the_last_of_two_stacks_with_one_modifier_counts() {
        let none = Slot::empty();
        let (one, two) = (lucky(1.0), lucky(2.0));
        let wears = |main, off| {
            let mut worn = [&none; 6];
            (worn[MAIN], worn[OFF]) = (main, off);
            worn
        };
        let luck = |amount: f64| vec![("mako:lucky".to_owned(), amount)];
        let steps = [wears(&one, &none), wears(&one, &two), wears(&one, &none)];
        assert_eq!(told(&steps), [luck(1.0), luck(2.0), Vec::new()]);
        let steps = [wears(&none, &one), wears(&one, &none)];
        assert_eq!(told(&steps), [luck(1.0), luck(1.0)]);
        let steps = [wears(&one, &two), wears(&two, &one)];
        assert_eq!(told(&steps), [luck(2.0), luck(1.0)]);
    }

    #[test]
    fn a_modifier_comes_once_and_unknown_ones_not_at_all() {
        let none = Slot::empty();
        let twice = entry(LUCK, "mako:lucky", 1.0, ANY);
        let broken = entry(LUCK, "mako:broken", f64::NAN, ANY);
        let mut odd = entry(LUCK, "mako:odd", 1.0, ANY);
        odd.operation = 300;
        let stack = stick(vec![
            twice.clone(),
            twice,
            broken,
            odd,
            entry(LUCK, "short", 1.0, ANY),
            entry(LUCK, "minecraft:short", 2.0, ANY),
            entry(-1, "mako:a", 1.0, ANY),
            entry(99, "mako:b", 1.0, ANY),
            entry(2, "mako:damage", 1.0, ANY),
            entry(LUCK, "mako:nowhere", 1.0, 99),
        ]);
        let mut worn = [&none; 6];
        worn[MAIN] = &stack;
        let short = ("minecraft:short".to_owned(), 2.0);
        assert_eq!(told(&[worn]), [[("mako:lucky".to_owned(), 1.0), short]]);

        let many = |ids: usize, length: usize| {
            let id = |at: usize| format!("mako:{at:0length$}");
            stick((0..ids).map(|at| entry(LUCK, &id(at), 1.0, ANY)).collect())
        };
        for (stack, counts) in [
            (many(MAX_MODIFIERS, 8), true),
            (many(MAX_MODIFIERS + 1, 8), false),
            (many(1, MAX_ID_BYTES), false),
        ] {
            let mut worn = [&none; 6];
            worn[MAIN] = &stack;
            assert_eq!(!told(&[worn])[0].is_empty(), counts);
        }

        // The most that six stacks can do stays below what a stack may take that is shown.
        let id = |at: usize, of: usize| format!("mako:{at}{of:055}");
        let full: [Slot; 6] = std::array::from_fn(|at| {
            stick(
                (0..MAX_MODIFIERS)
                    .map(|of| entry(LUCK, &id(at, of), 1.0, ANY))
                    .collect(),
            )
        });
        let mut attributes = Attributes::default();
        attributes.follow(&ItemRegistry::default(), full.each_ref());
        let attributes = attributes.changes();
        assert_eq!(attributes[0].modifiers.len(), 6 * MAX_MODIFIERS);
        let entity_id = 1;
        let packet = UpdateAttributes {
            entity_id,
            attributes,
        };
        let payload = packet.encode().unwrap();
        assert!(payload.len() < 64 * 1024);
        assert_eq!(UpdateAttributes::decode(&payload).unwrap(), packet);
    }
}
