//! Status effects of a player in our own worlds against the real 1.21.11 server.
//!
//! `tools/server-probe/effects.py` played every scene of `traces/1.21.11-own-effects/scenes.json` there. A command
//! gave an effect at the start of a tick; here the player drinks it up in the tick before, which comes to the same:
//! what a player drinks begins to work with the next tick.

#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::sync::{Arc, LazyLock};

use mako_integrated_server::GameMode;
use mako_integrated_server::v774::{
    FlatBlocks, Output, PlayerDataV774, SavedVitalsV774, SavesV774, ServerConfig, ServerWorld,
    Session, Vitals, WorldTypeV774,
};
use mako_protocol::packet::{Handshake, NextState, Packet, packet_id};
use mako_protocol::v774::PROTOCOL;
use mako_protocol::v774::configuration::serverbound as cfg_sb;
use mako_protocol::v774::entities::clientbound::{
    EntityEvent, RemoveMobEffect, UpdateAttributes, UpdateMobEffect,
};
use mako_protocol::v774::entities::serverbound::UseItem;
use mako_protocol::v774::hud::clientbound::DamageEvent;
use mako_protocol::v774::login::{LoginAcknowledged, LoginStart};
use mako_protocol::v774::metadata::clientbound::SetEntityData;
use mako_protocol::v774::metadata::{EntityDataValue, ParticleData};
use mako_protocol::v774::play::clientbound::SetHealth;
use mako_protocol::v774::play::serverbound::{ClientCommand, MovePlayerPos, SetHeldSlot};
use mako_protocol::v774::slot::{
    DataComponent, EffectDetails, PotionContents, PotionEffect, Slot, SuspiciousStewEffect,
};
use mako_world_v774::{BlockRegistry, Dimension, ItemRegistry};
use serde_json::{Value, json};

const TRACE: &str = include_str!("../traces/1.21.11-own-effects/scenes.json");
const UUID: u128 = 7;
/// The player of the real server had lived for this many ticks when a scene began.
const AGE: i32 = 100;
const INVISIBLE_OR_GLOWING: i64 = 0x60;
const NAUTILUS: [&str; 1] = ["water_breath_of_the_nautilus"];

const BLOCKS: &[u8] = br#"{
    "minecraft:air": {"states": [{"id": 0, "default": true}]},
    "minecraft:stone": {"states": [{"id": 1, "default": true}]},
    "minecraft:grass_block": {"states": [{"id": 9, "default": true}]},
    "minecraft:dirt": {"states": [{"id": 10, "default": true}]},
    "minecraft:bedrock": {"states": [{"id": 85, "default": true}]},
    "minecraft:water": {"states": [{"id": 86, "default": true, "properties": {"level": "0"}}]}
}"#;
const WATER: u32 = 86;

/// Drunk within a tick, and nothing is left of it.
const ITEMS: &[u8] = br#"{
    "minecraft:air": {},
    "minecraft:potion": {"components": {"minecraft:max_stack_size": 1,
        "minecraft:consumable": {"animation": "drink", "consume_seconds": 0.05}}},
    "minecraft:milk_bucket": {"components": {"minecraft:max_stack_size": 1,
        "minecraft:consumable": {"animation": "drink", "consume_seconds": 0.05,
            "on_consume_effects": [{"type": "minecraft:clear_all_effects"}]}}},
    "minecraft:totem_of_undying": {"components": {"minecraft:max_stack_size": 1,
        "minecraft:death_protection": {"death_effects": [
            {"type": "minecraft:clear_all_effects"},
            {"type": "minecraft:apply_effects", "effects": [
                {"id": "minecraft:regeneration", "amplifier": 1, "duration": 900, "show_icon": true},
                {"id": "minecraft:absorption", "amplifier": 1, "duration": 100, "show_icon": true},
                {"id": "minecraft:fire_resistance", "duration": 800, "show_icon": true}]}]}}}
}"#;

/// What the meals of the scenes `eat_*` did, and how long they took.
const MEALS: &[u8] = br#"{
    "minecraft:air": {},
    "minecraft:potion": {"components": {"minecraft:max_stack_size": 1,
        "minecraft:consumable": {"animation": "drink", "consume_seconds": 0.05}}},
    "minecraft:milk_bucket": {"components": {"minecraft:max_stack_size": 1,
        "minecraft:consumable": {"animation": "drink",
            "on_consume_effects": [{"type": "minecraft:clear_all_effects"}]}}},
    "minecraft:honey_bottle": {"components": {"minecraft:max_stack_size": 16,
        "minecraft:food": {"nutrition": 6, "saturation": 1.2, "can_always_eat": true},
        "minecraft:consumable": {"animation": "drink", "consume_seconds": 2.0, "on_consume_effects": [
            {"type": "minecraft:remove_effects", "effects": "minecraft:poison"}]}}},
    "minecraft:golden_apple": {"components": {"minecraft:max_stack_size": 64,
        "minecraft:food": {"nutrition": 4, "saturation": 9.6, "can_always_eat": true},
        "minecraft:consumable": {"on_consume_effects": [{"type": "minecraft:apply_effects", "effects": [
            {"id": "minecraft:regeneration", "amplifier": 1, "duration": 100, "show_icon": true},
            {"id": "minecraft:absorption", "duration": 2400, "show_icon": true}]}]}}},
    "minecraft:enchanted_golden_apple": {"components": {"minecraft:max_stack_size": 64,
        "minecraft:food": {"nutrition": 4, "saturation": 9.6, "can_always_eat": true},
        "minecraft:consumable": {"on_consume_effects": [{"type": "minecraft:apply_effects", "effects": [
            {"id": "minecraft:regeneration", "amplifier": 1, "duration": 400, "show_icon": true},
            {"id": "minecraft:resistance", "duration": 6000, "show_icon": true},
            {"id": "minecraft:fire_resistance", "duration": 6000, "show_icon": true},
            {"id": "minecraft:absorption", "amplifier": 3, "duration": 2400, "show_icon": true}]}]}}},
    "minecraft:pufferfish": {"components": {"minecraft:max_stack_size": 64,
        "minecraft:food": {"nutrition": 1, "saturation": 0.2},
        "minecraft:consumable": {"on_consume_effects": [{"type": "minecraft:apply_effects", "effects": [
            {"id": "minecraft:poison", "amplifier": 1, "duration": 1200, "show_icon": true},
            {"id": "minecraft:hunger", "amplifier": 2, "duration": 300, "show_icon": true},
            {"id": "minecraft:nausea", "duration": 300, "show_icon": true}]}]}}},
    "minecraft:suspicious_stew": {"components": {"minecraft:max_stack_size": 1,
        "minecraft:food": {"nutrition": 6, "saturation": 7.2, "can_always_eat": true},
        "minecraft:consumable": {}}},
    "minecraft:ominous_bottle": {"components": {"minecraft:max_stack_size": 64,
        "minecraft:ominous_bottle_amplifier": 0,
        "minecraft:consumable": {"animation": "drink"}}},
    "minecraft:half_the_time": {"components": {"minecraft:max_stack_size": 64,
        "minecraft:food": {"nutrition": 0, "saturation": 0.0, "can_always_eat": true},
        "minecraft:consumable": {"consume_seconds": 0.05, "on_consume_effects": [
            {"type": "minecraft:apply_effects", "probability": 0.5, "effects": [
                {"id": "minecraft:speed", "duration": 1}, {"id": "minecraft:haste", "duration": 1}]}]}}}
}"#;

static RECORDED: LazyLock<Value> = LazyLock::new(|| serde_json::from_str(TRACE).unwrap());

fn numbers(kind: &str) -> BTreeMap<i64, &'static str> {
    let named = RECORDED[kind].as_object().unwrap();
    named
        .iter()
        .map(|(name, id)| (id.as_i64().unwrap(), name.as_str()))
        .collect()
}

fn number(kind: &str, name: &str) -> i32 {
    i32::try_from(RECORDED[kind][name].as_i64().unwrap()).unwrap()
}

fn scene(name: &str) -> &'static Value {
    let scene = &RECORDED["scenes"][name];
    assert!(scene.is_object(), "no scene {name}");
    scene
}

fn named(start: &str) -> Vec<&'static str> {
    let scenes = RECORDED["scenes"].as_object().unwrap();
    let found: Vec<&str> = scenes
        .keys()
        .map(String::as_str)
        .filter(|name| name.starts_with(start))
        .collect();
    assert!(!found.is_empty(), "no scene {start}");
    found
}

fn int(value: &Value) -> i32 {
    i32::try_from(value.as_i64().unwrap()).unwrap()
}

/// The steps of a scene at `tick`.
fn steps(scene: &'static Value, tick: i32) -> impl Iterator<Item = &'static [Value]> {
    let steps = scene["steps"].as_array().unwrap().iter();
    steps
        .filter(move |step| int(&step[0]) == tick)
        .map(|step| &step.as_array().unwrap()[1..])
}

fn damage_type(name: &str) -> i32 {
    match name {
        "generic" => 18,
        "generic_kill" => 19,
        "in_fire" => 21,
        "magic" => 27,
        "mob_attack" => 28,
        "on_fire" => 31,
        "out_of_world" => 32,
        "sonic_boom" => 36,
        "starve" => 40,
        "lava" => 24,
        "hot_floor" => 20,
        "campfire" => 3,
        "drown" => 6,
        "fall" => 10,
        "wither" => 48,
        other => panic!("no number for {other}"),
    }
}

#[derive(Default)]
struct Heard {
    /// Tick and what was told in it, in the words of the trace.
    told: Vec<(i32, Value)>,
    /// What the player was at the end of each tick.
    vitals: BTreeMap<i32, Vitals>,
}

struct Player {
    items: Arc<ItemRegistry>,
    session: Session,
    world: ServerWorld,
    heard: Heard,
    height: f64,
    _saves: tempfile::TempDir,
}

impl Player {
    fn new(saved: Option<SavedVitalsV774>) -> Self {
        Self::with(ITEMS, saved)
    }

    fn with(items: &[u8], saved: Option<SavedVitalsV774>) -> Self {
        let blocks = Arc::new(BlockRegistry::from_blocks_report(BLOCKS).unwrap());
        let items = Arc::new(ItemRegistry::from_items_report(items).unwrap());
        let folder = tempfile::tempdir().unwrap();
        let saves = SavesV774::new(Some(folder.path().join("worlds")));
        let flat = WorldTypeV774::Flat;
        let created = saves.create("Effects", 0, GameMode::Survival, flat, 0);
        let save = saves
            .open_locked(&created.unwrap().0, blocks.clone(), items.clone())
            .unwrap();
        let mut data = PlayerDataV774::new();
        data.vitals = saved;
        if saved.is_some() {
            save.write_player(UUID, &data).unwrap();
        }
        let flat = FlatBlocks::from_registry(&blocks);
        let mut player = Self {
            items: items.clone(),
            session: Session::new(ServerConfig {
                game_mode: GameMode::Survival,
                items,
                blocks,
                ..ServerConfig::default()
            }),
            world: ServerWorld::flat(Dimension::OVERWORLD, flat),
            heard: Heard::default(),
            height: 0.0,
            _saves: folder,
        };
        let packets = [
            Handshake {
                protocol_version: PROTOCOL,
                server_address: "localhost".into(),
                server_port: 25565,
                next_state: NextState::Login,
            }
            .encode(),
            LoginStart {
                name: "Probe".into(),
                uuid: UUID,
            }
            .encode(),
            LoginAcknowledged.encode(),
            cfg_sb::ClientInformation::default().encode(),
            cfg_sb::KnownPacks { packs: Vec::new() }.encode(),
            cfg_sb::AcknowledgeFinishConfiguration.encode(),
        ];
        for packet in packets {
            let (session, world) = (&mut player.session, &mut player.world);
            session
                .handle(&packet.unwrap(), world, Some(&save), &mut Output::default())
                .unwrap();
        }
        player.height = player.session.position()[1];
        player
    }

    fn send(&mut self, packet: &impl Packet) -> Output {
        let mut out = Output::default();
        let payload = packet.encode().unwrap();
        self.session
            .handle(&payload, &mut self.world, None, &mut out)
            .unwrap();
        out
    }

    fn take(&mut self, name: &str, added: Vec<DataComponent>) {
        let items = &self.items;
        let stack = Slot {
            count: 1,
            item_id: items.index(&format!("minecraft:{name}")).unwrap().into(),
            added,
            removed: Vec::new(),
        };
        let taken = self.session.collect(&stack, &mut Output::default());
        assert_eq!(taken.unwrap(), 1);
    }

    /// Takes what is in the packets into `heard`.
    fn listen(&mut self, tick: i32, out: Output, drunk: bool) {
        let me = self.session.entity_id();
        let effects = numbers("effects");
        for payload in out.broadcast.into_iter().chain(out.own) {
            let mut at = tick;
            let told = match packet_id(&payload).unwrap() {
                UpdateMobEffect::ID => {
                    let told = UpdateMobEffect::decode(&payload).unwrap();
                    at += i32::from(drunk);
                    let name = effects[&told.effect_id.into()];
                    json!(["effect", name, told.amplifier, told.duration, told.flags])
                }
                RemoveMobEffect::ID => {
                    let told = RemoveMobEffect::decode(&payload).unwrap();
                    at += i32::from(drunk);
                    json!(["remove", effects[&told.effect_id.into()]])
                }
                EntityEvent::ID => {
                    let told = EntityEvent::decode(&payload).unwrap();
                    if ![3, 35].contains(&told.status) {
                        continue;
                    }
                    json!(["event", told.status])
                }
                DamageEvent::ID => {
                    let told = DamageEvent::decode(&payload).unwrap();
                    json!(["damage", told.source_type_id])
                }
                SetHealth::ID => {
                    let told = SetHealth::decode(&payload).unwrap();
                    json!(["health", told.health, told.food, told.saturation])
                }
                UpdateAttributes::ID => {
                    let told = UpdateAttributes::decode(&payload).unwrap();
                    assert_eq!(told.entity_id, me);
                    attributes(&told)
                }
                SetEntityData::ID => {
                    let told = SetEntityData::decode(&payload).unwrap();
                    assert_eq!(told.entity_id, me);
                    data(&told)
                }
                _ => continue,
            };
            self.heard.told.push((at, told));
        }
    }

    /// One tick, in the order of the server.
    fn tick(&mut self, tick: i32, before: Output, drunk: bool) {
        self.listen(tick, before, false);
        let mut out = Output::default();
        self.session.tell_body(&mut out).unwrap();
        self.listen(tick, out, false);
        let mut out = Output::default();
        self.session.tick(&mut out).unwrap();
        self.session
            .environment_tick(&mut self.world, false, &mut out)
            .unwrap();
        self.listen(tick, out, drunk);
    }

    /// Plays the scene with everything that a potion, milk, a blow or a fall can do.
    fn play(mut self, scene: &'static Value) -> Heard {
        let length = int(&scene["length"]);
        let setup = scene["setup"].as_array().unwrap().iter();
        // The real player had been made hungry by an effect that is over when the scene begins.
        let setup: Vec<&str> = setup
            .filter_map(|words| words.as_str().unwrap().split_once("weapon.mainhand with "))
            .map(|(_, item)| item)
            .collect();
        for item in &setup {
            let end = item.find(['[', ' ']).unwrap_or(item.len());
            self.take(&item[..end], components(item));
        }
        let mut drinks = Vec::new();
        for tick in 0..=length {
            let given: Vec<PotionEffect> = steps(scene, tick)
                .filter(|step| step[0] == "give")
                .map(potion_effect)
                .collect();
            if steps(scene, tick).any(|step| step[0] == "clear") {
                drinks.push(tick);
                self.take("milk_bucket", Vec::new());
            } else if !given.is_empty() {
                drinks.push(tick);
                self.take("potion", vec![custom(given)]);
            }
        }
        assert!(drinks.len() < 9, "no room for so many drinks");
        let first = setup.len() as i16;
        let mut drinks = drinks.into_iter().zip(first..).peekable();
        let mut fall = None;
        for tick in 1 - AGE..=length {
            let mut before = Output::default();
            for step in steps(scene, tick).filter(|step| step[0] == "hurt") {
                let event = DamageEvent {
                    entity_id: self.session.entity_id(),
                    source_type_id: damage_type(step[2].as_str().unwrap()),
                    source_cause_id: None,
                    source_direct_id: None,
                    source_position: None,
                };
                let amount = step[1].as_f64().unwrap() as f32;
                self.session
                    .take_damage(amount, Some(event), None, &mut before)
                    .unwrap();
            }
            let drunk = drinks.next_if(|(at, _)| *at == tick + 1);
            if let Some((_, slot)) = drunk {
                self.send(&SetHeldSlot { slot });
                self.use_item();
            }
            self.tick(tick, before, drunk.is_some());
            if drunk.is_some() {
                self.send(&SetHeldSlot { slot: 0 });
            }
            for step in steps(scene, tick) {
                match step[0].as_str().unwrap() {
                    "command" if step[1].as_str().unwrap().starts_with("tp ") => {
                        let words: Vec<&str> = step[1].as_str().unwrap().split(' ').collect();
                        let above = words[3].parse::<f64>().unwrap() - 100.0;
                        self.go(tick, above, false);
                    }
                    "act" if step[1] == "fall" => fall = Some(0.0),
                    "act" if step[1] == "use" => self.use_item(),
                    _ => {}
                }
            }
            if let Some(speed) = &mut fall {
                *speed = (*speed - 0.08) * 0.98;
                let above = (self.session.position()[1] - self.height + *speed).max(0.0);
                self.go(tick, above, above == 0.0);
                if above == 0.0 {
                    fall = None;
                }
            }
            self.heard.vitals.insert(tick, self.session.vitals());
        }
        self.heard
    }

    fn use_item(&mut self) {
        self.send(&UseItem {
            hand: 0,
            sequence: 1,
            yaw: 0.0,
            pitch: 0.0,
        });
    }

    fn go(&mut self, tick: i32, above: f64, on_ground: bool) {
        let out = self.send(&MovePlayerPos {
            x: 0.5,
            y: self.height + above,
            z: 0.5,
            flags: u8::from(on_ground),
        });
        self.listen(tick, out, false);
    }
}

/// What a stack of the scenes has beside its kind.
fn components(item: &str) -> Vec<DataComponent> {
    let after = |start: &str| item.split_once(start).map(|(_, rest)| rest);
    if let Some(rest) = after("ominous_bottle_amplifier=") {
        let level = rest.trim_end_matches(']').parse().unwrap();
        return vec![DataComponent::OminousBottleAmplifier(level)];
    }
    let Some(rest) = after("suspicious_stew_effects=") else {
        return Vec::new();
    };
    let effects = rest.split("id:").skip(1).map(|one| {
        let end = one.find([',', '}']).unwrap();
        let duration = one.split_once("duration:").map_or(160, |(_, ticks)| {
            ticks[..ticks.find('}').unwrap()].parse().unwrap()
        });
        SuspiciousStewEffect {
            effect_id: number("effects", &one[..end]),
            duration,
        }
    });
    vec![DataComponent::SuspiciousStewEffects(effects.collect())]
}

/// From `["give", name, strength, ticks, flags]`.
fn potion_effect(step: &[Value]) -> PotionEffect {
    let flags = int(&step[4]);
    PotionEffect {
        id: number("effects", step[1].as_str().unwrap()),
        details: EffectDetails {
            amplifier: int(&step[2]),
            duration: int(&step[3]),
            ambient: flags & 1 != 0,
            show_particles: flags & 2 != 0,
            show_icon: flags & 4 != 0,
            hidden_effect: None,
        },
    }
}

fn custom(custom_effects: Vec<PotionEffect>) -> DataComponent {
    DataComponent::PotionContents(Box::new(PotionContents {
        potion_id: None,
        custom_color: None,
        custom_effects,
        custom_name: None,
    }))
}

fn attributes(told: &UpdateAttributes) -> Value {
    let names = numbers("attributes");
    let mut all: Vec<Value> = told
        .attributes
        .iter()
        .map(|one| {
            let modifiers = one.modifiers.iter();
            let modifiers: Vec<Value> = modifiers
                .map(|m| json!([m.id, m.amount, m.operation]))
                .collect();
            json!([names[&one.id.into()], one.base, modifiers])
        })
        .collect();
    all.sort_by_key(Value::to_string);
    json!(["attributes", all])
}

fn data(told: &SetEntityData) -> Value {
    let names = numbers("particles");
    let mut out = serde_json::Map::new();
    for entry in &told.entries {
        match (entry.index, &entry.value) {
            (0, EntityDataValue::Byte(flags)) => {
                out.insert("flags".into(), json!(flags));
            }
            (10, EntityDataValue::Particles(shown)) => {
                let mut shown: Vec<Value> = shown
                    .iter()
                    .map(|one| match &one.data {
                        ParticleData::Color(color) => json!([names[&one.id.into()], color]),
                        _ => json!([names[&one.id.into()]]),
                    })
                    .collect();
                shown.sort_by_key(Value::to_string);
                out.insert("particles".into(), json!(shown));
            }
            (11, EntityDataValue::Boolean(ambient)) => {
                out.insert("ambient".into(), json!(ambient));
            }
            (17, EntityDataValue::Float(hearts)) => {
                out.insert("absorption".into(), json!(hearts));
            }
            _ => {}
        }
    }
    json!(["data", out])
}

fn recorded(scene: &Value) -> Vec<(i32, Value)> {
    let told = scene["told"].as_array().unwrap().iter();
    told.map(|one| (int(&one[0]), json!(one.as_array().unwrap()[1..])))
        .collect()
}

/// Effects that come and go, in order; those that go in the same tick in no order, which the real server has none for.
fn effects_told(told: &[(i32, Value)]) -> Vec<(i32, String)> {
    let mut out: Vec<(i32, String)> = told
        .iter()
        .filter(|(_, what)| what[0] == "effect" || what[0] == "remove")
        .map(|(tick, what)| (*tick, what.to_string()))
        .collect();
    let gone = |what: &str| what.starts_with("[\"remove");
    for run in out.chunk_by_mut(|a, b| a.0 == b.0 && gone(&a.1) && gone(&b.1)) {
        run.sort();
    }
    out
}

/// How a field of the entity data changed: the same value again tells nobody anything.
fn field(told: &[(i32, Value)], name: &str, start: Value) -> Vec<(i32, Value)> {
    let mut last = start;
    let mut out = Vec::new();
    for (tick, what) in told.iter().filter(|(_, what)| what[0] == "data") {
        let Some(value) = what[1].get(name) else {
            continue;
        };
        let value = match name {
            "flags" => json!(value.as_i64().unwrap() & INVISIBLE_OR_GLOWING),
            _ => value.clone(),
        };
        if value != last {
            out.push((*tick, value.clone()));
            last = value;
        }
    }
    out
}

/// How every attribute changed.
fn modifiers(told: &[(i32, Value)]) -> Vec<(i32, String)> {
    let mut last: BTreeMap<String, String> = BTreeMap::new();
    let mut out = Vec::new();
    for (tick, what) in told.iter().filter(|(_, what)| what[0] == "attributes") {
        for one in what[1].as_array().unwrap() {
            let name = one[0].as_str().unwrap().to_owned();
            let now = one.to_string();
            let before = last.insert(name, now.clone());
            let fresh = before.is_none() && one[2].as_array().unwrap().is_empty();
            if before.as_ref() != Some(&now) && !fresh {
                out.push((*tick, now));
            }
        }
    }
    out
}

/// Nothing heals this player but effects: the real one played with the game rule for it off.
fn hungry() -> Option<SavedVitalsV774> {
    Some(SavedVitalsV774 {
        food: 17,
        saturation: 0.0,
        ..Vitals::new().to_saved()
    })
}

fn told_alike(names: &[&str]) {
    for name in names {
        let real = recorded(scene(name));
        let ours = Player::new(None).play(scene(name)).told;
        assert_eq!(effects_told(&ours), effects_told(&real), "{name}");
        for (what, start) in [
            ("particles", json!([])),
            ("ambient", json!(false)),
            ("flags", json!(0)),
        ] {
            let real = field(&real, what, start.clone());
            assert_eq!(field(&ours, what, start), real, "{name}: {what}");
        }
    }
}

/// The health at the end of every tick, until the player dies.
fn health_alike(name: &str) {
    let scene = scene(name);
    let heard = Player::new(hungry()).play(scene);
    let real = recorded(scene);
    let died = real.iter().find(|(_, what)| *what == json!(["event", 3]));
    let end = died.map_or_else(|| int(&scene["length"]), |(tick, _)| *tick);
    let mut wanted = None;
    let mut states = scene["state"].as_array().unwrap().iter().peekable();
    for tick in -2..end {
        // The data was read at the start of the next tick.
        while let Some(state) = states.next_if(|state| int(&state[0]) <= tick + 1) {
            wanted = state[1].as_f64();
        }
        // An effect that works at once does so with the last sip, a tick before the command does.
        if steps(scene, tick + 1).any(|step| step[1] == "instant_health") {
            continue;
        }
        let ours = f64::from(heard.vitals[&tick].health);
        let wanted = wanted.unwrap();
        assert!(
            (ours - wanted).abs() < 1.0e-4,
            "{name}: {ours} health after tick {tick}, the real server has {wanted}"
        );
    }
    let blows = |told: &[(i32, Value)]| -> Vec<(i32, Value)> {
        let blows = told.iter().filter(|(_, what)| what[0] == "damage");
        blows.cloned().collect()
    };
    let (ours, mut real) = (blows(&heard.told), blows(&real));
    // Which of two effects that act in the same tick is first depends on all that are there: Poison at ticks 40
    // and 100 of `tick_poison_wither`, Wither at tick 0 of `resisted_poison`. Ours go by number.
    if name == "resisted_poison" {
        assert_eq!(real[0], (0, json!(["damage", damage_type("wither")])));
        real[0].1 = json!(["damage", damage_type("magic")]);
    }
    let until = |blows: Vec<(i32, Value)>| -> Vec<(i32, Value)> {
        blows.into_iter().filter(|(tick, _)| *tick <= end).collect()
    };
    assert_eq!(until(ours), until(real), "{name}");
    let dead = heard.vitals[&end].dead;
    assert_eq!(dead, died.is_some(), "{name}");
}

#[test]
fn every_effect_is_told_shown_and_taken_away() {
    // Those that work at once are drunk in another way than they are given.
    let once = [
        "each_instant_health",
        "each_instant_damage",
        "each_saturation",
    ];
    let all: Vec<&str> = named("each_")
        .into_iter()
        .filter(|name| !once.contains(name))
        .collect();
    assert_eq!(all.len(), 37);
    told_alike(&all);
}

#[test]
fn a_stronger_effect_covers_a_weaker_one_that_lasts_longer() {
    let all: Vec<&str> = named("stack_")
        .into_iter()
        .filter(|name| *name != "stack_cleared")
        .collect();
    told_alike(&all);
}

#[test]
fn ambient_and_hidden_effects_keep_their_flags() {
    told_alike(&named("flags_"));
}

#[test]
fn milk_takes_every_effect_at_once() {
    told_alike(&["clear_all", "stack_cleared"]);
}

#[test]
fn every_potion_has_its_effects() {
    for name in named("contents_") {
        let potion = name.trim_start_matches("contents_");
        let effects = |told: &[(i32, Value)]| -> Vec<Value> {
            let effects = told.iter().filter(|(_, what)| what[0] == "effect");
            effects.map(|(_, what)| what.clone()).collect()
        };
        let mut player = Player::new(None);
        let contents = PotionContents {
            potion_id: Some(number("potions", potion)),
            custom_color: None,
            custom_effects: Vec::new(),
            custom_name: None,
        };
        player.take(
            "potion",
            vec![DataComponent::PotionContents(Box::new(contents))],
        );
        player.use_item();
        player.tick(0, Output::default(), false);
        let left = &player.session.inventory().player_slots[36];
        assert!(left.is_empty(), "{potion} is still there");
        assert_eq!(
            effects(&player.heard.told),
            effects(&recorded(scene(name))),
            "{potion}"
        );
    }
}

/// The client sinks by itself, and the server must not count the way down as a fall.
#[test]
fn slow_falling_and_levitation_end_a_fall() {
    for name in named("fall_slow_")
        .into_iter()
        .chain(named("fall_levitation"))
    {
        health_alike(name);
    }
}

#[test]
fn regeneration_poison_and_wither_keep_their_time() {
    let strong = ["regeneration", "poison", "wither"]
        .into_iter()
        .flat_map(|name| (0..6).map(move |level| format!("tick_{name}_{level}")));
    for name in strong {
        health_alike(&name);
    }
    for name in [
        "tick_regeneration_for_7",
        "tick_regeneration_for_8",
        "tick_regeneration_for_infinite",
        "tick_regeneration_again",
        "tick_poison_for_7",
        "tick_poison_for_8",
        "tick_poison_for_infinite",
        "tick_poison_again",
        "tick_wither_for_7",
        "tick_wither_for_8",
        "tick_wither_for_infinite",
        "tick_wither_again",
        "infinite_later",
        "infinite_strong",
        "infinite_wither",
    ] {
        health_alike(name);
    }
}

#[test]
fn poison_leaves_a_bit_of_life_and_wither_does_not() {
    for name in [
        "tick_poison_low",
        "tick_regeneration_poison",
        "tick_poison_wither",
        "tick_poison_after_hit",
        "tick_wither_kills",
    ] {
        health_alike(name);
    }
}

#[test]
fn resistance_takes_its_share_and_fire_does_nothing_to_the_fireproof() {
    for name in [
        "damage_resistance_0",
        "damage_resistance_3",
        "damage_resistance_4",
        "damage_resistance_9",
        "damage_fire_resistance",
    ] {
        let given = scene(name)["steps"][0].clone();
        // Only what hurts: the real player was healed in between by an effect that works at once.
        for (at, kind) in [
            (10, "generic"),
            (35, "mob_attack"),
            (60, "in_fire"),
            (85, "on_fire"),
            (110, "lava"),
            (185, "magic"),
            (235, "starve"),
            (410, "out_of_world"),
        ] {
            let state = |tick: i32| {
                let states = scene(name)["state"].as_array().unwrap().iter();
                let last = states.rev().find(|state| int(&state[0]) <= tick);
                last.unwrap()[1].as_f64().unwrap()
            };
            let lost = state(at) - state(at + 1);
            let steps = json!([given, [10, "hurt", 7.0, kind]]);
            let one: &'static Value =
                Box::leak(Box::new(json!({"length": 12, "setup": [], "steps": steps})));
            let heard = Player::new(hungry()).play(one);
            let ours = 20.0 - f64::from(heard.vitals[&10].health);
            assert!(
                (ours - lost).abs() < 1.0e-4,
                "{name}, {kind}: {ours}, not {lost}"
            );
            let told = heard.told.iter().any(|(_, what)| what[0] == "damage");
            let fireproof = name == "damage_fire_resistance" && lost == 0.0;
            assert_eq!(told, !fireproof, "{name}, {kind}");
        }
    }
    health_alike("damage_resisted_cooldown");
    health_alike("resisted_poison");
    health_alike("full_resistance_dies");
}

#[test]
fn hunger_makes_hungry() {
    for level in [0, 1, 255] {
        let name = format!("tick_hunger_{level}");
        let scene = scene(&name);
        let heard = Player::new(None).play(scene);
        for state in scene["state"].as_array().unwrap() {
            let ours = &heard.vitals[&(int(&state[0]) - 1)];
            let ours = [ours.food as f32, ours.saturation, ours.exhaustion];
            let real = [2, 3, 4].map(|field| state[field].as_f64().unwrap() as f32);
            assert_eq!(ours, real, "{name}, tick {}", state[0]);
        }
    }
}

#[test]
fn golden_hearts_go_first_and_end_with_the_effect() {
    for name in named("absorption_") {
        if name == "absorption_health_regeneration" {
            continue;
        }
        health_alike(name);
        let real = recorded(scene(name));
        let ours = Player::new(hungry()).play(scene(name)).told;
        let hearts = |told: &[(i32, Value)]| field(told, "absorption", json!(0.0));
        assert_eq!(hearts(&ours), hearts(&real), "{name}");
        assert_eq!(effects_told(&ours), effects_told(&real), "{name}");
    }
}

#[test]
fn effects_change_attributes() {
    let hidden = |name: &&str| !name.ends_with("_hidden");
    let all = named("each_").into_iter().chain(named("stack_"));
    for name in all.filter(hidden) {
        if name.starts_with("each_instant") || name == "each_saturation" {
            continue;
        }
        let real = recorded(scene(name));
        let ours = Player::new(None).play(scene(name)).told;
        assert_eq!(modifiers(&ours), modifiers(&real), "{name}");
    }
}

/// Scenes `eat_potion_healing_hurt` and `eat_potion_strong_harming`.
#[test]
fn what_works_at_once_is_drunk_without_a_word() {
    for (effect, strength, before, after, damage) in [
        ("instant_health", 0, 8.0, 12.0, None),
        ("instant_damage", 1, 20.0, 8.0, Some(23)),
    ] {
        let mut player = Player::new(Some(SavedVitalsV774 {
            health: before,
            ..hungry().unwrap()
        }));
        let given = potion_effect(json!([0, effect, strength, 1, 6]).as_array().unwrap());
        player.take("potion", vec![custom(vec![given])]);
        player.use_item();
        player.tick(0, Output::default(), false);
        assert_eq!(player.session.vitals().health, after, "{effect}");
        let told = &player.heard.told;
        assert!(told.iter().all(|(_, what)| what[0] != "effect"), "{effect}");
        let blow = told.iter().find(|(_, what)| what[0] == "damage");
        let blow = blow.and_then(|(_, what)| what[1].as_i64());
        assert_eq!(blow, damage, "{effect}");
    }
}

/// Scenes `death` and `dead_waits` of the recordings.
#[test]
fn a_new_life_begins_without_effects() {
    let mut player = Player::new(None);
    for _ in 0..2 {
        let speed = potion_effect(json!([0, "speed", 0, 1200, 6]).as_array().unwrap());
        player.take("potion", vec![custom(vec![speed])]);
    }
    player.use_item();
    player.tick(0, Output::default(), false);
    let first = json!(["effect", "speed", 0, 1200, 14]);
    assert!(player.heard.told.contains(&(0, first.clone())));
    player.tick(1, Output::default(), false);
    let mut blow = Output::default();
    player
        .session
        .take_damage(100.0, None, None, &mut blow)
        .unwrap();
    assert!(player.session.vitals().dead);
    player.tick(2, blow, false);
    player.heard.told.clear();
    let born = player.send(&ClientCommand { action: 0 });
    player.tick(3, born, false);
    for tick in 4..30 {
        player.tick(tick, Output::default(), false);
    }
    assert!(!player.session.vitals().dead);
    let told = effects_told(&player.heard.told);
    assert!(told.is_empty(), "{told:?}");
    let speed = potion_effect(json!([0, "speed", 0, 1200, 6]).as_array().unwrap());
    player.take("potion", vec![custom(vec![speed])]);
    player.send(&SetHeldSlot { slot: 0 });
    player.use_item();
    player.tick(30, Output::default(), false);
    // With the 8 of an effect the player did not have.
    assert!(player.heard.told.contains(&(30, first)));
}

#[test]
fn a_blow_that_reaches_the_health_makes_hungry() {
    health_alike("partly_absorbed");
    let scene = scene("partly_absorbed");
    let heard = Player::new(hungry()).play(scene);
    // Our own blows cost this already (`Vitals::hurt_exhausts`); what the golden hearts take must not.
    let end = heard.vitals[&50].exhaustion;
    assert!((end - 0.2).abs() < 1.0e-5, "{end}");
    let mut player = Player::new(hungry());
    let hearts = potion_effect(json!([0, "absorption", 3, 600, 6]).as_array().unwrap());
    player.take("potion", vec![custom(vec![hearts])]);
    player.use_item();
    player.tick(0, Output::default(), false);
    let mut out = Output::default();
    player
        .session
        .take_damage(5.0, None, None, &mut out)
        .unwrap();
    let vitals = player.session.vitals();
    assert_eq!((vitals.health, vitals.exhaustion), (20.0, 0.0));
}

/// Natural healing goes up to the new maximum. The last sip comes a tick before a command would, so only the steps count.
#[test]
fn more_health_heals_by_itself() {
    let scene = scene("boost_heals_naturally");
    let steps = |all: Vec<f64>| -> Vec<f64> {
        let mut all = all;
        all.dedup();
        all
    };
    let heard = Player::new(None).play(scene);
    let ours = steps(heard.vitals.values().map(|v| v.health.into()).collect());
    let states = scene["state"].as_array().unwrap().iter();
    let real = steps(states.map(|state| state[1].as_f64().unwrap()).collect());
    assert_eq!(ours.len(), real.len(), "{ours:?}, not {real:?}");
    for (ours, real) in ours.iter().zip(&real) {
        assert!((ours - real).abs() < 1.0e-4, "{ours}, not {real}");
    }
}

#[test]
fn more_health_is_gone_with_its_effect() {
    for name in named("health_boost_") {
        health_alike(name);
    }
}

#[test]
fn effects_let_a_player_fall_deeper() {
    for name in named("fall_") {
        health_alike(name);
    }
}

#[test]
fn effects_let_a_player_breathe_under_water() {
    for name in ["water_water_breathing", "water_conduit_power"]
        .into_iter()
        .chain(NAUTILUS)
    {
        let scene = scene(name);
        let mut player = Player::new(None);
        let [x, y, z] = player.session.position().map(|v| v.floor() as i32);
        for up in 0..4 {
            assert!(player.world.set_block(x, y + up, z, WATER));
        }
        let heard = player.play(scene);
        let states = scene["state"].as_array().unwrap();
        // The real player got under water at another time, so only how the air changes is compared.
        let air = |tick: i32| {
            let last = states.iter().rev().find(|state| int(&state[0]) <= tick);
            last.unwrap()[6].as_f64().unwrap() as i32
        };
        let ours = |tick: i32| heard.vitals[&(tick - 1)].air;
        for tick in 2..130 {
            let (real, real_before) = (air(tick), air(tick - 1));
            if real_before > 295 || ours(tick - 1) > 295 {
                continue;
            }
            let change = ours(tick) - ours(tick - 1);
            assert_eq!(change, real - real_before, "{name}, tick {tick}");
        }
    }
}

#[test]
fn a_totem_saves_from_everything_but_the_void() {
    for name in [
        "totem_main",
        "totem_fire",
        "totem_starve",
        "totem_sonic_boom",
        "totem_void",
        "totem_kill",
        "totem_by_wither",
    ] {
        health_alike(name);
        let real = recorded(scene(name));
        let ours = Player::new(hungry()).play(scene(name)).told;
        let events = |told: &[(i32, Value)]| -> Vec<(i32, Value)> {
            let events = told.iter().filter(|(_, what)| what[0] == "event");
            events.cloned().collect()
        };
        assert_eq!(events(&ours), events(&real), "{name}");
        if !["totem_void", "totem_kill"].contains(&name) {
            assert_eq!(effects_told(&ours), effects_told(&real), "{name}");
        }
    }
}

#[test]
fn food_and_bottles_give_and_take_what_they_say() {
    for name in [
        "eat_golden_apple",
        "eat_enchanted_golden_apple",
        "eat_pufferfish",
        "eat_honey_bottle_poisoned",
        "eat_milk_poisoned",
        "eat_suspicious_stew_blindness",
        "eat_suspicious_stew_two",
        "eat_ominous_bottle_0",
        "eat_ominous_bottle_4",
    ] {
        let real = effects_told(&recorded(scene(name)));
        assert!(!real.is_empty(), "{name}");
        let ours = Player::with(MEALS, hungry()).play(scene(name)).told;
        assert_eq!(effects_told(&ours), real, "{name}");
    }
}

/// The real one was at 7.2 with the last bite, too.
#[test]
fn saturation_fills_twice_as_much_as_it_feeds() {
    let scene = scene("eat_suspicious_stew_two");
    let heard = Player::with(MEALS, hungry()).play(scene);
    for state in scene["state"].as_array().unwrap() {
        let tick = int(&state[0]) - 1;
        if tick < 52 {
            continue;
        }
        let (ours, real) = (heard.vitals[&tick].saturation, state[3].as_f64().unwrap());
        assert!(
            (f64::from(ours) - real).abs() < 1.0e-4,
            "{ours}, not {real}"
        );
    }
}

/// The real server, 599 meals at 0.3: both effects 170 times, never one alone.
#[test]
fn a_meal_is_lucky_for_all_its_effects_at_once() {
    const STACKS: i32 = 9;
    let mut player = Player::with(MEALS, None);
    for _ in 0..STACKS * 64 {
        player.take("half_the_time", Vec::new());
    }
    let mut lucky = 0;
    for tick in 0..STACKS * 64 {
        let slot = (tick / 64) as i16;
        player.send(&SetHeldSlot { slot });
        player.heard.told.clear();
        player.use_item();
        player.tick(tick, Output::default(), false);
        let given = player
            .heard
            .told
            .iter()
            .filter(|(_, what)| what[0] == "effect");
        match given.count() {
            0 => {}
            2 => lucky += 1,
            other => panic!("{other} of two effects"),
        }
    }
    // Six standard deviations of 576 rolls are 72.
    assert!((216..=360).contains(&lucky), "{lucky} of 576");
}
