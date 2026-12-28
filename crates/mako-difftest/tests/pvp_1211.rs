//! Fights of the real 1.21.11 client, replayed through the client itself: `LocalPlayer` gets the
//! recorded clientbound packets in the order the real client handled them and the scenario's keys,
//! and every tick its packets, motion, pose, hands and attack charge must be the real ones.
//! Recorded with `tools/oracle-1211` (`play_packets`, `remote_motion`).

use std::collections::BTreeMap;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};

use mako_client_v774::game_options::GameOptions;
use mako_client_v774::v774_controls::Controls;
use mako_client_v774::v774_game::mouse_look::MouseLook;
use mako_client_v774::v774_player::{Key, LocalPlayer, Outgoing};
use mako_client_v774::v774_settings::Setting;
use mako_physics_v774::{
    BlockPhysicsTable, Input, InteractionPacket, Interactor, MovePacket, Player, Pose, SentState,
    WorldCollider,
};
use mako_protocol::Packet;
use mako_protocol::v774::configuration::{Registry, RegistryEntry};
use mako_protocol::v774::entities::clientbound::{
    AcknowledgeBlockChange, EntityAttribute, EntityEvent, MoveEntityPos, MoveEntityPosRot,
    MoveEntityRot, OpenScreen, PlayerInfoRemove, PlayerInfoUpdate, RemoveEntities, RemoveMobEffect,
    RotateHead, SetEntityMotion, SetPassengers, SpawnEntity, SyncEntityPosition, TeleportEntity,
    UpdateAttributes, UpdateMobEffect,
};
use mako_protocol::v774::hud::clientbound::{Animate, PlayerRotation};
use mako_protocol::v774::metadata::clientbound::SetEntityData;
use mako_protocol::v774::play::clientbound::{
    BlockUpdate, Explosion, GameEvent, PlayerAbilities, SectionBlocksUpdate, SetHealth,
    SetHeldSlot, SyncPosition,
};
use mako_protocol::v774::session::PlayEvent;
use mako_protocol::v774::slot::Slot;
use mako_protocol::v774::slot::clientbound::{
    ContainerSetContent, ContainerSetSlot, Cooldown, SetEquipment, SetPlayerInventory,
};
use mako_world_v774::{
    AIR, BiomeSection, BlockRegistry, Column, Dimension, ItemRegistry, LightSection,
    RegistryLookups, ReportNames, Section, World, player_inventory_slot_to_menu_index,
};
use serde_json::{Value, json};

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const SETS: &[&str] = &[
    "1.21.11-pvp",
    "1.21.11-pvp-keys",
    "1.21.11-pvp-more",
    "1.21.11-pvp-moving",
    "1.21.11-pvp-pushers",
    "1.21.11-push-out",
    "1.21.11-push-out-scale",
    "1.21.11-double-tap",
    "1.21.11-sprint-hit",
    "1.21.11-spear",
    "1.21.11-spear-range",
    "1.21.11-pvp-heights",
    "1.21.11-pvp-interaction",
    "1.21.11-targets",
    "1.21.11-every-type",
    "1.21.11-eye-inside",
    "1.21.11-pick-edge",
    "1.21.11-pick-edge-fine",
    "1.21.11-place-into",
    "1.21.11-pvp-answers",
    "1.21.11-pvp-screens",
    "1.21.11-adventure",
    "1.21.11-place-tick",
    "1.21.11-current-edge",
    "1.21.11-current-edge-more",
    "1.21.11-brush",
    "1.21.11-mount-look",
    "1.21.11-mouse-look",
    "1.21.11-mouse-look-clicks",
    "1.21.11-mouse-look-more",
    "1.21.11-mouse-look-server",
    "1.21.11-mouse-look-slow",
    "1.21.11-spectator-more",
    "1.21.11-spectator-switch",
    "1.21.11-attribute-limits",
];
const TICK: f32 = 0.05;
const CLICKS: [&str; 5] = ["use_entity", "dig", "use_item", "use ", "swing"];
const ATTACK_SPEED: i32 = 4;
const BLOCK_INTERACTION_RANGE: i32 = 6;
const ENTITY_INTERACTION_RANGE: i32 = 10;
const ABILITY_INSTABUILD: i8 = 1 << 3;
const CREATIVE_RANGE: f64 = 5.0;
const OFF_HAND_MENU_SLOT: usize = 45;
const CHEST_MENU_SLOT: usize = 6;

/// The items of the scenarios: network id (the recorder's `items.json`) and the default components
/// the client reads (Minecraft Wiki).
fn items() -> Vec<(i32, &'static str, Value)> {
    let speed = |speed: f64| {
        json!({"minecraft:tool": {"rules": [
            {"blocks": "#minecraft:incorrect_for_wooden_tool", "correct_for_drops": false},
            {"blocks": "#minecraft:mineable/pickaxe", "correct_for_drops": true, "speed": speed}
        ]}})
    };
    let shovel = json!({"minecraft:tool": {"rules": [
        {"blocks": "#minecraft:incorrect_for_wooden_tool", "correct_for_drops": false},
        {"blocks": "#minecraft:mineable/shovel", "correct_for_drops": true, "speed": 2.0}
    ]}});
    let shield = json!({"minecraft:blocks_attacks": {"block_delay_seconds": 0.25}});
    let apple = json!({
        "minecraft:consumable": {},
        "minecraft:food": {"nutrition": 4, "can_always_eat": true}
    });
    let elytra = json!({
        "minecraft:glider": {},
        "minecraft:equippable": {"slot": "chest"},
        "minecraft:max_damage": 432
    });
    let spear = json!({
        "minecraft:piercing_weapon": {},
        "minecraft:kinetic_weapon": {},
        "minecraft:minimum_attack_charge": 1.0,
        "minecraft:use_effects": {"can_sprint": true, "speed_multiplier": 1.0},
        "minecraft:attack_range": {
            "min_reach": 2.0, "max_reach": 4.5,
            "min_creative_reach": 2.0, "max_creative_reach": 6.5,
            "hitbox_margin": 0.125
        }
    });
    let left = |id: &str| json!({"count": 1, "id": format!("minecraft:{id}")});
    let stew = json!({
        "minecraft:consumable": {},
        "minecraft:food": {"nutrition": 6},
        "minecraft:use_remainder": left("bowl")
    });
    let honey = json!({
        "minecraft:consumable": {"consume_seconds": 2.0, "animation": "drink"},
        "minecraft:food": {"nutrition": 6, "can_always_eat": true},
        "minecraft:use_remainder": left("glass_bottle")
    });
    let drink = |id: &str| {
        json!({
            "minecraft:consumable": {"animation": "drink"},
            "minecraft:use_remainder": left(id)
        })
    };
    // Weapons that break no blocks in Creative (Minecraft Wiki, tool component).
    let no_creative =
        || json!({"minecraft:tool": {"rules": [], "can_destroy_blocks_in_creative": false}});
    let block = |name: &str| json!({"translation": format!("block.minecraft.{name}")});
    vec![
        (1, "minecraft:stone", block("stone")),
        (28, "minecraft:dirt", block("dirt")),
        (321, "minecraft:obsidian", block("obsidian")),
        (862, "minecraft:elytra", elytra),
        (894, "minecraft:bow", json!({})),
        (895, "minecraft:arrow", json!({})),
        (912, "minecraft:wooden_shovel", shovel),
        (913, "minecraft:wooden_pickaxe", speed(2.0)),
        (934, "minecraft:iron_axe", json!({})),
        (936, "minecraft:diamond_sword", no_creative()),
        (1055, "minecraft:spyglass", json!({})),
        (946, "minecraft:stick", json!({})),
        (986, "minecraft:golden_apple", apple),
        (892, "minecraft:bowl", json!({})),
        (1012, "minecraft:bucket", json!({})),
        (1016, "minecraft:snowball", json!({})),
        (1031, "minecraft:egg", json!({})),
        (1053, "minecraft:fishing_rod", json!({})),
        (1115, "minecraft:ender_pearl", json!({})),
        (1219, "minecraft:wind_charge", json!({})),
        (1223, "minecraft:mace", no_creative()),
        (1242, "minecraft:firework_rocket", json!({})),
        (1282, "minecraft:end_crystal", json!({})),
        (1295, "minecraft:shield", shield),
        (1425, "minecraft:brush", json!({"minecraft:max_damage": 64})),
        (1299, "minecraft:iron_spear", spear),
        (1303, "minecraft:totem_of_undying", json!({})),
        (1120, "minecraft:glass_bottle", json!({})),
        (1381, "minecraft:honey_bottle", honey),
        (947, "minecraft:mushroom_stew", stew),
        (1121, "minecraft:potion", drink("glass_bottle")),
        (1018, "minecraft:milk_bucket", drink("bucket")),
        (891, "minecraft:flint_and_steel", json!({})),
        (939, "minecraft:diamond_axe", speed(8.0)),
        (1013, "minecraft:water_bucket", json!({})),
        (1082, "minecraft:bone_meal", json!({})),
        (1331, "minecraft:trident", no_creative()),
        (
            322,
            "minecraft:torch",
            json!({"translation": "block.minecraft.torch"}),
        ),
        (
            270,
            "minecraft:oak_slab",
            json!({"translation": "block.minecraft.oak_slab"}),
        ),
        (
            441,
            "minecraft:oak_stairs",
            json!({"translation": "block.minecraft.oak_stairs"}),
        ),
        (
            505,
            "minecraft:white_carpet",
            json!({"translation": "block.minecraft.white_carpet"}),
        ),
        (
            344,
            "minecraft:oak_fence",
            json!({"translation": "block.minecraft.oak_fence"}),
        ),
        (
            456,
            "minecraft:cobblestone_wall",
            json!({"translation": "block.minecraft.cobblestone_wall"}),
        ),
        (
            337,
            "minecraft:snow",
            json!({"translation": "block.minecraft.snow"}),
        ),
        (
            801,
            "minecraft:oak_trapdoor",
            json!({"translation": "block.minecraft.oak_trapdoor"}),
        ),
        (
            408,
            "minecraft:glass_pane",
            json!({"translation": "block.minecraft.glass_pane"}),
        ),
        (
            423,
            "minecraft:lily_pad",
            json!({"translation": "block.minecraft.lily_pad"}),
        ),
        (
            335,
            "minecraft:ladder",
            json!({"translation": "block.minecraft.ladder"}),
        ),
    ]
}

fn dir(kind: &str, set: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(kind).join(set)
}

fn int(v: &Value) -> Result<i32> {
    Ok(i32::try_from(v.as_i64().ok_or("expected integer")?)?)
}

fn num(v: &Value) -> Result<f64> {
    v.as_f64().ok_or_else(|| "expected number".into())
}

fn hex64(v: &Value) -> Result<u64> {
    Ok(u64::from_str_radix(v.as_str().ok_or("expected hex")?, 16)?)
}

fn hex32(v: &Value) -> Result<u32> {
    Ok(u32::from_str_radix(v.as_str().ok_or("expected hex")?, 16)?)
}

fn unhex(text: &str) -> Result<Vec<u8>> {
    (0..text.len())
        .step_by(2)
        .map(|at| {
            Ok(u8::from_str_radix(
                text.get(at..at + 2).ok_or("odd hex")?,
                16,
            )?)
        })
        .collect()
}

fn hex<P: Packet>(packet: &P) -> Result<String> {
    let mut body = Vec::new();
    packet.encode_body(&mut body)?;
    Ok(body.iter().map(|b| format!("{b:02x}")).collect())
}

fn registry(id: &str, entries: impl IntoIterator<Item = String>) -> Registry {
    Registry {
        id: id.to_string(),
        entries: entries
            .into_iter()
            .map(|id| RegistryEntry { id, data: None })
            .collect(),
    }
}

/// Names in network id order, with a filler where no scenario needs one.
fn by_id<'a>(names: impl IntoIterator<Item = (i32, &'a str)>) -> Result<Vec<String>> {
    let mut list = Vec::new();
    for (id, name) in names {
        let id = usize::try_from(id)?;
        while list.len() <= id {
            list.push(format!("mako:unused_{}", list.len()));
        }
        list[id] = name.to_string();
    }
    Ok(list)
}

/// The entity types of a recording by network id: each spawn packet's type is named in the list
/// of entities the recorder writes every tick.
fn entity_types(ticks: &[Value]) -> Result<Vec<String>> {
    let mut names = BTreeMap::new();
    for tick in ticks {
        for entity in tick["remote"].as_array().into_iter().flatten() {
            let name = entity["type"].as_str().ok_or("entity type")?;
            names.insert(int(&entity["id"])?, name.to_string());
        }
    }
    let mut kinds = BTreeMap::new();
    for tick in ticks {
        for packet in tick["packets"].as_array().into_iter().flatten() {
            if packet["type"] == "recv_add_entity" {
                let spawn: SpawnEntity = body(packet)?;
                if let Some(name) = names.get(&spawn.entity_id) {
                    kinds.insert(spawn.kind, name.as_str());
                }
            }
        }
    }
    by_id(kinds)
}

fn body<P: Packet>(packet: &Value) -> Result<P> {
    let bytes = unhex(
        packet["wire"]
            .as_str()
            .ok_or("a packet without its bytes")?,
    )?;
    let mut rest = bytes.as_slice();
    Ok(P::decode_body(&mut rest)?)
}

fn static_names(registry: &str) -> Result<ReportNames> {
    let path = dir("traces", "1.21.11-tooltips").join("static-registries.json");
    let all: Value = serde_json::from_slice(&fs::read(path)?)?;
    let names = all[registry].as_array().ok_or("registry")?;
    Ok(ReportNames::from_names(
        names.iter().filter_map(Value::as_str),
    ))
}

/// The state a scenario names: the default one with the properties it gives.
fn state_of(blocks: &BlockRegistry, text: &str) -> Result<mako_world_v774::BlockState> {
    let (name, wanted) = text
        .trim_end_matches(']')
        .split_once('[')
        .unwrap_or((text, ""));
    let default = blocks.default_state(name).ok_or("no such block")?;
    let given: BTreeMap<&str, &str> = wanted
        .split(',')
        .filter_map(|p| p.split_once('='))
        .collect();
    let info = blocks.state(default).ok_or("state")?;
    let properties: Vec<_> = info
        .properties
        .iter()
        .map(|(key, value)| (&**key, given.get(&**key).copied().unwrap_or(value)))
        .collect();
    (0..blocks.state_count())
        .filter_map(|id| u32::try_from(id).ok())
        .find(|id| {
            blocks.block_name(*id) == blocks.block_name(default)
                && properties
                    .iter()
                    .all(|(key, value)| blocks.property(*id, key) == Some(*value))
        })
        .ok_or_else(|| format!("no test block {text}").into())
}

struct Game {
    world: World,
    blocks: BlockRegistry,
    /// The game reads the blocks through this table as well.
    table: BlockPhysicsTable,
    local: LocalPlayer,
    out: Vec<Outgoing>,
}

impl Game {
    fn new(scenario: &Value, ticks: &[Value]) -> Result<Self> {
        // Every block with its real number, and every state of those the scenes use
        // (oracle run 52119094109).
        let report = dir("traces", "1.21.11-adventure").join("blocks.json");
        let blocks = BlockRegistry::from_file(&report)?;
        let listing = items();
        let report: serde_json::Map<String, Value> = listing
            .iter()
            .map(|(_, name, components)| {
                let mut entry = json!({"components": components});
                if let Some(key) = components.get("translation") {
                    entry = json!({"components": {"minecraft:item_name": {"translate": key}}});
                }
                ((*name).to_string(), entry)
            })
            .collect();
        let report = ItemRegistry::from_items_report(Value::Object(report).to_string().as_bytes())?;

        let mut world = World::new(Dimension::OVERWORLD);
        let mut names: Vec<_> = listing.iter().map(|(id, name, _)| (*id, *name)).collect();
        names.sort_unstable();
        let names = by_id(names)?;
        world.registries = RegistryLookups::from_registries(
            &[
                registry("minecraft:item", names),
                registry("minecraft:entity_type", entity_types(ticks)?),
            ],
            &[],
        )?;
        // `dig_tag` names this tag; the client gets its blocks from the server.
        let dirt = blocks.default_state("minecraft:dirt").ok_or("dirt")?;
        let dirt = blocks.block_protocol_id(dirt).ok_or("dirt")?;
        world
            .registries
            .set_tag("minecraft:block", "minecraft:dirt", &[dirt]);
        for x in -8..=8 {
            for z in -8..=8 {
                world.insert_column(x, z, air_column());
            }
        }
        for b in scenario["blocks"].as_array().ok_or("blocks")? {
            let corner = |key: &str| -> Result<[i32; 3]> {
                let list = b[key].as_array().ok_or("corner")?;
                Ok([int(&list[0])?, int(&list[1])?, int(&list[2])?])
            };
            let (from, to) = (corner("from")?, corner("to")?);
            let state = state_of(&blocks, b["state"].as_str().ok_or("state")?)?;
            for x in from[0]..=to[0] {
                for y in from[1]..=to[1] {
                    for z in from[2]..=to[2] {
                        world.set_block(x, y, z, state);
                    }
                }
            }
        }
        let slots = &mut world.inventory.player_slots;
        let mut put = |menu: usize, stack: &Value| -> Result {
            let name = stack["item"].as_str().ok_or("item")?;
            let item_id = listing
                .iter()
                .find(|(_, item, _)| *item == name)
                .map(|(id, ..)| *id)
                .ok_or_else(|| format!("no test item {name}"))?;
            *slots.get_mut(menu).ok_or("menu slot")? = Slot {
                count: stack.get("count").map(int).transpose()?.unwrap_or(1),
                item_id,
                ..Slot::empty()
            };
            Ok(())
        };
        for (key, first) in [("hotbar", 0), ("inventory", 9)] {
            for stack in scenario[key].as_array().into_iter().flatten() {
                let menu = player_inventory_slot_to_menu_index(int(&stack["slot"])? + first);
                put(menu.ok_or("inventory slot")?, stack)?;
            }
        }
        if scenario["offhand"].is_object() {
            put(OFF_HAND_MENU_SLOT, &scenario["offhand"])?;
        }
        if scenario["elytra"] == true {
            put(CHEST_MENU_SLOT, &json!({"item": "minecraft:elytra"}))?;
        }

        let mut local = LocalPlayer::new();
        local.set_report_data(
            &report,
            static_names("minecraft:attribute")?,
            static_names("minecraft:mob_effect")?,
        );
        let mut game = Self {
            world,
            table: BlockPhysicsTable::new(&blocks),
            blocks,
            local,
            out: Vec::new(),
        };
        game.start(scenario, ticks)?;
        Ok(game)
    }

    /// The player as the recording finds it: its hands and attack charge have settled.
    fn start(&mut self, scenario: &Value, ticks: &[Value]) -> Result {
        let initial = &ticks[0];
        let creative = scenario["creative"].as_bool().unwrap_or(false);
        let id = int(&initial["entity_id"])?;
        self.local.join(id, i8::from(creative), false);
        self.local.replace_physics(build_player(initial)?);
        let mut attributes = vec![(
            ATTACK_SPEED,
            f64::from_bits(hex64(&ticks[1]["attack_speed"])?),
        )];
        if creative {
            self.local.apply_abilities(ABILITY_INSTABUILD, 0.05, 0.1);
            attributes.push((BLOCK_INTERACTION_RANGE, CREATIVE_RANGE));
            attributes.push((ENTITY_INTERACTION_RANGE, CREATIVE_RANGE));
        }
        let attributes = attributes
            .into_iter()
            .map(|(id, base)| EntityAttribute {
                id,
                base,
                modifiers: Vec::new(),
            })
            .collect();
        let packet = UpdateAttributes {
            entity_id: id,
            attributes,
        };
        self.apply(PlayEvent::Attributes(packet));
        self.tick(Input::default());
        if let Some(food) = scenario["food"].as_i64() {
            self.apply(PlayEvent::Health(SetHealth {
                health: 20.0,
                food: i32::try_from(food)?,
                saturation: 0.0,
            }));
        }
        let mut interactor = Interactor::with_sequence(int(&initial["interaction_sequence"])?);
        let _ = interactor.select_slot(self.local.selected_slot());
        interactor.set_attack_speed(self.local.physics().attributes.attack_speed);
        let charge = f32::from_bits(hex32(&initial["attack_progress"])?);
        if charge < 1.0 {
            interactor.reset_attack();
            while interactor.attack_strength(0.5) < charge - 1.0e-4 {
                interactor.tick_attack();
            }
        }
        self.local.replace_interactor(interactor);
        let mut player = build_player(initial)?;
        let before = self.local.physics();
        player.attributes = before.attributes;
        player.abilities = before.abilities;
        player.has_glider = before.has_glider;
        player.food_level = before.food_level;
        self.local.replace_physics(player);
        self.out.clear();
        Ok(())
    }

    /// One recorded clientbound packet, as the game hands it on.
    fn receive(&mut self, packet: &Value) -> Result {
        let kind = packet["type"].as_str().unwrap_or("");
        let class = packet["class"].as_str().unwrap_or("");
        let event = match (kind, class) {
            ("recv_add_entity", _) => {
                PlayEvent::SpawnEntity(Box::new(body::<SpawnEntity>(packet)?))
            }
            ("recv_remove_entities", _) => {
                PlayEvent::RemoveEntities(body::<RemoveEntities>(packet)?)
            }
            ("recv_move_entity", "Pos") => PlayEvent::MoveEntityPos(body::<MoveEntityPos>(packet)?),
            ("recv_move_entity", "PosRot") => {
                PlayEvent::MoveEntityPosRot(body::<MoveEntityPosRot>(packet)?)
            }
            ("recv_move_entity", "Rot") => PlayEvent::MoveEntityRot(body::<MoveEntityRot>(packet)?),
            ("recv_rotate_head", _) => PlayEvent::RotateHead(body::<RotateHead>(packet)?),
            ("recv_entity_position_sync", _) => {
                PlayEvent::SyncEntityPosition(body::<SyncEntityPosition>(packet)?)
            }
            ("recv_teleport_entity", _) => {
                PlayEvent::TeleportEntity(body::<TeleportEntity>(packet)?)
            }
            ("recv_set_passengers", _) => PlayEvent::Passengers(body::<SetPassengers>(packet)?),
            ("recv_set_entity_motion", _) => {
                PlayEvent::EntityMotion(body::<SetEntityMotion>(packet)?)
            }
            ("recv_set_entity_data", _) => PlayEvent::SetEntityData(body::<SetEntityData>(packet)?),
            ("recv_set_equipment", _) => PlayEvent::SetEquipment(body::<SetEquipment>(packet)?),
            ("recv_entity_event", _) => PlayEvent::EntityEvent(body::<EntityEvent>(packet)?),
            ("recv_animate", _) => PlayEvent::Animate(body::<Animate>(packet)?),
            ("recv_update_attributes", _) => {
                PlayEvent::Attributes(body::<UpdateAttributes>(packet)?)
            }
            ("recv_update_mob_effect", _) => PlayEvent::MobEffect(body::<UpdateMobEffect>(packet)?),
            ("recv_remove_mob_effect", _) => {
                PlayEvent::RemoveMobEffect(body::<RemoveMobEffect>(packet)?)
            }
            ("recv_player_position", _) => PlayEvent::Position(body::<SyncPosition>(packet)?),
            ("recv_player_rotation", _) => {
                PlayEvent::PlayerRotation(body::<PlayerRotation>(packet)?)
            }
            ("recv_player_abilities", _) => PlayEvent::Abilities(body::<PlayerAbilities>(packet)?),
            ("recv_set_held_slot", _) => PlayEvent::HeldSlot(body::<SetHeldSlot>(packet)?.slot),
            ("recv_set_health", _) => PlayEvent::Health(body::<SetHealth>(packet)?),
            ("recv_cooldown", _) => PlayEvent::Cooldown(body::<Cooldown>(packet)?),
            ("recv_player_info_update", _) => {
                PlayEvent::PlayerInfoUpdate(body::<PlayerInfoUpdate>(packet)?)
            }
            ("recv_player_info_remove", _) => {
                PlayEvent::PlayerInfoRemove(body::<PlayerInfoRemove>(packet)?)
            }
            ("recv_open_screen", _) => PlayEvent::OpenScreen(body::<OpenScreen>(packet)?),
            ("recv_game_event", _) => PlayEvent::GameEvent(body::<GameEvent>(packet)?),
            ("recv_explode", _) => PlayEvent::Explosion(Box::new(body::<Explosion>(packet)?)),
            ("recv_block_update", _) => PlayEvent::BlockUpdate(body::<BlockUpdate>(packet)?),
            ("recv_section_blocks_update", _) => {
                PlayEvent::SectionBlocksUpdate(body::<SectionBlocksUpdate>(packet)?)
            }
            ("recv_block_changed_ack", _) => {
                PlayEvent::AcknowledgeBlockChange(body::<AcknowledgeBlockChange>(packet)?.sequence)
            }
            ("recv_container_set_slot", _) => {
                PlayEvent::ContainerSetSlot(Box::new(body::<ContainerSetSlot>(packet)?))
            }
            ("recv_container_set_content", _) => {
                PlayEvent::ContainerSetContent(Box::new(body::<ContainerSetContent>(packet)?))
            }
            ("recv_set_player_inventory", _) => {
                PlayEvent::SetPlayerInventory(Box::new(body::<SetPlayerInventory>(packet)?))
            }
            _ => return Ok(()),
        };
        self.apply(event);
        Ok(())
    }

    fn apply(&mut self, event: PlayEvent) {
        let consumed = self.local.apply_event(&event, &mut self.out);
        self.local.commit_spent(&mut self.world);
        if consumed {
            return;
        }
        let entities = &mut self.world.entities;
        match event {
            PlayEvent::SpawnEntity(p) => entities.spawn(&p),
            PlayEvent::RemoveEntities(p) => {
                entities.remove(&p);
            }
            PlayEvent::MoveEntityPos(p) => {
                entities.move_rel(&p);
            }
            PlayEvent::MoveEntityPosRot(p) => {
                entities.move_rel_rot(&p);
            }
            PlayEvent::MoveEntityRot(p) => {
                entities.rotate(&p);
            }
            PlayEvent::RotateHead(p) => {
                entities.rotate_head(&p);
            }
            PlayEvent::SyncEntityPosition(p) => {
                entities.sync_position(&p);
            }
            PlayEvent::TeleportEntity(p) => {
                entities.teleport(&p);
            }
            PlayEvent::SetEntityData(p) => {
                entities.apply_metadata(&p);
            }
            PlayEvent::Attributes(p) => {
                entities.update_attributes(&p);
            }
            PlayEvent::SetEquipment(p) => {
                entities.apply_equipment(&p);
            }
            PlayEvent::Explosion(p) => self.local.apply_explosion(p.player_knockback),
            PlayEvent::BlockUpdate(p) => {
                let at = [p.location.x, p.location.y, p.location.z];
                if !self
                    .local
                    .hold_block_update(at, p.block_state as mako_world_v774::BlockState)
                {
                    let _ = self.world.apply_block_update(&p);
                }
            }
            PlayEvent::SectionBlocksUpdate(p) => {
                self.local.apply_section_update(&mut self.world, &p);
            }
            PlayEvent::AcknowledgeBlockChange(sequence) => {
                self.local
                    .acknowledge_block_changes(&mut self.world, sequence);
            }
            PlayEvent::Passengers(p) => {
                self.local.passengers_changed(p.entity_id, &p.passengers);
                entities.set_passengers(&p);
            }
            PlayEvent::PlayerInfoUpdate(p) => self.world.players.apply_update(&p),
            PlayEvent::PlayerInfoRemove(p) => {
                self.world.players.apply_remove(&p);
            }
            PlayEvent::OpenScreen(p) => self.world.inventory.open_screen(&p),
            PlayEvent::ContainerSetSlot(p) => {
                self.world.inventory.apply_slot(&p);
            }
            PlayEvent::ContainerSetContent(p) => {
                self.world.inventory.apply_content(&p);
            }
            PlayEvent::SetPlayerInventory(p) => {
                self.world.inventory.apply_player_inventory(&p);
            }
            _ => {}
        }
    }

    fn tick(&mut self, input: Input) {
        self.local.gather_pushers(&self.world, "oracle");
        let collider = WorldCollider::new(&self.world, &self.blocks).with_table(&self.table);
        self.local.advance(TICK, input, &collider, &mut self.out);
        self.local.commit_predicted_placements(&mut self.world);
    }

    /// The keys the recorder pressed in a tick (`Input.java`).
    fn press(&mut self, step: &Value, first: bool) -> Result {
        let keys = step["keys"].as_str().unwrap_or("");
        let has = |key: char| keys.contains(key);
        let down = first && step["still_held"] != true;
        for key in step["hotbar_keys"].as_array().into_iter().flatten() {
            if first {
                self.local.press(Key::Hotbar(i16::try_from(int(key)? - 1)?));
            }
        }
        if first && let Some(slot) = step["slot"].as_i64() {
            self.local.select_slot(i16::try_from(slot)?);
        }
        let extra = |key: &str| {
            if first {
                step[key].as_u64().unwrap_or(0)
            } else {
                0
            }
        };
        for _ in 0..u64::from(has('C') || has('L') && down) + extra("attack_clicks") {
            self.local.press(Key::Attack);
        }
        for _ in 0..u64::from(has('V') || has('U') && down) + extra("use_clicks") {
            self.local.press(Key::Use);
        }
        if first && step["drop_key"] == true {
            self.local.press(Key::Drop { stack: false });
        }
        if first && step["swap_key"] == true {
            self.local.press(Key::SwapHands);
        }
        if first && has('M') {
            self.local.press(Key::Pick { data: false });
        }
        self.local.hold(has('L'), has('U'));
        Ok(())
    }

    fn compare(&self, want: &Value, clicks_only: bool) -> Result<Vec<String>> {
        let mut diffs = Vec::new();
        let mut check = |what: &str, ours: String, theirs: String| {
            if ours != theirs {
                diffs.push(format!("{what}: ours {ours} vs vanilla {theirs}"));
            }
        };
        let mut ours = sent(&self.out)?;
        let mut theirs = recorded(want)?;
        if clicks_only {
            for list in [&mut ours, &mut theirs] {
                list.retain(|packet| CLICKS.iter().any(|kind| packet.starts_with(kind)));
            }
            check("clicks", format!("{ours:?}"), format!("{theirs:?}"));
            return Ok(diffs);
        }
        check("packets", format!("{ours:?}"), format!("{theirs:?}"));
        let player = self.local.physics();
        for (axis, name) in ["x", "y", "z"].iter().enumerate() {
            let show = |v: f64| format!("{:e}", v + 0.0);
            check(
                name,
                show(player.position[axis]),
                show(f64::from_bits(hex64(&want[name])?)),
            );
            check(
                &format!("motion_{name}"),
                show(player.velocity[axis]),
                show(f64::from_bits(hex64(&want[format!("motion_{name}")])?)),
            );
        }
        for (name, ours) in [
            ("on_ground", player.on_ground),
            ("sprinting", player.sprinting),
            ("collided_horizontally", player.horizontal_collision),
            ("destroying", self.local.is_destroying()),
            ("using", self.local.using_item()),
            ("blocking", self.local.item_user().blocking()),
        ] {
            check(name, ours.to_string(), want[name].to_string());
        }
        check("pose", pose_name(player.pose).into(), string(&want["pose"]));
        check(
            "fall_distance",
            format!("{:e}", player.fall_distance),
            format!("{:e}", f64::from_bits(hex64(&want["fall_distance"])?)),
        );
        let progress = self
            .local
            .dig_progress()
            .map_or(0.0, |(_, progress)| progress);
        // The real client keeps the number of the last dig until the next one.
        if want["destroying"] == true {
            check(
                "destroy_progress",
                progress.to_string(),
                f32::from_bits(hex32(&want["destroy_progress"])?).to_string(),
            );
        }
        check(
            "attack_progress",
            self.local.interactor().attack_strength(0.5).to_string(),
            f32::from_bits(hex32(&want["attack_progress"])?).to_string(),
        );
        if let Some(slot) = want["selected"].as_i64() {
            check(
                "slot",
                self.local.selected_slot().to_string(),
                slot.to_string(),
            );
        }
        if want["held"].is_object() {
            let held = self.world.inventory.hotbar_item(self.local.selected_slot());
            let name = self.world.registries.item_name(held.item_id);
            let ours = if held.is_empty() {
                "nothing".to_string()
            } else {
                format!("{} {}", held.count, name.unwrap_or("?"))
            };
            let theirs = match want["held"]["item"].as_str() {
                Some(item) => format!("{} {item}", want["held"]["count"]),
                None => "nothing".to_string(),
            };
            check("held", ours, theirs);
        }
        Ok(diffs)
    }
}

fn string(v: &Value) -> String {
    v.as_str().unwrap_or("").to_string()
}

fn air_column() -> Column {
    let dimension = Dimension::OVERWORLD;
    Column {
        sections: vec![Section::Uniform(AIR); dimension.sections()],
        biomes: vec![BiomeSection::Uniform(0); dimension.sections()],
        sky_light: vec![LightSection::Uniform(0); dimension.light_sections()],
        block_light: vec![LightSection::Uniform(0); dimension.light_sections()],
        block_entities: Default::default(),
    }
}

fn pose_name(pose: Pose) -> &'static str {
    match pose {
        Pose::Standing => "STANDING",
        Pose::Crouching => "CROUCHING",
        Pose::Swimming => "SWIMMING",
        Pose::FallFlying => "FALL_FLYING",
        Pose::SpinAttack => "SPIN_ATTACK",
        Pose::Sleeping => "SLEEPING",
        Pose::Dying => "DYING",
    }
}

fn build_player(initial: &Value) -> Result<Player> {
    let f64_of = |v: &Value| -> Result<f64> { Ok(f64::from_bits(hex64(v)?)) };
    let f32_of = |v: &Value| -> Result<f32> { Ok(f32::from_bits(hex32(v)?)) };
    let mut player = Player::new(
        f64_of(&initial["x"])?,
        f64_of(&initial["y"])?,
        f64_of(&initial["z"])?,
        f32_of(&initial["yaw"])?,
        f32_of(&initial["pitch"])?,
    );
    player.velocity = [
        f64_of(&initial["motion_x"])?,
        f64_of(&initial["motion_y"])?,
        f64_of(&initial["motion_z"])?,
    ];
    player.on_ground = initial["on_ground"].as_bool().ok_or("on_ground")?;
    player.fall_distance = f64_of(&initial["fall_distance"])?;
    player.attributes.movement_speed = f64_of(&initial["attributes"]["movement_speed"]["value"])?;
    let last = &initial["last_sent"];
    player.sent = SentState {
        position: [
            f64_of(&last["x"])?,
            f64_of(&last["y"])?,
            f64_of(&last["z"])?,
        ],
        yaw: f32_of(&last["yaw"])?,
        pitch: f32_of(&last["pitch"])?,
        on_ground: last["on_ground"].as_bool().ok_or("on_ground")?,
        horizontal_collision: last["horizontal_collision"].as_bool().unwrap_or(false),
        ticks_since_position: int(&last["ticks_since_position"])?,
        inputs: Some(u8::try_from(int(&last["input"])?)?),
    };
    Ok(player)
}

/// What the client sent in a tick, one string a packet.
fn sent(out: &[Outgoing]) -> Result<Vec<String>> {
    out.iter()
        .map(|packet| {
            Ok(match packet {
                Outgoing::Input(p) => format!("input {}", p.inputs),
                Outgoing::Move(MovePacket::Pos(p)) => {
                    format!("position {} {} {} {}", p.x, p.y, p.z, p.flags)
                }
                Outgoing::Move(MovePacket::PosRot(p)) => format!(
                    "position_look {} {} {} {} {} {}",
                    p.x, p.y, p.z, p.yaw, p.pitch, p.flags
                ),
                Outgoing::Move(MovePacket::Rot(p)) => {
                    format!("look {} {} {}", p.yaw, p.pitch, p.flags)
                }
                Outgoing::Move(MovePacket::StatusOnly(p)) => format!("ground {}", p.flags),
                Outgoing::Interact(InteractionPacket::Attack(p)) => {
                    format!("use_entity {}", hex(p)?)
                }
                Outgoing::Interact(InteractionPacket::Swing(p)) => {
                    format!(
                        "swing {}",
                        if p.hand == 0 { "MAIN_HAND" } else { "OFF_HAND" }
                    )
                }
                Outgoing::Interact(InteractionPacket::Action(p)) => format!("dig {}", hex(p)?),
                Outgoing::Interact(InteractionPacket::UseItemOn(p)) => {
                    format!("use_item {}", hex(p)?)
                }
                Outgoing::Interact(InteractionPacket::UseItem(p)) => format!("use {}", hex(p)?),
                Outgoing::Interact(InteractionPacket::HeldSlot(p)) => {
                    format!("held_item {}", p.slot)
                }
                Outgoing::PlayerCommand(p) => format!("action {}", hex(p)?),
                Outgoing::PickBlock(_) => "ServerboundPickItemFromBlockPacket".into(),
                Outgoing::PickEntity(_) => "ServerboundPickItemFromEntityPacket".into(),
                Outgoing::ConfirmTeleport(_) => "ServerboundAcceptTeleportationPacket".into(),
                Outgoing::TickEnd(_) => "ServerboundClientTickEndPacket".into(),
                other => format!("{other:?}"),
            })
        })
        .collect()
}

/// What the real client sent in a tick, in the words of [`sent`].
fn recorded(want: &Value) -> Result<Vec<String>> {
    let mut list = Vec::new();
    for p in want["packets"].as_array().ok_or("packets")? {
        let kind = p["type"].as_str().ok_or("type")?;
        let b64 = |key: &str| -> Result<f64> { Ok(f64::from_bits(hex64(&p[key])?)) };
        let b32 = |key: &str| -> Result<f32> { Ok(f32::from_bits(hex32(&p[key])?)) };
        let flags = mako_physics_v774::movement_flags(
            p["on_ground"].as_bool().unwrap_or(false),
            p["horizontal_collision"].as_bool().unwrap_or(false),
        );
        match kind {
            "input" => list.push(format!("input {}", int(&p["bits"])?)),
            "position" => list.push(format!(
                "position {} {} {} {flags}",
                b64("x")?,
                b64("y")?,
                b64("z")?
            )),
            "position_look" => list.push(format!(
                "position_look {} {} {} {} {} {flags}",
                b64("x")?,
                b64("y")?,
                b64("z")?,
                b32("yaw")?,
                b32("pitch")?
            )),
            "look" => list.push(format!("look {} {} {flags}", b32("yaw")?, b32("pitch")?)),
            "ground" => list.push(format!("ground {flags}")),
            "use_entity" | "dig" | "use_item" | "use" | "action" => {
                list.push(format!("{kind} {}", string(&p["wire"])));
            }
            "swing" => list.push(format!("swing {}", string(&p["hand"]))),
            "held_item" => list.push(format!("held_item {}", p["slot"])),
            // The recorder's own server and options, not the fight.
            "other"
                if p["class"] != "ServerboundChunkBatchReceivedPacket"
                    && p["class"] != "ServerboundClientInformationPacket" =>
            {
                list.push(string(&p["class"]));
            }
            _ => {}
        }
    }
    Ok(list)
}

fn input_of(step: &Value) -> Input {
    let keys = step["keys"].as_str().unwrap_or("");
    Input {
        forward: keys.contains('W'),
        backward: keys.contains('S'),
        left: keys.contains('A'),
        right: keys.contains('D'),
        jump: keys.contains('J'),
        shift: keys.contains('N'),
        sprint: keys.contains('R'),
        using_item: false,
    }
}

/// A ride is compared by `riding_client_1211`, and a spectator who attacks looks through the entity
/// from then on, which this harness does not play.
fn clicks_only(scenario: &Value) -> Result<bool> {
    let name = scenario["name"].as_str().ok_or("name")?;
    let rides = ["mount_", "boat_passenger_", "into_own_", "into_passenger_"];
    Ok(name.starts_with("spec_") || rides.iter().any(|kind| name.starts_with(kind)))
}

/// Rides, watching another entity and a respawn are not played here: only the look counts.
fn look_only(scenario: &Value) -> bool {
    let name = scenario["name"].as_str().unwrap_or("");
    let mounts = ["click_", "ride_", "turned_"];
    let others = ["boat", "z4_boat", "z5_horse", "z6_spectate", "z7_respawn"];
    scenario["free_look"] == true
        && (mounts.iter().any(|kind| name.starts_with(kind)) || others.contains(&name))
}

fn replay(scenario: &Value, trace: &Value) -> Result<Option<String>> {
    let clicks_only = clicks_only(scenario)?;
    let look_only = look_only(scenario);
    let compare = |game: &Game, want: &Value| {
        if look_only {
            let ours = [game.local.yaw(), game.local.pitch()].map(f32::to_bits);
            let real = [hex32(&want["yaw"])?, hex32(&want["pitch"])?];
            let show = |look: [u32; 2]| look.map(f32::from_bits);
            return Ok((ours != real)
                .then(|| format!("look: ours {:?} vs vanilla {:?}", show(ours), show(real))));
        }
        let diffs = game.compare(want, clicks_only)?;
        Ok((!diffs.is_empty()).then(|| diffs.join("\n    ")))
    };
    play(scenario, trace, compare)
}

/// The mouse of a scenario with a `look` block, and the reports the recorder fed frame by frame.
struct Mouse<'a> {
    look: MouseLook,
    controls: Controls,
    script: &'a Value,
    fed: bool,
    held: bool,
}

impl<'a> Mouse<'a> {
    fn new(script: &'a Value) -> Self {
        let mut options = GameOptions::default();
        options.sensitivity = script["sensitivity"].as_f64().unwrap_or(0.5) as f32;
        options.invert_mouse = script["invert_y"] == true;
        if script["invert_x"] == true {
            options.modern.toggle(Setting::InvertMouseX);
        }
        Self {
            look: MouseLook::default(),
            controls: Controls::new(&options),
            script,
            fed: false,
            held: true,
        }
    }

    /// The frames before a tick: each ends with the turn, and its look must be the real client's
    /// down to the last bit. What is fed after it belongs to the next frame. `packets` are those of
    /// the tick; the ones that came before a frame are taken off.
    fn frames(
        &mut self,
        game: &mut Game,
        want: &Value,
        packets: &mut &[Value],
    ) -> Result<Option<String>> {
        let count = packets.len();
        for frame in want["look"].as_array().into_iter().flatten() {
            let come = usize::try_from(frame["packets"].as_u64().unwrap_or(0))?;
            let (now, later) = packets.split_at(come - (count - packets.len()));
            *packets = later;
            for packet in now {
                game.receive(packet)?;
            }
            let real = [hex32(&frame["yaw"])?, hex32(&frame["pitch"])?];
            let held = frame["grabbed"] == true;
            if held && !self.held {
                self.look.hold();
            }
            self.held = held;
            if !self.fed {
                self.look.clear();
                set_look(&mut game.local, real);
            } else if held {
                let slow = if game.local.scoping() { 0.125 } else { 1.0 };
                self.look.turn(&self.controls, slow, &mut game.local);
            } else {
                self.look.clear();
            }
            let ours = [game.local.yaw(), game.local.pitch()];
            if ours.map(f32::to_bits) != real {
                let real = real.map(f32::from_bits);
                return Ok(Some(format!("look {ours:?}, real {real:?} ({frame})")));
            }
            let Some(at) = frame["fed"].as_u64() else {
                continue;
            };
            self.fed = true;
            let fed = &self.script["frames"][usize::try_from(at)?];
            self.report(&fed["events"])?;
            // The recorder presses and lets go before the next tick.
            match fed["button"].as_u64() {
                Some(0) => {
                    game.local.press(Key::Attack);
                    game.local.release_attack();
                }
                Some(1) => {
                    game.local.press(Key::Use);
                    game.local.release_use();
                }
                Some(2) => game.local.press(Key::Pick { data: false }),
                _ => {}
            }
            self.report(&fed["after"])?;
        }
        Ok(None)
    }

    fn report(&mut self, reports: &Value) -> Result {
        for report in reports.as_array().into_iter().flatten() {
            self.look.add(num(&report[0])?, num(&report[1])?);
        }
        Ok(())
    }
}

fn set_look(local: &mut LocalPlayer, [yaw, pitch]: [u32; 2]) {
    local.apply_rotation(&PlayerRotation {
        yaw: f32::from_bits(yaw),
        relative_yaw: false,
        pitch: f32::from_bits(pitch),
        relative_pitch: false,
    });
}

/// Plays a recording until `check` finds something wrong after a tick.
fn play(
    scenario: &Value,
    trace: &Value,
    mut check: impl FnMut(&Game, &Value) -> Result<Option<String>>,
) -> Result<Option<String>> {
    let ticks = trace["ticks"].as_array().ok_or("ticks")?;
    let mut game = Game::new(scenario, ticks)?;
    let mut yaw = num(&scenario["start"]["yaw"])? as f32;
    let mut pitch = num(&scenario["start"]["pitch"])? as f32;
    let clicks_only = clicks_only(scenario)?;
    let steps = scenario["steps"].as_array().ok_or("steps")?;
    let mut script = steps.iter().flat_map(|step| {
        let count = step["ticks"].as_u64().unwrap_or(0);
        (0..count).map(move |at| (step, at == 0))
    });
    let free_look = scenario["free_look"] == true;
    let mut mouse = scenario["look"]
        .is_object()
        .then(|| Mouse::new(&scenario["look"]));
    for (tick, want) in ticks[1..].iter().enumerate() {
        let (step, first) = script.next().ok_or("trace longer than the scenario")?;
        game.out.clear();
        let mut packets = want["packets"].as_array().map_or(&[][..], Vec::as_slice);
        if let Some(mouse) = &mut mouse {
            if let Some(problem) = mouse.frames(&mut game, want, &mut packets)? {
                return Ok(Some(format!("before tick {tick}: {problem}")));
            }
            // These two screens stop the singleplayer game, and with it the player.
            if matches!(
                want["screen"].as_str(),
                Some("PauseScreen" | "AdvancementsScreen")
            ) {
                return Ok(None);
            }
        }
        let early = first && step["click_early"] == true;
        if early {
            game.press(step, first)?;
        }
        for packet in packets {
            game.receive(packet)?;
        }
        let turns = step["yaw"].is_number() || step["pitch"].is_number();
        yaw = step["yaw"].as_f64().map_or(yaw, |yaw| yaw as f32);
        pitch = step["pitch"].as_f64().map_or(pitch, |pitch| pitch as f32);
        if clicks_only {
            // A boat turns the rider's look back into its own range.
            yaw = f32::from_bits(hex32(&want["yaw"])?);
        }
        match &mouse {
            Some(mouse) if mouse.fed => {}
            Some(_) => set_look(
                &mut game.local,
                [hex32(&want["yaw"])?, hex32(&want["pitch"])?],
            ),
            // With `free_look` the recorder sets the look only where a step gives one.
            None if free_look && tick > 0 && !(first && turns) => {}
            None => set_look(&mut game.local, [yaw, pitch].map(f32::to_bits)),
        }
        if !early {
            game.press(step, first)?;
        }
        let screen = want["screen"].as_str().unwrap_or("");
        // The recorder opens these two with their keys, inside the tick.
        let by_key = matches!(screen, "InventoryScreen" | "ChatScreen");
        game.local.set_screen(!screen.is_empty(), by_key);
        game.tick(input_of(step));
        if let Some(problem) = check(&game, want)? {
            return Ok(Some(format!("tick {tick}: {problem}")));
        }
    }
    if script.next().is_some() {
        return Err("trace shorter than the scenario".into());
    }
    Ok(None)
}

#[test]
fn fights_match_the_real_client_tick_for_tick() -> Result {
    let only = std::env::var("PVP_ONLY").ok();
    let mut failures = Vec::new();
    let mut count = 0;
    for set in SETS {
        let mut paths = Vec::new();
        for entry in fs::read_dir(dir("scenarios", set))? {
            paths.push(entry?.path());
        }
        paths.sort();
        for path in paths {
            let scenario: Value = serde_json::from_slice(&fs::read(&path)?)?;
            let name = scenario["name"].as_str().ok_or("name")?;
            // The smooth camera is missing (`v774_controls.rs` has no part of it).
            if name == "warmup"
                || scenario["look"]["smooth"] == true
                || only.as_deref().is_some_and(|only| only != name)
            {
                continue;
            }
            count += 1;
            let trace = dir("traces", set).join(format!("{name}.json"));
            let read = || -> Result<Value> { Ok(serde_json::from_slice(&fs::read(&trace)?)?) };
            match read().and_then(|trace| replay(&scenario, &trace)) {
                Ok(None) => {}
                Ok(Some(failure)) => failures.push(format!("{set}/{name} {failure}")),
                Err(error) => failures.push(format!("{set}/{name}: {error}")),
            }
        }
    }
    assert!(count > 0);
    assert!(
        failures.is_empty(),
        "{} of {count}, first mismatch each:\n{}",
        failures.len(),
        failures.join("\n")
    );
    Ok(())
}

/// With a `hitbox_margin` the real client hits later than reach and margin added up, by a rule
/// that is not known. Ours never hits on a click on which the real one only swings. Ten of the
/// series end before the target is near enough for ours.
#[test]
fn weapons_never_reach_further_than_the_real_client() -> Result {
    const SET: &str = "1.21.11-reach-margin";
    let mut failures = Vec::new();
    let (mut count, mut reached) = (0, 0);
    for entry in fs::read_dir(dir("scenarios", SET))? {
        let scenario: Value = serde_json::from_slice(&fs::read(entry?.path())?)?;
        let name = scenario["name"].as_str().ok_or("name")?;
        let trace = fs::read(dir("traces", SET).join(format!("{name}.json")))?;
        let mut hits = 0;
        let problem = play(&scenario, &serde_json::from_slice(&trace)?, |game, want| {
            let ours = sent(&game.out)?.iter().any(|p| p.starts_with("use_entity"));
            let theirs = recorded(want)?.iter().any(|p| p.starts_with("use_entity"));
            hits += u32::from(ours);
            Ok((ours && !theirs).then(|| "we hit, the real client does not".to_string()))
        })?;
        failures.extend(problem.map(|problem| format!("{name} {problem}")));
        reached += u32::from(hits > 0);
        count += 1;
    }
    assert_eq!((count, reached), (23, 13));
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    Ok(())
}
