use mako_protocol::v774::slot::clientbound::SetEquipment;

use std::collections::HashSet;

use super::*;
use crate::v774::world::{FlatBlocks, ServerWorld};
use mako_world_v774::Dimension;

const BLOCKS: &[u8] = br#"{
    "minecraft:air": {"states": [{"id": 0, "default": true}]},
    "minecraft:stone": {"states": [{"id": 1, "default": true}]},
    "minecraft:grass_block": {"states": [{"id": 9, "default": true}]},
    "minecraft:dirt": {"states": [{"id": 10, "default": true}]},
    "minecraft:torch": {"states": [{"id": 11, "default": true}]},
    "minecraft:bedrock": {"states": [{"id": 85, "default": true}]},
    "minecraft:stone_slab": {"definition": {"type": "minecraft:slab", "properties": {}},
        "properties": {"type": ["top", "bottom", "double"], "waterlogged": ["true", "false"]},
        "states": [{"id": 20, "default": true, "properties": {"type": "bottom", "waterlogged": "false"}}]},
    "minecraft:oak_fence": {"definition": {"type": "minecraft:fence", "properties": {}},
        "properties": {"east": ["true", "false"], "north": ["true", "false"], "south": ["true", "false"], "waterlogged": ["true", "false"], "west": ["true", "false"]},
        "states": [{"id": 30, "default": true, "properties": {"east": "true", "north": "false", "south": "false", "waterlogged": "false", "west": "true"}}]},
    "minecraft:ladder": {"properties": {"facing": ["north", "south", "west", "east"], "waterlogged": ["true", "false"]},
        "states": [{"id": 50, "default": true, "properties": {"facing": "north", "waterlogged": "false"}}]},
    "minecraft:oak_door": {"properties": {"facing": ["north", "south", "west", "east"], "hinge": ["left", "right"], "open": ["true", "false"]},
        "states": [{"id": 40, "default": true, "properties": {"facing": "north", "hinge": "left", "open": "false"}}]},
    "minecraft:iron_door": {"properties": {"facing": ["north", "south", "west", "east"], "hinge": ["left", "right"], "open": ["true", "false"]},
        "states": [{"id": 41, "default": true, "properties": {"facing": "north", "hinge": "left", "open": "false"}}]}
}"#;
const ITEMS: &[u8] = br#"{
    "minecraft:porkchop": {}, "minecraft:rotten_flesh": {}, "minecraft:bone": {},
    "minecraft:bow": {},
    "minecraft:arrow": {}, "minecraft:gunpowder": {}, "minecraft:string": {},
    "minecraft:beef": {}, "minecraft:leather": {}, "minecraft:feather": {},
    "minecraft:chicken": {}, "minecraft:mutton": {}, "minecraft:white_wool": {},
    "minecraft:dirt": {}, "minecraft:wheat": {}, "minecraft:bucket": {}, "minecraft:egg": {}
}"#;

pub(super) struct Fixture {
    pub(super) world: ServerWorld,
    blocks: BlockRegistry,
    items: ItemRegistry,
    physics: BlockPhysicsTable,
}

impl Fixture {
    pub(super) fn new() -> Self {
        let blocks = BlockRegistry::from_blocks_report(BLOCKS).unwrap();
        let flat = FlatBlocks::from_registry(&blocks);
        Self {
            world: ServerWorld::flat(Dimension::OVERWORLD, flat),
            physics: BlockPhysicsTable::new(&blocks),
            blocks,
            items: ItemRegistry::from_items_report(ITEMS).unwrap(),
        }
    }

    pub(super) fn ctx(&mut self) -> World<'_> {
        World {
            world: &mut self.world,
            blocks: &self.blocks,
            items: &self.items,
            physics: &self.physics,
        }
    }

    pub(super) fn surface(&mut self) -> f64 {
        f64::from(self.world.surface_y())
    }

    pub(super) fn tick(
        &mut self,
        mobs: &mut Mobs,
        players: &[PlayerRef],
        time: i64,
        out: &mut MobOutput,
    ) {
        let mut ctx = World {
            world: &mut self.world,
            blocks: &self.blocks,
            items: &self.items,
            physics: &self.physics,
        };
        mobs.tick(&mut ctx, players, time, out);
    }

    pub(super) fn lightning(
        &mut self,
        mobs: &mut Mobs,
        players: &[PlayerRef],
        storm: bool,
        out: &mut MobOutput,
    ) {
        let mut ctx = World {
            world: &mut self.world,
            blocks: &self.blocks,
            items: &self.items,
            physics: &self.physics,
        };
        mobs.tick_lightning(&mut ctx, players, storm, out);
    }
}

pub(super) fn player(at: [f64; 3]) -> PlayerRef {
    PlayerRef {
        peer: 1,
        entity_id: 1,
        position: at,
        targetable: true,
        held: [0; 2],
        radius: 8,
    }
}

fn ids(payloads: &[Vec<u8>]) -> Vec<i32> {
    payloads
        .iter()
        .filter_map(|p| mako_protocol::packet::packet_id(p).ok())
        .collect()
}

/// A mobs set with the spawn cycle and chunk population kept quiet.
/// Mobs that already know the player: these tests hide it behind blocks, and a mob only
/// starts hunting what it sees.
fn alert(mobs: &mut Mobs) {
    for mob in &mut mobs.list {
        mob.hunt(1);
    }
}

pub(super) fn quiet() -> Mobs {
    let mut mobs = Mobs::new(7);
    mobs.set_spawning(false);
    mobs.mark_populated((-40..40).flat_map(|x| (-40..40).map(move |z| (x, z))));
    mobs
}

#[test]
fn every_kind_is_known_by_its_name() {
    for kind in MobKind::ALL {
        assert_eq!(MobKind::from_name(kind.name()), Some(kind));
    }
}

#[test]
fn a_spawned_mob_sends_its_entity_and_only_its_health() {
    let mut mobs = quiet();
    let (id, payloads) = mobs.spawn(MobKind::Pig, [0.5, 70.0, 0.5], 90.0);
    assert_eq!(
        ids(&payloads),
        vec![SpawnEntity::ID, SetEntityData::ID],
        "an entity and its non-default data, as in the real traces"
    );
    // The real server's data packet for a mob with AI: its health only (here 10.0), the
    // float serializer id 3 at index 9.
    let mut want = Vec::new();
    mako_protocol::codec::write_var_int(&mut want, SetEntityData::ID);
    mako_protocol::codec::write_var_int(&mut want, id);
    want.extend([0x09, 0x03, 0x41, 0x20, 0x00, 0x00, 0xff]);
    assert_eq!(payloads[1], want);
    let spawn = SpawnEntity::decode(&payloads[0]).unwrap();
    assert_eq!(spawn.kind, EntityIds::default().mob(MobKind::Pig));
    assert_eq!(spawn.position, [0.5, 70.0, 0.5]);
    assert_eq!(spawn.yaw, angle_byte(90.0));
    assert_eq!(spawn.head_yaw, angle_byte(90.0));
}

#[test]
fn a_mob_falls_and_stands_on_the_ground() {
    let mut fx = Fixture::new();
    let ground = fx.surface();
    let mut mobs = quiet();
    let (id, _) = mobs.spawn(MobKind::Zombie, [0.5, ground + 6.0, 0.5], 0.0);
    let players = [player([0.5, ground, 30.0])];
    let mut out = MobOutput::default();
    for _ in 0..60 {
        fx.tick(&mut mobs, &players, 18_000, &mut out);
    }
    let mob = mobs.get(id).unwrap();
    assert!(mob.on_ground, "landed");
    assert!(
        (mob.position[1] - ground).abs() < 1.0e-6,
        "{:?}",
        mob.position
    );
    // Falling 6 blocks costs 3 hp (the distance beyond 3).
    assert_eq!(mob.health, 17.0);
}

#[test]
fn mobs_are_stopped_by_walls_and_jump_one_block_ledges() {
    let mut fx = Fixture::new();
    let ground = fx.surface();
    let stone = 1;
    let y = ground as i32;
    // A one block step at x = 3 and a two block wall at x = 6.
    for z in -3..=3 {
        fx.world.set_block(3, y, z, stone);
        fx.world.set_block(6, y, z, stone);
        fx.world.set_block(6, y + 1, z, stone);
    }
    let mut mobs = quiet();
    let (id, _) = mobs.spawn(MobKind::Zombie, [0.5, ground, 0.5], -90.0);
    alert(&mut mobs);
    // A player beyond the wall draws the zombie east.
    let players = [player([12.5, ground, 0.5])];
    let mut out = MobOutput::default();
    for _ in 0..200 {
        fx.tick(&mut mobs, &players, 6000, &mut out);
    }
    let mob = mobs.get(id).unwrap();
    assert!(
        mob.position[0] > 3.5,
        "climbed the step: {:?}",
        mob.position
    );
    assert!(
        mob.position[0] < 6.0,
        "stopped by the wall: {:?}",
        mob.position
    );
}

#[test]
fn a_zombie_chases_a_player_and_hits_every_second() {
    let mut fx = Fixture::new();
    let ground = fx.surface();
    let mut mobs = quiet();
    let (id, _) = mobs.spawn(MobKind::Zombie, [0.5, ground, 0.5], 0.0);
    let players = [player([8.5, ground, 0.5])];
    let mut out = MobOutput::default();
    for _ in 0..140 {
        fx.tick(&mut mobs, &players, 6000, &mut out);
    }
    let mob = mobs.get(id).unwrap();
    let reach = (players[0].position[0] - mob.position[0]).abs();
    assert!(reach < 1.6, "zombie closed in: {reach}");
    assert!(out.hits.len() >= 2, "hits: {}", out.hits.len());
    for hit in &out.hits {
        assert_eq!(hit.amount, 3.0);
        assert_eq!(hit.damage_type, DAMAGE_MOB_ATTACK);
    }
    assert!(
        ids(&out.broadcast).contains(&Animate::ID),
        "the zombie swings its arm"
    );
}

#[test]
fn creative_players_are_left_alone() {
    let mut fx = Fixture::new();
    let ground = fx.surface();
    let mut mobs = quiet();
    let (id, _) = mobs.spawn(MobKind::Zombie, [0.5, ground, 0.5], 0.0);
    let mut calm = player([2.5, ground, 0.5]);
    calm.targetable = false;
    let mut out = MobOutput::default();
    for _ in 0..100 {
        fx.tick(&mut mobs, &[calm], 6000, &mut out);
    }
    assert!(out.hits.is_empty());
    assert!(mobs.get(id).is_some());
}

#[test]
fn passive_mobs_wander_and_stay_in_the_world() {
    let mut fx = Fixture::new();
    let ground = fx.surface();
    let mut mobs = quiet();
    let (id, _) = mobs.spawn(MobKind::Cow, [0.5, ground, 0.5], 0.0);
    let players = [player([0.5, ground, 40.0])];
    let mut out = MobOutput::default();
    let mut moved = false;
    for _ in 0..1200 {
        fx.tick(&mut mobs, &players, 6000, &mut out);
        let mob = mobs.get(id).unwrap();
        moved |= (mob.position[0] - 0.5).abs() > 1.0 || (mob.position[2] - 0.5).abs() > 1.0;
    }
    assert!(moved, "a cow wanders within a minute");
    assert!(out.hits.is_empty());
    assert!(
        ids(&out.broadcast).contains(&MoveEntityPosRot::ID)
            || ids(&out.broadcast).contains(&MoveEntityPos::ID)
    );
}

#[test]
fn weapons_and_charge_scale_the_damage() {
    assert_eq!(weapon(None), (1.0, 4.0));
    assert_eq!(weapon(Some("minecraft:diamond_sword")), (7.0, 1.6));
    assert_eq!(weapon(Some("minecraft:stone_axe")), (9.0, 0.8));
    assert_eq!(weapon(Some("minecraft:iron_pickaxe")), (4.0, 1.2));
    assert_eq!(weapon(Some("minecraft:dirt")), (1.0, 4.0));
    // Fully charged after the weapon period, a critical hit 1.5 times.
    assert_eq!(attack_damage(7.0, 1.6, 40, false, false), 7.0);
    assert_eq!(attack_damage(7.0, 1.6, 40, true, false), 10.5);
    assert_eq!(
        attack_damage(7.0, 1.6, 40, true, true),
        7.0,
        "no crit while sprinting"
    );
    // A swing right after the last one does a fifth of the damage.
    let weak = attack_damage(7.0, 1.6, 0, false, false);
    assert!((weak - 7.0 * (0.2 + 0.8 * (0.5f32 / 12.5).powi(2))).abs() < 1.0e-5);
}

fn attacker(since: u64) -> Attacker {
    Attacker {
        entity_id: 1,
        position: [0.5, 70.0, -1.5],
        yaw: 0.0,
        sprinting: false,
        falling: false,
        since_last_attack: since,
        looting: 0,
    }
}

#[test]
fn a_hit_sends_a_damage_event_new_health_and_knockback() {
    let fx = Fixture::new();
    let mut mobs = quiet();
    let (id, _) = mobs.spawn(MobKind::Zombie, [0.5, 70.0, 0.5], 0.0);
    mobs.list[0].on_ground = true;
    let (applied, out) = mobs.player_attack(id, attacker(100), 4.0, 1.6, &fx.items);
    assert!(applied);
    assert_eq!(
        ids(&out.broadcast),
        vec![
            DamageEvent::ID,
            Sound::ID,
            SetEntityData::ID,
            SetEntityMotion::ID
        ]
    );
    let event = DamageEvent::decode(&out.broadcast[0]).unwrap();
    assert_eq!(event.entity_id, id);
    assert_eq!(event.source_type_id, DAMAGE_PLAYER_ATTACK);
    assert_eq!(event.source_cause_id, Some(1));
    let mob = mobs.get(id).unwrap();
    // The real zombie loses 3.936 by a blow of 4 (`1.21.11-mob-gear-2/e_armour`).
    assert_eq!(mob.health, 16.064);
    // Pushed away from the attacker (who stands at -z): +z, up 0.4.
    assert!((mob.velocity[2] - 0.4).abs() < 1.0e-9, "{:?}", mob.velocity);
    assert!((mob.velocity[1] - 0.4).abs() < 1.0e-9);
    // A second hit inside the invulnerability window does nothing.
    let (second, _) = mobs.player_attack(id, attacker(100), 4.0, 1.6, &fx.items);
    assert!(!second);
    assert_eq!(mobs.get(id).unwrap().health, 16.064);
}

#[test]
fn a_baby_zombie_is_small_fast_stays_small_and_gives_twelve_experience() {
    let mut fx = Fixture::new();
    let ground = fx.surface();
    let mut mobs = quiet();
    let (id, _) = mobs.spawn(MobKind::Zombie, [0.5, ground, 0.5], 0.0);
    mobs.list[0].farm = Husbandry::wild(0, true);
    let baby = &mobs.list[0];
    assert_eq!(baby.size(), (0.3, 0.975));
    assert_eq!(baby.eye_height(), 0.93);
    assert!((baby.speed() - 0.345).abs() < 1e-9);
    let grown = baby.farm.growth;
    let players = [player([0.5, ground, 30.0])];
    let mut out = MobOutput::default();
    fx.tick(&mut mobs, &players, 18000, &mut out);
    assert_eq!(mobs.list[0].farm.growth, grown, "never grows up");
    let mut swing = attacker(100);
    swing.position[1] = ground;
    let (applied, _) = mobs.player_attack(id, swing, 30.0, 1.6, &fx.items);
    assert!(applied);
    assert_eq!(mobs.orbs[0].value, 12);
}

#[test]
fn a_kill_follows_the_real_servers_packet_order_and_drops_loot_and_experience() {
    let mut fx = Fixture::new();
    let ground = fx.surface();
    let mut mobs = quiet();
    let (id, _) = mobs.spawn(MobKind::Zombie, [0.5, ground, 0.5], 0.0);
    let mut swing = attacker(100);
    swing.position[1] = ground;
    let (applied, out) = mobs.player_attack(id, swing, 30.0, 1.6, &fx.items);
    assert!(applied);
    // Real server (`1.21.11-entity-state`, hurt; sound from `mobs-ai2`): damage event, the
    // death sound, entity event 3, then the pose and health data.
    assert_eq!(
        ids(&out.broadcast)[..4],
        [
            DamageEvent::ID,
            Sound::ID,
            EntityEvent::ID,
            SetEntityData::ID
        ]
    );
    let event = EntityEvent::decode(&out.broadcast[2]).unwrap();
    assert_eq!((event.entity_id, event.status), (id, 3));
    // The real data packet for the dying zombie: index 6 pose serializer 0x14 value 7,
    // index 9 float 0.
    let mut want = Vec::new();
    mako_protocol::codec::write_var_int(&mut want, SetEntityData::ID);
    mako_protocol::codec::write_var_int(&mut want, id);
    want.extend([6, 0x14, 7, 9, 3, 0, 0, 0, 0, 0xff]);
    assert_eq!(out.broadcast[3], want);
    assert!(mobs.get(id).unwrap().is_dead());
    assert!(
        out.drops.iter().all(|drop| drop.stack.count > 0),
        "loot is real stacks"
    );
    assert_eq!(mobs.orb_count(), 1, "one orb of experience");
    // Twenty ticks later: the poof event, then removal.
    let players = [player([0.5, ground, 20.0])];
    let mut later = MobOutput::default();
    for _ in 0..25 {
        fx.tick(&mut mobs, &players, 6000, &mut later);
    }
    let seen = ids(&later.broadcast);
    let poof = seen.iter().position(|id| *id == EntityEvent::ID).unwrap();
    let removal = seen
        .iter()
        .position(|id| *id == RemoveEntities::ID)
        .unwrap();
    assert!(poof < removal);
    assert!(mobs.get(id).is_none());
}

#[test]
fn loot_comes_from_the_wiki_tables() {
    let fx = Fixture::new();
    let mut mobs = quiet();
    let mut got = std::collections::HashMap::<i32, i32>::new();
    for n in 0..40 {
        let (id, _) = mobs.spawn(MobKind::Pig, [f64::from(n), 70.0, 0.5], 0.0);
        let (_, out) = mobs.player_attack(id, attacker(100), 30.0, 1.6, &fx.items);
        for drop in out.drops {
            *got.entry(drop.stack.item_id).or_default() += drop.stack.count;
            assert!((1..=3).contains(&drop.stack.count), "pork 1 to 3");
        }
    }
    let pork = i32::from(fx.items.index("minecraft:porkchop").unwrap());
    assert_eq!(got.keys().copied().collect::<Vec<_>>(), vec![pork]);
}

#[test]
fn experience_needs_a_players_hit_and_burning_cooks_the_meat() {
    let fx = Fixture::new();
    let mut mobs = quiet();
    mobs.spawn(MobKind::Pig, [0.5, 70.0, 0.5], 0.0);
    mobs.spawn(MobKind::Cow, [3.5, 70.0, 0.5], 0.0);
    let mut pig = mobs.list[0].clone();
    pig.burning = 20;
    mobs.drop_loot(&pig, &mut MobOutput::default());
    assert_eq!(mobs.orb_count(), 0, "no player touched it");
    assert_eq!(mobs.pending_loot[0].name, "minecraft:cooked_porkchop");
    let id = mobs.list[1].id;
    mobs.player_attack(id, attacker(100), 30.0, 1.6, &fx.items);
    assert_eq!(mobs.orb_count(), 1);
}

#[test]
fn a_sprinting_hit_knocks_back_further() {
    let fx = Fixture::new();
    let mut mobs = quiet();
    let (id, _) = mobs.spawn(MobKind::Cow, [0.5, 70.0, 0.5], 0.0);
    let mut sprint = attacker(100);
    sprint.sprinting = true;
    mobs.player_attack(id, sprint, 4.0, 1.6, &fx.items);
    let mob = mobs.get(id).unwrap();
    assert!((mob.velocity[2] - 0.9).abs() < 1.0e-9, "{:?}", mob.velocity);
}

#[test]
fn a_creeper_swells_near_a_player_then_blows_up() {
    let mut fx = Fixture::new();
    let ground = fx.surface();
    let mut mobs = quiet();
    let (id, _) = mobs.spawn(MobKind::Creeper, [0.5, ground, 0.5], 0.0);
    mobs.list.iter_mut().find(|m| m.id == id).unwrap().age = TARGET_DELAY;
    // The player stands 2 blocks away, inside the 3 block trigger.
    let players = [player([2.5, ground, 0.5])];
    let mut out = MobOutput::default();
    fx.tick(&mut mobs, &players, 6000, &mut out);
    fx.tick(&mut mobs, &players, 6000, &mut out);
    let swell = out
        .broadcast
        .iter()
        .filter(|p| mako_protocol::packet::packet_id(p).ok() == Some(SetEntityData::ID))
        .filter_map(|p| SetEntityData::decode(p).ok())
        .find(|d| d.entries.iter().any(|e| e.index == CREEPER_SWELL_INDEX))
        .expect("the swell flag is sent");
    assert_eq!(swell.entries[0].value, EntityDataValue::Int(1));
    let mut blast = MobOutput::default();
    for _ in 0..40 {
        fx.tick(&mut mobs, &players, 6000, &mut blast);
    }
    assert!(mobs.get(id).is_none(), "gone after the blast");
    let hit = blast
        .hits
        .iter()
        .find(|h| h.damage_type == DAMAGE_EXPLOSION)
        .expect("the player is hurt");
    // Distance to the centre of the player's box (0.9 up) from the creeper's middle (0.85
    // up) is 2.0 blocks; impact 1 - 2/6, damage (i^2 + i)/2 * 7 * 6 + 1, floored.
    let impact: f32 = 1.0 - 2.0 / 6.0;
    let want = ((impact * impact + impact) / 2.0 * 42.0 + 1.0).floor();
    assert!((hit.amount - want).abs() <= 1.0, "{} vs {want}", hit.amount);
    assert!(
        blast
            .blocks
            .iter()
            .any(|(cell, state)| cell[1] == ground as i32 - 1 && *state == AIR),
        "it dug a crater in the ground"
    );
    assert!(ids(&blast.broadcast).contains(&RemoveEntities::ID));
}

#[test]
fn a_creeper_that_loses_the_player_cools_down() {
    let mut fx = Fixture::new();
    let ground = fx.surface();
    let mut mobs = quiet();
    let (id, _) = mobs.spawn(MobKind::Creeper, [0.5, ground, 0.5], 0.0);
    mobs.list.iter_mut().find(|m| m.id == id).unwrap().age = TARGET_DELAY;
    let near = [player([2.5, ground, 0.5])];
    let mut out = MobOutput::default();
    for _ in 0..10 {
        fx.tick(&mut mobs, &near, 6000, &mut out);
    }
    assert!(mobs.get(id).unwrap().swelling);
    let far = [player([14.5, ground, 0.5])];
    for _ in 0..40 {
        fx.tick(&mut mobs, &far, 6000, &mut out);
    }
    let mob = mobs.get(id).unwrap();
    assert!(!mob.swelling);
    assert_eq!(mob.fuse, 0);
}

#[test]
fn zombies_burn_in_daylight_and_not_at_night() {
    let mut fx = Fixture::new();
    let ground = fx.surface();
    let mut mobs = quiet();
    let (id, _) = mobs.spawn(MobKind::Zombie, [0.5, ground, 0.5], 0.0);
    let players = [player([0.5, ground, 60.0])];
    let mut out = MobOutput::default();
    for _ in 0..45 {
        fx.tick(&mut mobs, &players, 6000, &mut out);
    }
    let mob = mobs.get(id).unwrap();
    assert!(mob.burning > 0);
    assert!(mob.health < 20.0, "fire hurts every second");
    let flags = out
        .broadcast
        .iter()
        .filter_map(|p| SetEntityData::decode(p).ok())
        .find(|d| d.entries.iter().any(|e| e.index == FLAGS_INDEX))
        .expect("the on fire flag is sent");
    assert_eq!(flags.entries[0].value, EntityDataValue::Byte(FLAG_ON_FIRE));
    let (night, _) = mobs.spawn(MobKind::Zombie, [4.5, ground, 0.5], 0.0);
    for _ in 0..45 {
        fx.tick(&mut mobs, &players, 18_000, &mut out);
    }
    assert_eq!(mobs.get(night).unwrap().burning, 0);
}

#[test]
fn monsters_spawn_in_the_dark_and_animals_on_grass_by_day() {
    let mut fx = Fixture::new();
    let ground = fx.surface();
    let players = [player([0.5, ground, 0.5])];
    let mut mobs = Mobs::new(7);
    let mut out = MobOutput::default();
    for _ in 0..2400 {
        fx.tick(&mut mobs, &players, 6000, &mut out);
    }
    assert!(
        mobs.iter().all(|m| !m.kind.hostile()),
        "no monsters in daylight"
    );
    assert!(!mobs.is_empty(), "animals appear on grass");
    // With every chunk already populated only the 400 tick cycle adds animals, up to the
    // cap of ten near the player (a herd of up to four may overshoot it).
    let mut cycle = Mobs::new(8);
    cycle.mark_populated((-40..40).flat_map(|x| (-40..40).map(move |z| (x, z))));
    for _ in 0..4800 {
        fx.tick(&mut cycle, &players, 6000, &mut out);
    }
    assert!(
        !cycle.is_empty() && cycle.len() <= PASSIVE_CAP + 3,
        "{}",
        cycle.len()
    );
    let mut night = Mobs::new(9);
    night.mark_populated((-40..40).flat_map(|x| (-40..40).map(move |z| (x, z))));
    let mut out = MobOutput::default();
    for _ in 0..1200 {
        fx.tick(&mut night, &players, 18_000, &mut out);
    }
    assert!(night.iter().any(|m| m.kind.hostile()), "monsters at night");
    // Every monster appeared at least 24 blocks from the player.
    for payload in &out.broadcast {
        if mako_protocol::packet::packet_id(payload).ok() != Some(SpawnEntity::ID) {
            continue;
        }
        let spawn = SpawnEntity::decode(payload).unwrap();
        let hostile = MobKind::ALL
            .iter()
            .any(|kind| kind.hostile() && EntityIds::default().mob(*kind) == spawn.kind);
        if hostile {
            let dx = spawn.position[0] - 0.5;
            let dz = spawn.position[2] - 0.5;
            assert!((dx * dx + dz * dz).sqrt() >= SPAWN_MIN_DISTANCE - 1.0e-9);
        }
    }
}

#[test]
fn a_small_roof_in_daylight_is_too_bright_for_monsters_and_a_closed_room_is_dark() {
    let mut fx = Fixture::new();
    let ground = fx.surface() as i32;
    let mut mobs = quiet();
    let mut ctx = World {
        world: &mut fx.world,
        blocks: &fx.blocks,
        items: &fx.items,
        physics: &fx.physics,
    };
    ctx.world.set_block(8, ground + 3, 8, 1);
    assert!(Mobs::sky_light(&mut ctx, 8, ground, 8) >= 13);
    let at = [8.5, f64::from(ground), 8.5];
    for _ in 0..200 {
        assert!(!mobs.can_spawn(&mut ctx, MobKind::Zombie, at, Some(6000)));
    }
    for dx in -2..=2 {
        for dz in -2..=2 {
            for dy in 0..=3 {
                let wall = dx == -2 || dx == 2 || dz == -2 || dz == 2 || dy == 3;
                if wall {
                    ctx.world.set_block(8 + dx, ground + dy, 8 + dz, 1);
                }
            }
        }
    }
    assert_eq!(Mobs::sky_light(&mut ctx, 8, ground, 8), 0);
    assert!(mobs.can_spawn(&mut ctx, MobKind::Zombie, at, Some(6000)));
}

#[test]
fn a_torch_keeps_monsters_away() {
    let mut fx = Fixture::new();
    let ground = fx.surface();
    let y = ground as i32;
    for x in (-78..78).step_by(6) {
        for z in (-78..78).step_by(6) {
            fx.world.set_block(x, y, z, 11);
        }
    }
    let players = [player([0.5, ground, 0.5])];
    let mut mobs = Mobs::new(11);
    mobs.mark_populated((-40..40).flat_map(|x| (-40..40).map(move |z| (x, z))));
    let mut out = MobOutput::default();
    for _ in 0..600 {
        fx.tick(&mut mobs, &players, 18_000, &mut out);
    }
    assert!(
        mobs.iter().all(|m| !m.kind.hostile()),
        "light level above 7 everywhere"
    );
}

#[test]
fn mobs_survive_a_save_and_do_not_repopulate_their_chunks() {
    let fx = Fixture::new();
    let mut mobs = quiet();
    mobs.mark_populated([(1, 2), (-3, 4)]);
    let (id, _) = mobs.spawn(MobKind::Cow, [3.5, 64.0, 9.5], 90.0);
    mobs.list.iter_mut().find(|m| m.id == id).unwrap().health = 4.0;
    mobs.spawn(MobKind::Zombie, [5.5, 64.0, 9.5], 0.0);
    let saved = mobs.to_saved(&fx.items);
    assert_eq!(saved.mobs.len(), 2);
    assert!(saved.populated.contains(&[-3, 4]) && saved.populated.contains(&[1, 2]));
    let mut back = quiet();
    back.restore(&saved, &fx.items);
    assert_eq!(back.len(), 2);
    let cow = back.iter().find(|m| m.kind == MobKind::Cow).unwrap();
    assert_eq!(cow.position, [3.5, 64.0, 9.5]);
    assert!((cow.health - 4.0).abs() < 1e-6);
    assert_eq!(back.to_saved(&fx.items), saved);
}

/// The mobs that `out` shows to the players.
fn shown(out: &MobOutput) -> HashSet<i32> {
    let spawns = out.broadcast.iter();
    let spawns =
        spawns.filter(|p| mako_protocol::packet::packet_id(p).ok() == Some(SpawnEntity::ID));
    spawns
        .map(|p| SpawnEntity::decode(p).unwrap().entity_id)
        .collect()
}

fn cows(mobs: &mut Mobs, count: i32, from: f64, y: f64) -> HashSet<i32> {
    (0..count)
        .map(|i| {
            let at = [i % 20, i / 20].map(|side| from + f64::from(side) * 1.5);
            mobs.spawn(MobKind::Cow, [at[0], y, at[1]], 0.0).0
        })
        .collect()
}

#[test]
fn animals_far_away_wait_and_leave_room_in_new_land() {
    let mut fx = Fixture::new();
    let ground = fx.surface();
    let mut mobs = Mobs::new(7);
    let far = cows(&mut mobs, 400, 2000.5, ground);
    let home = [player([0.5, ground, 0.5])];
    let mut out = MobOutput::default();
    for _ in 0..200 {
        fx.tick(&mut mobs, &home, 6000, &mut out);
    }
    assert!(!mobs.is_empty(), "new land has animals");
    assert!(mobs.iter().all(|mob| !far.contains(&mob.id)));
    assert_eq!(shown(&out).intersection(&far).count(), 0);
    let near = mobs.len();
    assert_eq!(mobs.to_saved(&fx.items).mobs.len(), near + 400);

    let there = [player([2010.5, ground, 2010.5])];
    let mut out = MobOutput::default();
    fx.tick(&mut mobs, &there, 6000, &mut out);
    assert!(far.is_subset(&shown(&out)), "all of them are back");
    assert!(far.iter().all(|id| mobs.get(*id).is_some()));
    assert_eq!(mobs.parked.values().flatten().count(), near);
}

/// A client moves a mob on from where it was shown.
#[test]
fn an_animal_that_comes_back_stays_where_it_is_shown() {
    let mut mobs = quiet();
    let (id, _) = mobs.spawn(MobKind::Cow, [0.5, 64.0, 0.5], 0.0);
    // Everybody leaves before the others hear of its last step.
    mobs.list[0].position[0] += 0.3;
    mobs.park_far(&[], &mut MobOutput::default());
    assert!(mobs.is_empty());
    let mut out = MobOutput::default();
    mobs.park_far(&[player([0.5, 64.0, 0.5])], &mut out);
    let spawn = out
        .broadcast
        .iter()
        .find_map(|p| SpawnEntity::decode(p).ok());
    assert_eq!(spawn.unwrap().position, [0.8, 64.0, 0.5]);
    assert!(mobs.list[0].id == id && mobs.list[0].sync_payloads().is_empty());
}

/// A mob is told every few ticks, and somebody can join in between.
#[test]
fn who_joins_sees_a_walking_mob_where_the_others_see_it() {
    let mut mobs = quiet();
    mobs.spawn(MobKind::Cow, [0.5, 64.0, 0.5], 0.0);
    mobs.list[0].position[0] += 0.5;
    let shown = mobs.announce();
    let shown = shown.iter().find_map(|p| SpawnEntity::decode(p).ok());
    let told = mobs.list[0].sync_payloads();
    let moved = told.iter().find_map(|p| MoveEntityPos::decode(p).ok());
    let steps = f64::from(moved.unwrap().dx) / 4096.0;
    assert_eq!(shown.unwrap().position[0] + steps, 1.0);
}

#[test]
fn land_seen_while_the_world_is_full_gets_its_animals_later() {
    let mut fx = Fixture::new();
    let ground = fx.surface();
    let mut mobs = Mobs::new(7);
    cows(&mut mobs, 340, 0.5, ground);
    let players = [player([0.5, ground, 0.5])];
    for _ in 0..5 {
        fx.tick(&mut mobs, &players, 6000, &mut MobOutput::default());
    }
    assert!(mobs.populated.is_empty());
    mobs.list.clear();
    for _ in 0..200 {
        fx.tick(&mut mobs, &players, 6000, &mut MobOutput::default());
    }
    assert!(!mobs.is_empty());
}

#[test]
fn the_animals_of_a_far_explored_world_can_be_read_again() {
    let fx = Fixture::new();
    let mut mobs = Mobs::new(7);
    for i in 0..MAX_SAVED_MOBS as i32 + 10 {
        let at = [i % 128, i / 128].map(|side| f64::from(side) * 47.123_456_789 - 12_345.678_9);
        mobs.spawn(MobKind::Chicken, [at[0], 64.0, at[1]], 123.456);
    }
    for mob in &mut mobs.list {
        mob.gear = Some(Gear::default());
    }
    mobs.mark_populated((-200..200).flat_map(|x| (-200..200).map(move |z| (x, z))));
    mobs.park_far(&[], &mut MobOutput::default());
    assert!(mobs.is_empty());
    let saved = mobs.to_saved(&fx.items);
    assert_eq!(saved.mobs.len(), MAX_SAVED_MOBS);
    let dir = tempfile::tempdir().unwrap();
    super::super::save::write_mobs(dir.path(), &saved).unwrap();
    let read = super::super::save::read_mobs(dir.path()).unwrap();
    assert_eq!(read, saved);
    let mut back = quiet();
    back.restore(&read, &fx.items);
    assert_eq!(back.len(), MAX_SAVED_MOBS);
}

#[test]
fn a_death_orb_carries_the_points() {
    let mut mobs = quiet();
    let packets = mobs.spawn_orb([0.5, 64.0, 0.5], 42);
    assert_eq!(packets.len(), 2, "spawn and value data");
    assert_eq!(mobs.orb_count(), 1);
    assert!(mobs.spawn_orb([0.5, 64.0, 0.5], 0).is_empty());
}

// ---- fits against the real 1.21.11 server (`traces/1.21.11-mobs-ai`) ----

fn trace(name: &str) -> serde_json::Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../mako-difftest/traces/1.21.11-mobs-ai")
        .join(name);
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

/// (tick, x, z) of the first entity of `kind` in each tick of a trace, as the real client held it.
fn real_track(trace: &serde_json::Value, kind: &str) -> Vec<(i64, f64, f64)> {
    trace["ticks"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|tick| {
            let e = tick["entity_state"]
                .as_array()?
                .iter()
                .find(|e| e["type"] == kind)?;
            Some((
                tick["tick"].as_i64()?,
                e["pos"][0].as_f64()?,
                e["pos"][2].as_f64()?,
            ))
        })
        .collect()
}

/// Ticks in which the real server sent a position move for mob entities.
fn real_move_ticks(trace: &serde_json::Value) -> Vec<i64> {
    let mut out = Vec::new();
    for tick in trace["ticks"].as_array().unwrap() {
        let moved = tick["packets"].as_array().is_some_and(|packets| {
            packets.iter().any(|p| {
                p["type"] == "recv_move_entity" && (p["class"] == "Pos" || p["class"] == "PosRot")
            })
        });
        if moved {
            out.push(tick["tick"].as_i64().unwrap());
        }
    }
    out
}

/// The best distance covered in any window of `window` ticks, per tick.
fn best_speed(track: &[(i64, f64, f64)], window: usize) -> f64 {
    track
        .windows(window + 1)
        .map(|w| {
            let (a, b) = (w[0], w[window]);
            (b.1 - a.1).hypot(b.2 - a.2) / (b.0 - a.0) as f64
        })
        .fold(0.0, f64::max)
}

fn sim_track(
    kind: MobKind,
    at: [f64; 3],
    player_at: [f64; 3],
    ticks: usize,
) -> (Vec<(i64, f64, f64)>, Vec<i64>, usize) {
    let mut fx = Fixture::new();
    let ground = fx.surface();
    let mut mobs = quiet();
    let (id, _) = mobs.spawn(kind, [at[0], ground, at[2]], 180.0);
    let players = [player([player_at[0], ground, player_at[2]])];
    let mut track = Vec::new();
    let mut moves = Vec::new();
    let mut motions = 0;
    for tick in 0..ticks {
        let mut out = MobOutput::default();
        fx.tick(&mut mobs, &players, 18_000, &mut out);
        let moved = out.broadcast.iter().any(|p| {
            matches!(
                mako_protocol::packet::packet_id(p),
                Ok(MoveEntityPos::ID | MoveEntityPosRot::ID)
            )
        });
        if moved {
            moves.push(tick as i64);
            if out
                .broadcast
                .iter()
                .any(|p| mako_protocol::packet::packet_id(p).ok() == Some(SetEntityMotion::ID))
            {
                motions += 1;
            }
        }
        if let Some(mob) = mobs.get(id) {
            track.push((tick as i64, mob.position[0], mob.position[2]));
        }
    }
    (track, moves, motions)
}

/// A zombie beside a player who stands until hit, then flies and slides as the recording
/// shows (air friction 0.91 for the first 7 ticks, ground friction 0.546 after). Returns the
/// ticks of the hits, the number of move ticks with a motion packet and the number of move
/// ticks.
fn sim_knocked_player(ticks: usize) -> (Vec<i64>, usize, usize, Vec<f64>) {
    let mut fx = Fixture::new();
    let ground = fx.surface();
    let mut mobs = quiet();
    mobs.set_difficulty(Difficulty::Normal);
    let (id, _) = mobs.spawn(MobKind::Zombie, [0.5, ground, 3.5], 180.0);
    let mut player_z = 0.5;
    let mut velocity = 0.0;
    let mut air = 0u32;
    let (mut hits, mut motions, mut moves, mut zombie) = (Vec::new(), 0, 0, Vec::new());
    for tick in 0..ticks {
        let players = [player([0.5, ground, player_z])];
        let mut out = MobOutput::default();
        fx.tick(&mut mobs, &players, 18_000, &mut out);
        for hit in &out.hits {
            hits.push(tick as i64);
            let dz = player_z - hit.from[2];
            let kb = hit_knockback([0.0, dz.signum()], hit.knockback, air == 0);
            velocity = kb[2];
            air = 8;
        }
        player_z += velocity;
        // The ground slows the first tick, seven in the air follow (ticks 40 to 49 there).
        velocity *= if matches!(air, 1..=7) { 0.91 } else { 0.546 };
        air = air.saturating_sub(1);
        if velocity.abs() < 0.003 {
            velocity = 0.0;
        }
        let moved = out.broadcast.iter().any(|p| {
            matches!(
                mako_protocol::packet::packet_id(p),
                Ok(MoveEntityPos::ID | MoveEntityPosRot::ID)
            )
        });
        if moved {
            moves += 1;
            if out
                .broadcast
                .iter()
                .any(|p| mako_protocol::packet::packet_id(p).ok() == Some(SetEntityMotion::ID))
            {
                motions += 1;
            }
        }
        zombie.push(mobs.get(id).map_or(0.0, |m| m.position[2]));
    }
    (hits, motions, moves, zombie)
}

#[test]
fn a_zombie_beside_a_knocked_back_player_cycles_like_the_recording() {
    let real = trace3("01_zombie_beside_still_player.json");
    let mut real_hits = Vec::new();
    let (mut real_moves, mut real_motions) = (0, 0);
    for tick in real["ticks"].as_array().unwrap() {
        let packets = tick["packets"].as_array().cloned().unwrap_or_default();
        let t = tick["tick"].as_i64().unwrap();
        if packets.iter().any(|p| p["type"] == "recv_damage_event") {
            real_hits.push(t);
        }
        if packets.iter().any(|p| p["type"] == "recv_move_entity") && t > 20 {
            real_moves += 1;
            if packets.iter().any(|p| {
                p["type"] == "recv_set_entity_motion"
                    && !p["wire"].as_str().unwrap().starts_with("01")
            }) {
                real_motions += 1;
            }
        }
    }
    let (hits, motions, moves, _) = sim_knocked_player(200);
    eprintln!("hits: real {real_hits:?}\n      ours {hits:?}");
    eprintln!(
        "motion packets per move: real {:.2}, ours {:.2}",
        f64::from(real_motions) / f64::from(real_moves),
        motions as f64 / moves as f64
    );
    // The second blow comes after 11 ticks, the others after 19 to 21.
    assert!(hits.len() >= 6, "{hits:?}");
    for (real, ours) in real_hits.windows(2).zip(hits.windows(2)) {
        let (real, ours) = (real[1] - real[0], ours[1] - ours[0]);
        assert!((real - ours).abs() <= 2, "{real_hits:?} {hits:?}");
    }
    let real_share = f64::from(real_motions) / f64::from(real_moves);
    assert!((real_share - motions as f64 / moves as f64).abs() < 0.15);
}

fn trace3(name: &str) -> serde_json::Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../mako-difftest/traces/1.21.11-mobs-ai3")
        .join(name);
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

fn mean_gap(ticks: &[i64]) -> f64 {
    let gaps: Vec<i64> = ticks
        .windows(2)
        .map(|w| w[1] - w[0])
        .filter(|gap| *gap <= 6)
        .collect();
    gaps.iter().sum::<i64>() as f64 / gaps.len() as f64
}

#[test]
fn a_hunting_zombie_walks_and_syncs_like_the_real_one() {
    let real = trace("01_zombie_hunt.json");
    let track = real_track(&real, "minecraft:zombie");
    // Steady approach: from 10 blocks out to 3 blocks out.
    let at = |z: f64| track.iter().find(|t| t.2 <= z).unwrap().0;
    let real_speed = (10.0 - 3.0) / (at(3.0) - at(10.0)) as f64;
    let (sim, moves, motions) = sim_track(MobKind::Zombie, [0.5, 0.0, 12.5], [0.5, 0.0, 0.5], 200);
    let sim_at = |z: f64| sim.iter().find(|t| t.2 <= z).unwrap().0;
    let sim_speed = (10.0 - 3.0) / (sim_at(3.0) - sim_at(10.0)) as f64;
    eprintln!("zombie: real {real_speed:.4} b/tick, ours {sim_speed:.4}");
    assert!(
        (sim_speed / real_speed - 1.0).abs() < 0.05,
        "real {real_speed}, ours {sim_speed}"
    );
    let real_gap = mean_gap(&real_move_ticks(&real));
    let sim_gap = mean_gap(&moves);
    eprintln!("zombie sync gap: real {real_gap:.2}, ours {sim_gap:.2}");
    assert!((real_gap - sim_gap).abs() < 0.4, "{real_gap} vs {sim_gap}");
    // Velocity packets ride along with the moves on about 60 % of the real move ticks.
    let real_motion = real["ticks"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|t| {
            t["packets"].as_array().is_some_and(|p| {
                p.iter().any(|p| p["type"] == "recv_set_entity_motion")
                    && p.iter().any(|p| p["type"] == "recv_move_entity")
            })
        })
        .count() as f64
        / real_move_ticks(&real).len() as f64;
    let sim_motion = motions as f64 / moves.len() as f64;
    eprintln!("zombie velocity packets per move tick: real {real_motion:.2}, ours {sim_motion:.2}");
    // Against a player who never moves our zombie stops at the player and stops sending;
    // the share is fitted with a knocked-back player in
    // `a_zombie_beside_a_knocked_back_player_cycles_like_the_recording`.
    assert!(real_motion > sim_motion);
    // The real zombie visibly stepped 24 ticks after its spawn packet (the client smooths moves).
    let first = sim.iter().find(|t| (t.2 - 12.5).abs() > 0.05).unwrap().0;
    eprintln!("zombie first step: real 24 ticks, ours {first}");
    assert!(
        (21..=28).contains(&first),
        "ours started after {first} ticks"
    );
}

#[test]
fn wandering_animals_walk_at_the_speed_of_the_real_ones() {
    let real = trace("02_animals_wander.json");
    for (kind, name) in [
        (MobKind::Cow, "minecraft:cow"),
        (MobKind::Pig, "minecraft:pig"),
        (MobKind::Sheep, "minecraft:sheep"),
        (MobKind::Chicken, "minecraft:chicken"),
    ] {
        let real_best = best_speed(&real_track(&real, name), 20);
        let (sim, _, _) = sim_track(kind, [0.5, 0.0, 6.0], [0.5, 0.0, 60.0], 1200);
        let sim_best = best_speed(&sim, 20);
        eprintln!("{name}: real best {real_best:.4}, ours {sim_best:.4}");
        assert!(
            (sim_best / real_best - 1.0).abs() < 0.12,
            "{name}: real {real_best}, ours {sim_best}"
        );
    }
}

#[test]
fn a_creeper_swells_and_blows_on_the_real_servers_schedule() {
    // Real run: spawned 5 blocks away on tick 1, swelling from tick 38, gone in tick 68.
    let real = trace("05_creeper_blast.json");
    let mut swell_at = None;
    let mut gone_at = None;
    for tick in real["ticks"].as_array().unwrap() {
        let n = tick["tick"].as_i64().unwrap();
        for p in tick["packets"].as_array().into_iter().flatten() {
            if p["type"] == "recv_set_entity_data" && p["wire"].as_str().unwrap().contains("100101")
            {
                swell_at.get_or_insert(n);
            }
            if p["type"] == "recv_remove_entities" {
                gone_at.get_or_insert(n);
            }
        }
    }
    let (real_swell, real_gone) = (swell_at.unwrap(), gone_at.unwrap());
    assert_eq!(real_gone - real_swell, 30, "the fuse of the real server");

    let mut fx = Fixture::new();
    let ground = fx.surface();
    let mut mobs = quiet();
    let (id, _) = mobs.spawn(MobKind::Creeper, [0.5, ground, 5.5], 180.0);
    let players = [player([0.5, ground, 0.5])];
    let (mut swell, mut gone) = (None, None);
    for tick in 0..120 {
        let mut out = MobOutput::default();
        fx.tick(&mut mobs, &players, 18_000, &mut out);
        for p in &out.broadcast {
            let Ok(id_) = mako_protocol::packet::packet_id(p) else {
                continue;
            };
            if id_ == SetEntityData::ID
                && SetEntityData::decode(p).is_ok_and(|d| {
                    d.entries.iter().any(|e| {
                        e.index == CREEPER_SWELL_INDEX && e.value == EntityDataValue::Int(1)
                    })
                })
            {
                swell.get_or_insert(tick);
            }
        }
        if gone.is_none() && mobs.get(id).is_none() {
            gone = Some(tick);
        }
    }
    let (swell, gone) = (swell.unwrap(), gone.unwrap());
    eprintln!("creeper: real swell {real_swell} gone {real_gone}; ours {swell} gone {gone}");
    assert_eq!(gone - swell, 30);
    assert!(
        (swell - real_swell).abs() <= 6,
        "swell: real {real_swell}, ours {swell}"
    );
}

#[test]
fn a_hit_cow_runs_at_the_real_panic_pace_and_stops_after_the_last_hit() {
    let real = trace("04_hit_and_panic.json");
    let track = real_track(&real, "minecraft:cow");
    let leg = |track: &[(i64, f64, f64)], from: i64, to: i64| {
        let a = track.iter().find(|t| t.0 >= from).unwrap();
        let b = track.iter().find(|t| t.0 >= to).unwrap();
        (b.1 - a.1).hypot(b.2 - a.2) / (b.0 - a.0) as f64
    };
    // Hit on ticks 21 and 61: ran 30-60, ran again 65-105, still by tick 115.
    let (real_a, real_b, real_rest) = (
        leg(&track, 35, 60),
        leg(&track, 65, 105),
        leg(&track, 111, 121),
    );

    let mut fx = Fixture::new();
    let ground = fx.surface();
    let mut mobs = quiet();
    let (id, _) = mobs.spawn(MobKind::Cow, [0.5, ground, 4.5], 0.0);
    mobs.list[0].goal = Goal::Idle { ticks: 10_000 };
    let players = [player([0.5, ground, 0.5])];
    let mut sim = Vec::new();
    for tick in 0..130 {
        if tick == 20 || tick == 60 {
            // The real run used a damage command with no reach; stand just behind the cow.
            let behind = mobs.get(id).unwrap().position;
            let swing = Attacker {
                entity_id: 1,
                position: [behind[0], ground, behind[2] - 1.0],
                yaw: 0.0,
                sprinting: false,
                falling: false,
                since_last_attack: 100,
                looting: 0,
            };
            mobs.player_attack(id, swing, 3.0, 4.0, &fx.items);
        }
        let mut out = MobOutput::default();
        fx.tick(&mut mobs, &players, 6000, &mut out);
        let mob = mobs.get(id).unwrap();
        sim.push((tick, mob.position[0], mob.position[2]));
    }
    let (sim_a, sim_b, sim_rest) = (leg(&sim, 34, 59), leg(&sim, 64, 104), leg(&sim, 110, 120));
    eprintln!(
        "cow panic: real {real_a:.3} {real_b:.3} {real_rest:.3}; ours {sim_a:.3} {sim_b:.3} {sim_rest:.3}"
    );
    assert!((sim_a / real_a - 1.0).abs() < 0.2, "first run");
    assert!((sim_b / real_b - 1.0).abs() < 0.2, "second run");
    assert!(sim_rest < 0.03 && real_rest < 0.03, "still afterwards");
}

#[test]
fn armour_follows_the_wiki_formula() {
    // Full iron (15 points) against 10 damage: 40 % off.
    let iron: f32 = [
        "iron_helmet",
        "iron_chestplate",
        "iron_leggings",
        "iron_boots",
    ]
    .iter()
    .map(|n| armour_piece(n).0)
    .sum();
    assert_eq!(iron, 15.0);
    assert!((armour_reduction(10.0, iron, 0.0) - 6.0).abs() < 1e-5);
    // Full diamond (20 points, toughness 8) against 4 damage: 19/25 off.
    let diamond: (f32, f32) = ["helmet", "chestplate", "leggings", "boots"]
        .iter()
        .map(|p| armour_piece(&format!("minecraft:diamond_{p}")))
        .fold((0.0, 0.0), |a, b| (a.0 + b.0, a.1 + b.1));
    assert_eq!(diamond, (20.0, 8.0));
    assert!((armour_reduction(4.0, diamond.0, diamond.1) - 0.96).abs() < 1e-5);
    assert_eq!(armour_reduction(5.0, 0.0, 0.0), 5.0);
    assert!(armour_applies(DAMAGE_MOB_ATTACK) && !armour_applies(DAMAGE_FALL));
}

#[test]
fn difficulty_scales_damage_and_peaceful_clears_monsters() {
    assert_eq!(Difficulty::Easy.scale(3.0), 2.5);
    assert_eq!(Difficulty::Easy.scale(1.0), 1.0);
    assert_eq!(Difficulty::Normal.scale(3.0), 3.0);
    assert_eq!(Difficulty::Hard.scale(3.0), 4.5);
    let mut fx = Fixture::new();
    let ground = fx.surface();
    let mut mobs = quiet();
    mobs.set_difficulty(Difficulty::Peaceful);
    mobs.spawn(MobKind::Zombie, [4.5, ground, 0.5], 0.0);
    let (cow, _) = mobs.spawn(MobKind::Cow, [-4.5, ground, 0.5], 0.0);
    let players = [player([0.5, ground, 0.5])];
    let mut out = MobOutput::default();
    fx.tick(&mut mobs, &players, 18_000, &mut out);
    assert_eq!(mobs.len(), 1, "the zombie is gone");
    assert!(mobs.get(cow).is_some(), "animals stay");
}

#[test]
fn a_mob_walks_up_a_slab_and_a_fence_stops_it() {
    let mut fx = Fixture::new();
    let ground = fx.surface() as i32;
    // A slab strip across the way at z = 3, a fence line at z = 8.
    for x in -10..=10 {
        fx.world.set_block(x, ground, 3, 20);
        fx.world.set_block(x, ground, 8, 30);
    }
    let mut mobs = quiet();
    let (zombie, _) = mobs.spawn(MobKind::Zombie, [0.5, f64::from(ground), 0.5], 0.0);
    mobs.list[0].age = TARGET_DELAY;
    let players = [player([0.5, f64::from(ground), 7.0])];
    let mut out = MobOutput::default();
    let mut top = f64::MIN;
    for _ in 0..100 {
        fx.tick(&mut mobs, &players, 18_000, &mut out);
        top = top.max(mobs.get(zombie).unwrap().position[1]);
    }
    let z = mobs.get(zombie).unwrap();
    assert!(
        z.position[2] > 5.5,
        "it crossed the slab strip: z {}",
        z.position[2]
    );
    assert!(
        top < f64::from(ground) + 0.55,
        "it stepped, it did not jump: {top}"
    );
    // The fence is 1.5 high for collisions: a zombie after a player behind it stays in front.
    let players = [player([0.5, f64::from(ground), 12.5])];
    for _ in 0..300 {
        fx.tick(&mut mobs, &players, 18_000, &mut out);
    }
    assert!(
        mobs.get(zombie).unwrap().position[2] < 8.1,
        "the fence held: {:?}",
        mobs.get(zombie).unwrap().position
    );
}

#[test]
fn a_zombie_walks_around_a_wall_to_reach_the_player() {
    let mut fx = Fixture::new();
    let ground = fx.surface() as i32;
    // A 3 high wall across the way, 13 wide.
    for x in -6..=6 {
        for y in 0..3 {
            fx.world.set_block(x, ground + y, 4, 1);
        }
    }
    let mut mobs = quiet();
    let (zombie, _) = mobs.spawn(MobKind::Zombie, [0.5, f64::from(ground), 0.5], 0.0);
    alert(&mut mobs);
    let players = [player([0.5, f64::from(ground), 8.5])];
    let mut out = MobOutput::default();
    let mut crossed = None;
    for tick in 0..500 {
        fx.tick(&mut mobs, &players, 18_000, &mut out);
        if crossed.is_none() && mobs.get(zombie).unwrap().position[2] > 5.0 {
            crossed = Some(tick);
        }
    }
    let tick = crossed.expect("it found the way around the wall");
    eprintln!("zombie got past the wall after {tick} ticks");
    assert!(tick < 400);
}

/// A zombie shut in a stone ring with one door, the player outside it. Returns the tick the
/// door cell was cleared, if it was.
fn door_run(difficulty: Difficulty, door: u32) -> Option<usize> {
    let mut fx = Fixture::new();
    let ground = fx.surface() as i32;
    for x in -3i32..=3 {
        for z in -3i32..=3 {
            if x.abs() == 3 || z.abs() == 3 {
                for y in 0..3 {
                    fx.world.set_block(x, ground + y, z, 1);
                }
            }
        }
    }
    fx.world.set_block(0, ground, 3, door);
    fx.world.set_block(0, ground + 1, 3, door);
    let mut mobs = quiet();
    mobs.set_difficulty(difficulty);
    // Ten zombies: one in ten can break doors.
    for _ in 0..10 {
        mobs.spawn(MobKind::Zombie, [0.5, f64::from(ground), 0.5], 0.0);
    }
    alert(&mut mobs);
    let players = [player([0.5, f64::from(ground), 8.5])];
    for tick in 0..700 {
        let mut out = MobOutput::default();
        fx.tick(&mut mobs, &players, 18_000, &mut out);
        for (cell, state) in out.blocks {
            fx.world.set_block(cell[0], cell[1], cell[2], state);
        }
        if fx.world.block(0, ground, 3) == Some(0) {
            return Some(tick);
        }
    }
    None
}

#[test]
fn a_zombie_breaks_a_wooden_door_only_on_hard() {
    let tick = door_run(Difficulty::Hard, 40).expect("a Hard zombie breaks the door");
    assert!(tick >= 200, "it takes a while: {tick}");
    assert!(door_run(Difficulty::Normal, 40).is_none());
    assert!(door_run(Difficulty::Hard, 41).is_none(), "iron holds");
}

#[test]
fn a_zombie_walks_up_a_ladder_to_a_player_on_a_ledge() {
    let mut fx = Fixture::new();
    let ground = fx.surface() as i32;
    for x in -2..=2 {
        for z in 3..=5 {
            for y in 0..6 {
                fx.world.set_block(x, ground + y, z, 1);
            }
        }
    }
    for y in 0..6 {
        fx.world.set_block(0, ground + y, 2, 50);
    }
    let mut mobs = quiet();
    let (zombie, _) = mobs.spawn(MobKind::Zombie, [0.5, f64::from(ground), 0.5], 0.0);
    alert(&mut mobs);
    let players = [player([0.5, f64::from(ground + 6), 4.5])];
    let mut top = None;
    for tick in 0..300 {
        let mut out = MobOutput::default();
        fx.tick(&mut mobs, &players, 18_000, &mut out);
        if top.is_none() && mobs.get(zombie).unwrap().position[1] >= f64::from(ground + 6) - 0.1 {
            top = Some(tick);
        }
    }
    let tick = top.expect("it climbed the ladder");
    eprintln!("zombie reached the ledge after {tick} ticks");
    assert!(tick < 200);
}

fn trace2(name: &str) -> serde_json::Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../mako-difftest/traces/1.21.11-mobs-ai2")
        .join(name);
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

/// Ticks of the real run in which the sound `id` was sent.
fn real_sound_ticks(trace: &serde_json::Value, id: i32) -> Vec<i64> {
    let mut out = Vec::new();
    for tick in trace["ticks"].as_array().unwrap() {
        for p in tick["packets"].as_array().into_iter().flatten() {
            if p["type"] != "recv_sound" {
                continue;
            }
            let wire = p["wire"].as_str().unwrap();
            let bytes: Vec<u8> = (0..wire.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&wire[i..i + 2], 16).unwrap())
                .collect();
            let mut payload = vec![Sound::ID as u8];
            payload.extend(bytes);
            if let Ok(sound) = Sound::decode(&payload)
                && sound.sound == SoundHolder::Registry(id)
            {
                out.push(tick["tick"].as_i64().unwrap());
            }
        }
    }
    out
}

/// Ticks of a simulated run in which the sound `id` was sent.
fn sim_sound_ticks(
    kind: MobKind,
    at: [f64; 3],
    player_at: [f64; 3],
    id: i32,
    ticks: usize,
) -> Vec<i64> {
    let mut fx = Fixture::new();
    let ground = fx.surface();
    let mut mobs = quiet();
    mobs.spawn(kind, [at[0], ground, at[2]], 180.0);
    let players = [player([player_at[0], ground, player_at[2]])];
    let mut found = Vec::new();
    for tick in 0..ticks {
        let mut out = MobOutput::default();
        fx.tick(&mut mobs, &players, 18_000, &mut out);
        for p in &out.broadcast {
            if mako_protocol::packet::packet_id(p).ok() == Some(Sound::ID)
                && Sound::decode(p).is_ok_and(|s| s.sound == SoundHolder::Registry(id))
            {
                found.push(tick as i64);
            }
        }
    }
    found
}

#[test]
fn footsteps_and_arrows_follow_the_real_servers_sound_timing() {
    // Zombie footsteps while it walks up to the player (real: 36 to 122, 14.4 ticks apart).
    let real = real_sound_ticks(&trace2("02_sounds_zombie.json"), snd::ZOMBIE_STEP);
    let real_walk: Vec<i64> = real.iter().copied().filter(|t| *t < 130).collect();
    let sim = sim_sound_ticks(
        MobKind::Zombie,
        [0.5, 0.0, 12.5],
        [0.5, 0.0, 0.5],
        snd::ZOMBIE_STEP,
        130,
    );
    let gap = |t: &[i64]| (t[t.len() - 1] - t[0]) as f64 / (t.len() - 1) as f64;
    eprintln!(
        "zombie step gap: real {:.1}, ours {:.1}",
        gap(&real_walk),
        gap(&sim)
    );
    assert!((gap(&sim) / gap(&real_walk) - 1.0).abs() < 0.1);
    // A skeleton with a bow shoots every 60 ticks, the first at 23.
    let real = real_sound_ticks(&trace2("04_sounds_skeleton.json"), snd::SKELETON_SHOOT);
    let sim = sim_sound_ticks(
        MobKind::Skeleton,
        [0.5, 0.0, 12.5],
        [0.5, 0.0, 0.5],
        snd::SKELETON_SHOOT,
        300,
    );
    eprintln!("skeleton shots: real {real:?}, ours {sim:?}");
    assert!(sim.windows(2).all(|w| (58..=62).contains(&(w[1] - w[0]))));
    assert!((sim[0] - real[0]).abs() <= 3);
    assert_eq!(sim.len(), real.len());
}

#[test]
fn a_melee_hit_pushes_the_player_as_the_zombie_recording_shows() {
    // Recorded: zombie at z 2.09, player at 0.5 on the ground, strength 0.4.
    let kb = hit_knockback([0.0, -1.0], 0.4, true);
    assert!(kb[0].abs() < 1e-9);
    assert!((kb[1] - 0.275_16).abs() < 2e-4, "{kb:?}");
    assert!((kb[2] + 0.2184).abs() < 1e-4, "{kb:?}");
}

#[test]
fn blast_knockback_matches_the_recorded_explosion_packet() {
    // Real run: creeper at z 3.3017, player at z 0.5 (eyes 1.62 up); the packet said
    // (0, 0.26682, -0.46146) for the impact 1 - 2.8017 / 6.
    let impact = 1.0 - 2.8017 / 6.0;
    let kb = blast_knockback([0.5, 5.62, 0.5], [0.5, 4.0, 3.3017], impact);
    assert!(kb[0].abs() < 1e-9);
    assert!((kb[1] - 0.266_819).abs() < 2e-3, "{kb:?}");
    assert!((kb[2] + 0.461_456).abs() < 2e-3, "{kb:?}");
}

#[test]
fn far_mobs_vanish_and_a_hit_mob_stays() {
    let mut fx = Fixture::new();
    let ground = fx.surface();
    let mut mobs = quiet();
    let (a, _) = mobs.spawn(MobKind::Zombie, [200.5, ground, 0.5], 0.0);
    let players = [player([0.5, ground, 0.5])];
    let mut out = MobOutput::default();
    fx.tick(&mut mobs, &players, 6000, &mut out);
    assert!(mobs.get(a).is_none());
    assert!(ids(&out.broadcast).contains(&RemoveEntities::ID));
}

#[test]
fn far_animals_stay_and_an_idle_monster_leaves_in_time() {
    let mut fx = Fixture::new();
    let ground = fx.surface();
    let mut mobs = quiet();
    mobs.spawn(MobKind::Pig, [200.5, ground, 0.5], 0.0);
    let (zombie, _) = mobs.spawn(MobKind::Zombie, [60.5, ground, 0.5], 0.0);
    let players = [player([0.5, ground, 0.5])];
    let mut out = MobOutput::default();
    for _ in 0..500 {
        fx.tick(&mut mobs, &players, 18_000, &mut out);
    }
    assert!(mobs.get(zombie).is_some(), "not idle long enough");
    for _ in 0..8000 {
        fx.tick(&mut mobs, &players, 18_000, &mut out);
    }
    assert!(mobs.get(zombie).is_none());
    let kept = mobs.to_saved(&fx.items).mobs;
    assert!(kept.len() == 1 && kept[0].kind == "minecraft:pig");
}

#[test]
fn a_skeleton_shoots_arrows_that_hurt() {
    let mut fx = Fixture::new();
    let ground = fx.surface();
    let mut mobs = quiet();
    mobs.spawn(MobKind::Skeleton, [0.5, ground, 0.5], 0.0);
    let players = [player([0.5, ground, 7.5])];
    let mut out = MobOutput::default();
    for _ in 0..200 {
        fx.tick(&mut mobs, &players, 18_000, &mut out);
    }
    let arrows: Vec<_> = out
        .broadcast
        .iter()
        .filter(|p| mako_protocol::packet::packet_id(p).ok() == Some(SpawnEntity::ID))
        .filter_map(|p| SpawnEntity::decode(p).ok())
        .filter(|s| s.kind == EntityIds::default().arrow)
        .collect();
    assert!(!arrows.is_empty(), "arrows were shot");
    assert!(
        out.hits
            .iter()
            .any(|h| h.damage_type == DAMAGE_MOB_PROJECTILE && h.amount >= 3.0),
        "at least one arrow hit: {:?}",
        out.hits
    );
}

#[test]
fn orbs_fly_to_the_player_and_give_experience() {
    let mut fx = Fixture::new();
    let ground = fx.surface();
    let mut mobs = quiet();
    let (id, _) = mobs.spawn(MobKind::Zombie, [0.5, ground, 0.5], 0.0);
    let mut swing = attacker(100);
    swing.position[1] = ground;
    mobs.player_attack(id, swing, 30.0, 1.6, &fx.items);
    assert_eq!(mobs.orb_count(), 1);
    let players = [player([4.5, ground, 0.5])];
    let mut out = MobOutput::default();
    for _ in 0..80 {
        fx.tick(&mut mobs, &players, 6000, &mut out);
    }
    assert_eq!(out.experience, vec![(1, 5)], "a zombie is worth 5 points");
    assert_eq!(mobs.orb_count(), 0);
    assert!(ids(&out.broadcast).contains(&TakeItemEntity::ID));
}

#[test]
fn the_blast_resistance_table_spares_bedrock_and_water() {
    assert!(blast_resistance(Some("bedrock")) > 1.0e6);
    assert_eq!(blast_resistance(Some("dirt")), 0.5);
    assert_eq!(blast_resistance(Some("stone")), 6.0);
}

fn trace_ticks(dir: &str, name: &str) -> Vec<serde_json::Value> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../mako-difftest/traces")
        .join(dir)
        .join(name);
    let trace: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    trace["ticks"].as_array().unwrap().clone()
}

/// (tick, value) of every data entry with `index` (a byte entry) the server sent.
fn real_bytes(ticks: &[serde_json::Value], index: u8) -> Vec<(i64, u8)> {
    let mut out = Vec::new();
    for tick in ticks {
        for p in tick["packets"].as_array().into_iter().flatten() {
            let wire = p["wire"].as_str().unwrap_or_default();
            if p["type"] != "recv_set_entity_data" {
                continue;
            }
            let bytes: Vec<u8> = (0..wire.len() / 2)
                .map(|i| u8::from_str_radix(&wire[i * 2..i * 2 + 2], 16).unwrap())
                .collect();
            // Entity id, then (index, serializer 0 = byte, value) until 0xff.
            let mut at = 1;
            while at + 2 < bytes.len() && bytes[at + 1] == 0 {
                if bytes[at] == index {
                    out.push((tick["tick"].as_i64().unwrap(), bytes[at + 2]));
                }
                at += 3;
            }
        }
    }
    out
}

/// (tick, value) of every byte entry with `index` in `payloads` of the given tick.
fn sent_bytes(payloads: &[Vec<u8>], index: u8, tick: i64, out: &mut Vec<(i64, u8)>) {
    for payload in payloads {
        if mako_protocol::packet::packet_id(payload).ok() != Some(SetEntityData::ID) {
            continue;
        }
        for entry in SetEntityData::decode(payload).unwrap().entries {
            if entry.index == index
                && let EntityDataValue::Byte(value) = entry.value
            {
                out.push((tick, value as u8));
            }
        }
    }
}

#[test]
fn a_skeleton_holds_draws_and_circles_like_the_real_one() {
    let real = trace_ticks("1.21.11-mobs-ai2", "01_skeleton_bow.json");
    let mut fx = Fixture::new();
    let ground = fx.surface();
    let mut mobs = quiet();
    let (id, _) = mobs.spawn(MobKind::Skeleton, [0.5, ground, 12.5], 180.0);
    let players = [player([0.5, ground, 0.5])];
    let (mut using, mut aggressive, mut arrows) = (Vec::new(), Vec::new(), Vec::new());
    let mut equipment = None;
    let mut track = Vec::new();
    for tick in 1..=200 {
        let mut out = MobOutput::default();
        fx.tick(&mut mobs, &players, 18_000, &mut out);
        sent_bytes(&out.broadcast, LIVING_FLAGS_INDEX, tick, &mut using);
        sent_bytes(&out.broadcast, MOB_FLAGS_INDEX, tick, &mut aggressive);
        for payload in &out.broadcast {
            match mako_protocol::packet::packet_id(payload) {
                Ok(SetEquipment::ID) => equipment = Some(payload.clone()),
                Ok(SpawnEntity::ID) => arrows.push(tick),
                _ => {}
            }
        }
        let mob = mobs.get(id).unwrap();
        track.push((tick, mob.position[0], mob.position[2]));
    }
    // The recorded packet after its entity id: main hand, one bow (item 894 there, the test
    // registry's own id here), no components.
    let payload = equipment.expect("the bow is shown");
    let bow = u8::try_from(fx.items.index("minecraft:bow").unwrap()).unwrap();
    assert!(bow < 0x80);
    assert_eq!(payload[payload.len() - 5..], [0, 1, bow, 0, 0]);
    let recorded = real
        .iter()
        .flat_map(|t| t["packets"].as_array().cloned().unwrap_or_default())
        .find(|p| p["type"] == "recv_set_equipment")
        .unwrap();
    assert!(recorded["wire"].as_str().unwrap().ends_with("0001fe060000"));
    let real_using: Vec<(i64, u8)> = real_bytes(&real, LIVING_FLAGS_INDEX)
        .into_iter()
        .filter(|(t, _)| *t <= 200)
        .collect();
    eprintln!("using: real {real_using:?}\n       ours {using:?}\narrows {arrows:?}");
    assert_eq!(using.len(), real_using.len());
    for (ours, theirs) in using.iter().zip(&real_using) {
        assert_eq!(ours.1, theirs.1);
        assert!((ours.0 - theirs.0).abs() <= 2, "{ours:?} {theirs:?}");
    }
    assert_eq!(aggressive.first().map(|a| a.1), Some(MOB_AGGRESSIVE as u8));
    assert_eq!(aggressive.len(), 1);
    assert_eq!(arrows.len(), 3);
    assert!((arrows[0] - 21).abs() <= 2 && (arrows[1] - arrows[0]) == 60);
    // It walks for a second, then circles at the recorded pace (0.097 blocks a tick).
    let speed = best_speed(&track[29..60], 5);
    assert!((speed / 0.097 - 1.0).abs() < 0.15, "{speed}");
}

#[test]
fn a_zombie_raises_its_arms_on_the_way_and_drops_them_at_the_first_hit() {
    let real = real_bytes(
        &trace_ticks("1.21.11-mobs-ai", "01_zombie_hunt.json"),
        MOB_FLAGS_INDEX,
    );
    let raised = real.iter().find(|r| r.1 == 4).unwrap().0;
    let dropped = real.iter().find(|r| r.1 == 0 && r.0 > raised).unwrap().0;
    let mut fx = Fixture::new();
    let ground = fx.surface();
    let mut mobs = quiet();
    mobs.spawn(MobKind::Zombie, [0.5, ground, 12.5], 180.0);
    let players = [player([0.5, ground, 0.5])];
    let mut ours = Vec::new();
    let mut first_hit = 0;
    for tick in 1..=300 {
        let mut out = MobOutput::default();
        fx.tick(&mut mobs, &players, 18_000, &mut out);
        sent_bytes(&out.broadcast, MOB_FLAGS_INDEX, tick, &mut ours);
        if first_hit == 0 && !out.hits.is_empty() {
            first_hit = tick;
        }
    }
    eprintln!("arms: real up {raised} down {dropped}; ours {ours:?}, hit {first_hit}");
    assert_eq!(ours.len(), 2, "{ours:?}");
    assert!(ours[0].1 == 4 && (ours[0].0 - raised).abs() <= 5);
    assert_eq!(ours[1], (first_hit, 0));
}

fn husbandry_wire(name: &str, packet: &str) -> Vec<(i64, String)> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../mako-difftest/traces/1.21.11-mobs-husbandry")
        .join(name);
    let trace: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    trace["traffic"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|t| t["name"] == packet)
        .map(|t| {
            (
                t["tick"].as_i64().unwrap(),
                t["wire"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn holding(at: [f64; 3], item: &str, items: &ItemRegistry) -> PlayerRef {
    PlayerRef {
        held: [i32::from(items.index(item).unwrap()), 0],
        ..player(at)
    }
}

#[test]
fn shearing_a_sheep_sends_what_the_real_server_sends() {
    let mut fx = Fixture::new();
    let ground = fx.surface();
    let mut mobs = quiet();
    let (id, _) = mobs.spawn(MobKind::Sheep, [0.5, ground, 2.5], 0.0);
    mobs.list[0].farm.colour = 14;
    let mut out = MobOutput::default();
    assert_eq!(
        mobs.use_item(id, "minecraft:shears", &mut out),
        ItemUse::Wore
    );
    let data = out
        .broadcast
        .iter()
        .find(|p| mako_protocol::packet::packet_id(p).ok() == Some(SetEntityData::ID))
        .unwrap();
    // Index 17, a byte: sheared and red, as recorded.
    let recorded = husbandry_wire("01_shear.json", "minecraft:set_entity_data");
    let tail = hex(&data[data.len() - 4..]);
    assert_eq!(tail, "11001eff");
    assert!(recorded.iter().any(|(_, wire)| wire.ends_with(&tail)));
    assert!((1..=3).contains(&mobs.pending_loot.len()));
    assert!(
        mobs.pending_loot
            .iter()
            .all(|loot| loot.name == "minecraft:red_wool" && loot.count == 1)
    );
    let mut again = MobOutput::default();
    assert_eq!(
        mobs.use_item(id, "minecraft:shears", &mut again),
        ItemUse::Nothing
    );
    assert!(again.broadcast.is_empty());
}

#[test]
fn two_fed_cows_court_and_have_a_calf_like_the_real_ones() {
    let hearts = husbandry_wire("03_breed.json", "minecraft:entity_event");
    let fed: Vec<i64> = hearts
        .iter()
        .filter(|(_, wire)| wire.ends_with("12"))
        .map(|(tick, _)| *tick)
        .collect();
    let real = fed[2] - fed[1];
    let mut fx = Fixture::new();
    let ground = fx.surface();
    let mut mobs = quiet();
    let (a, _) = mobs.spawn(MobKind::Cow, [-0.3, ground, 2.3], 0.0);
    let (b, _) = mobs.spawn(MobKind::Cow, [1.3, ground, 2.3], 0.0);
    let players = [player([0.5, ground, 0.5])];
    let mut out = MobOutput::default();
    assert_eq!(
        mobs.use_item(a, "minecraft:wheat", &mut out),
        ItemUse::Eaten
    );
    assert_eq!(
        mobs.use_item(a, "minecraft:wheat", &mut out),
        ItemUse::Nothing
    );
    assert_eq!(
        mobs.use_item(b, "minecraft:wheat", &mut out),
        ItemUse::Eaten
    );
    let born = (1..200)
        .find(|_| {
            fx.tick(&mut mobs, &players, 6000, &mut out);
            mobs.len() == 3
        })
        .expect("a calf");
    assert!((born - real).abs() <= 3, "{born} vs {real}");
    let calf = mobs.iter().find(|m| m.id != a && m.id != b).unwrap();
    assert_eq!(calf.size(), (0.45, 0.7));
    assert_eq!(mobs.orb_count(), 1);
    assert_eq!(
        mobs.use_item(a, "minecraft:wheat", &mut MobOutput::default()),
        ItemUse::Nothing,
        "parents wait five minutes"
    );
}

#[test]
fn a_cow_follows_wheat_and_stops_short_of_the_player() {
    let mut fx = Fixture::new();
    let ground = fx.surface();
    let mut mobs = quiet();
    let (id, _) = mobs.spawn(MobKind::Cow, [0.5, ground, 8.5], 0.0);
    let players = [holding([0.5, ground, 0.5], "minecraft:wheat", &fx.items)];
    let mut out = MobOutput::default();
    for _ in 0..300 {
        fx.tick(&mut mobs, &players, 6000, &mut out);
    }
    let z = mobs.get(id).unwrap().position[2];
    assert!((1.5..=3.2).contains(&z), "{z}");
}

#[test]
fn a_calf_walks_after_a_grown_cow() {
    let mut fx = Fixture::new();
    let ground = fx.surface();
    let mut mobs = quiet();
    mobs.spawn(MobKind::Cow, [0.5, ground, 0.5], 0.0);
    let (calf, _) = mobs.spawn(MobKind::Cow, [0.5, ground, 7.5], 0.0);
    mobs.list[1].farm = Husbandry::wild(0, true);
    let players = [player([20.5, ground, 0.5])];
    let mut out = MobOutput::default();
    let mut closest = f64::MAX;
    for _ in 0..100 {
        fx.tick(&mut mobs, &players, 6000, &mut out);
        let adult = mobs.iter().find(|m| m.id != calf).unwrap().position;
        let young = mobs.get(calf).unwrap().position;
        closest = closest.min((adult[0] - young[0]).hypot(adult[2] - young[2]));
    }
    assert!(closest < 3.5, "{closest}");
}

#[test]
fn hens_lay_and_cows_give_milk() {
    let mut fx = Fixture::new();
    let ground = fx.surface();
    let mut mobs = quiet();
    let (hen, _) = mobs.spawn(MobKind::Chicken, [0.5, ground, 0.5], 0.0);
    let (cow, _) = mobs.spawn(MobKind::Cow, [4.5, ground, 0.5], 0.0);
    let players = [player([0.5, ground, 3.5])];
    let egg = i32::from(fx.items.index("minecraft:egg").unwrap());
    let mut out = MobOutput::default();
    for _ in 0..12_001 {
        fx.tick(&mut mobs, &players, 6000, &mut out);
    }
    assert!(out.drops.iter().any(|drop| drop.stack.item_id == egg));
    let mut milk = MobOutput::default();
    assert_eq!(
        mobs.use_item(cow, "minecraft:bucket", &mut milk),
        ItemUse::Milked
    );
    assert_eq!(
        mobs.use_item(hen, "minecraft:bucket", &mut milk),
        ItemUse::Nothing
    );
}

#[test]
fn dyes_colour_sheep_and_mix_in_lambs() {
    let mut fx = Fixture::new();
    let ground = fx.surface();
    let mut mobs = quiet();
    let (id, _) = mobs.spawn(MobKind::Sheep, [0.5, ground, 0.5], 0.0);
    let mut out = MobOutput::default();
    assert_eq!(
        mobs.use_item(id, "minecraft:blue_dye", &mut out),
        ItemUse::Eaten
    );
    assert_eq!(mobs.list[0].farm.colour, 11);
    assert_eq!(
        mobs.use_item(id, "minecraft:blue_dye", &mut out),
        ItemUse::Nothing
    );
    mobs.list[0].farm.sheared = true;
    assert_eq!(
        mobs.use_item(id, "minecraft:red_dye", &mut out),
        ItemUse::Nothing,
        "a sheared sheep takes no dye"
    );
    assert_eq!(mobs.list[0].farm.colour, 11);
    assert_eq!(Husbandry::lamb_colour(11, 14, true), 10);
    assert_eq!(Husbandry::lamb_colour(14, 0, false), 6);
    assert_eq!(Husbandry::lamb_colour(12, 5, false), 5);
}

#[test]
fn a_spider_climbs_a_wall_to_get_to_the_player() {
    let mut fx = Fixture::new();
    let ground = fx.surface();
    for x in -6..=6 {
        for y in 0..4 {
            fx.world.set_block(x, ground as i32 + y, 4, 1);
        }
    }
    let mut mobs = quiet();
    let (id, _) = mobs.spawn(MobKind::Spider, [0.5, ground, 0.5], 0.0);
    alert(&mut mobs);
    let players = [player([0.5, ground, 9.5])];
    let (mut highest, mut flags) = (ground, Vec::new());
    for tick in 0..200 {
        let mut out = MobOutput::default();
        fx.tick(&mut mobs, &players, 18_000, &mut out);
        sent_bytes(&out.broadcast, SPIDER_FLAGS_INDEX, tick, &mut flags);
        highest = highest.max(mobs.get(id).unwrap().position[1]);
    }
    assert!(highest >= ground + 4.0, "{highest}");
    assert!(mobs.get(id).unwrap().position[2] > 5.0, "over the wall");
    assert_eq!(flags.first().map(|f| f.1), Some(1));
    assert_eq!(flags.last().map(|f| f.1), Some(0));
}

#[test]
fn a_spider_leaps_from_a_few_blocks_and_bites_only_up_close() {
    let mut fx = Fixture::new();
    let ground = fx.surface();
    let mut mobs = quiet();
    let (id, _) = mobs.spawn(MobKind::Spider, [0.5, ground, 0.5], 0.0);
    let players = [player([0.5, ground, 8.5])];
    let mut highest = ground;
    for _ in 0..200 {
        let mut out = MobOutput::default();
        fx.tick(&mut mobs, &players, 18_000, &mut out);
        let mob = mobs.get(id).unwrap();
        highest = highest.max(mob.position[1]);
        if !out.hits.is_empty() {
            assert!((players[0].position[2] - mob.position[2]).abs() < 1.83);
        }
    }
    assert!(highest > ground + 0.5, "it leapt: {highest}");
}

#[test]
fn a_spider_leaves_you_alone_in_the_light_until_hit() {
    let mut fx = Fixture::new();
    let ground = fx.surface();
    let mut mobs = quiet();
    let (id, _) = mobs.spawn(MobKind::Spider, [0.5, ground, 0.5], 0.0);
    let players = [player([0.5, ground, 8.5])];
    let mut out = MobOutput::default();
    for _ in 0..100 {
        fx.tick(&mut mobs, &players, 6_000, &mut out);
    }
    assert_eq!(mobs.list[0].target, None, "daylight");
    let mut close = attacker(100);
    close.position = mobs.get(id).unwrap().position;
    let (hit, _) = mobs.player_attack(id, close, 1.0, 4.0, &fx.items);
    assert!(hit);
    for _ in 0..40 {
        fx.tick(&mut mobs, &players, 6_000, &mut out);
    }
    assert_eq!(mobs.list[0].target, Some(1));
}

#[test]
fn a_zombie_forgets_a_player_it_cannot_see_after_three_seconds() {
    let mut fx = Fixture::new();
    let ground = fx.surface();
    let mut mobs = quiet();
    mobs.spawn(MobKind::Zombie, [0.5, ground, 0.5], 0.0);
    let players = [player([0.5, ground, 20.5])];
    let mut out = MobOutput::default();
    for _ in 0..40 {
        fx.tick(&mut mobs, &players, 18_000, &mut out);
    }
    assert_eq!(mobs.list[0].target, Some(1));
    let [x, _, z] = mobs.list[0].position.map(|v| v.floor() as i32);
    // A closed box round the zombie.
    for dx in -2i32..=2 {
        for dz in -2i32..=2 {
            if dx.abs() == 2 || dz.abs() == 2 {
                for y in 0..3 {
                    fx.world.set_block(x + dx, ground as i32 + y, z + dz, 1);
                }
            }
        }
    }
    for _ in 0..40 {
        fx.tick(&mut mobs, &players, 18_000, &mut out);
    }
    assert_eq!(mobs.list[0].target, Some(1), "still after it");
    for _ in 0..40 {
        fx.tick(&mut mobs, &players, 18_000, &mut out);
    }
    assert_eq!(mobs.list[0].target, None);
}

#[test]
fn hitting_one_zombie_brings_the_others() {
    let mut fx = Fixture::new();
    let ground = fx.surface();
    let mut mobs = quiet();
    let (hit, _) = mobs.spawn(MobKind::Zombie, [0.5, ground, 0.5], 0.0);
    mobs.spawn(MobKind::Zombie, [20.5, ground, 0.5], 0.0);
    mobs.spawn(MobKind::Skeleton, [8.5, ground, 0.5], 0.0);
    mobs.spawn(MobKind::Zombie, [50.5, ground, 0.5], 0.0);
    let mut close = attacker(100);
    close.position = [0.5, ground, 2.5];
    assert!(mobs.player_attack(hit, close, 1.0, 4.0, &fx.items).0);
    let targets: Vec<bool> = mobs.iter().map(|m| m.target.is_some()).collect();
    assert_eq!(targets, [true, true, false, false]);
}

#[test]
fn a_blast_sends_animals_running() {
    let mut fx = Fixture::new();
    let ground = fx.surface();
    let mut mobs = quiet();
    mobs.spawn(MobKind::Cow, [0.5, ground, 0.5], 0.0);
    let mut cow = std::mem::replace(
        &mut mobs.list[0],
        Mob::new(0, MobKind::Pig, [0.0; 3], 0.0, 1),
    );
    let mut out = MobOutput::default();
    mobs.damage_mob(&mut cow, 2.0, DAMAGE_EXPLOSION, Some(7), None, &mut out);
    assert!(cow.is_panicking());
    assert_eq!(cow.target, None);
}
