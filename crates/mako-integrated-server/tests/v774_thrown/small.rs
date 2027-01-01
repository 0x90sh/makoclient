//! Snowballs, eggs, bottles o' enchanting and ender pearls.

use std::time::Duration;

use mako_integrated_server::v774::read_player;
use mako_physics_v774::{
    Aabb, BlockPhysics, CollisionWorld, Projectile, ProjectileKind, ServerState,
};
use mako_protocol::v774::entities::clientbound::{
    EntityEvent, RemoveEntities, SpawnEntity, SyncEntityPosition,
};
use mako_protocol::v774::metadata::EntityDataValue;
use mako_protocol::v774::metadata::clientbound::SetEntityData;
use mako_protocol::v774::play::clientbound::{SetHealth, SyncPosition};
use mako_protocol::v774::slot::clientbound::Cooldown;

use crate::own_world::{ALPHA, FLOOR, SOON, STONE, TICK, WAIT, alone, near, read, wall};
use crate::recorded;

const EYES: f32 = 1.62;
const BREAKS: i8 = 3;

const THROWN: [&str; 4] = ["snowball", "egg", "ender_pearl", "experience_bottle"];

fn length(v: [f64; 3]) -> f64 {
    v.iter().map(|v| v * v).sum::<f64>().sqrt()
}

#[test]
fn a_thrown_thing_starts_where_and_as_fast_as_on_the_real_server() {
    let real = recorded("start");
    for kind in THROWN {
        let (_world, server, client) = alone(&[(0, &format!("minecraft:{kind}"), 16)]);
        client.use_item(0.0, 0.0);
        let spawn = client.appears(kind);
        let eyes = f64::from(FLOOR) + f64::from(EYES);
        let below = real["below_the_eyes"].as_f64().unwrap();
        assert!(
            (spawn.position[0] - 0.5).abs() < 1e-9
                && (spawn.position[1] - (eyes - below)).abs() < 1e-6
                && (spawn.position[2] - 0.5).abs() < 1e-9,
            "{kind} starts at {:?}, {below} below the eyes at {eyes}",
            spawn.position
        );
        let (least, most) = range(&real["speed"][kind]);
        let speed = length(spawn.velocity.0);
        assert!(
            (least - 0.02..=most + 0.02).contains(&speed),
            "{kind} flies at {speed}, the real ones at {least} to {most}"
        );
        server.shutdown().unwrap();
    }
}

fn range(value: &serde_json::Value) -> (f64, f64) {
    (value[0].as_f64().unwrap(), value[1].as_f64().unwrap())
}

#[test]
fn a_thrown_thing_is_used_up_and_in_the_file() {
    let (world, server, client) = alone(&[(0, "minecraft:snowball", 16)]);
    for _ in 0..3 {
        client.use_item(0.0, -60.0);
        client.appears("snowball");
    }
    drop(client);
    server.shutdown().unwrap();
    let saved = read_player(&world.dir(), ALPHA).unwrap().unwrap();
    let left: Vec<i64> = saved
        .inventory
        .iter()
        .map(|slot| slot.stack.count)
        .collect();
    assert_eq!(left, [13]);
}

struct Air;

impl CollisionWorld for Air {
    fn block_physics(&self, _: i32, _: i32, _: i32) -> BlockPhysics {
        BlockPhysics::AIR
    }

    fn block_boxes(&self, _: i32, _: i32, _: i32, _: &mut Vec<Aabb>) {}

    fn is_loaded(&self, _: i32, _: i32) -> bool {
        true
    }
}

/// Every ten ticks the server names the place with all its digits (`1.21.11-projectiles`,
/// `snowball_up`). Between two of them the client flies on its own and has to arrive there exactly.
#[test]
fn our_server_and_our_client_let_it_fly_the_same_way() {
    let (_world, server, client) = alone(&[(0, "minecraft:snowball", 16)]);
    client.use_item(0.0, -40.0);
    let id = client.appears("snowball").entity_id;
    let named = || {
        let sync = client.packet(WAIT, |sync: &SyncEntityPosition| sync.entity_id == id);
        sync.expect("the server names its place in flight")
    };
    let (first, second) = (named(), named());
    let state = ServerState {
        position: first.position,
        velocity: first.motion,
        in_ground: false,
        no_clip: false,
        no_gravity: false,
        loyalty: 0,
    };
    let mut ours = Projectile::new(ProjectileKind::Thrown, state, 0.0, 0.0);
    for _ in 0..10 {
        ours.tick(&Air, None, &mut Vec::new());
    }
    assert_eq!(ours.position(), second.position);
    assert_eq!(ours.velocity(), second.motion);
    server.shutdown().unwrap();
}

#[test]
fn a_snowball_breaks_at_a_wall() {
    let (_world, server, client) = alone(&[(0, "minecraft:snowball", 16)]);
    wall(&server, 6, STONE);
    client.use_item(0.0, 0.0);
    let id = client.appears("snowball").entity_id;
    let mut broke = false;
    let gone = client.find(SOON, |payload| {
        if let Some(event) = read::<EntityEvent>(payload) {
            broke |= event.entity_id == id && event.status == BREAKS;
        }
        read::<RemoveEntities>(payload).filter(|gone| gone.entity_ids.contains(&id))
    });
    assert!(gone.is_some(), "it is gone");
    assert!(
        broke,
        "its pieces fly (`1.21.11-projectiles`, `snowball_wall`)"
    );
    server.shutdown().unwrap();
}

#[test]
fn a_bottle_leaves_the_points_of_a_real_one() {
    let real = recorded("chances");
    let (mut bottles, mut left) = (0.0, 0.0);
    for (total, count) in real["bottles"].as_object().unwrap() {
        bottles += count.as_f64().unwrap();
        left += total.parse::<f64>().unwrap() * count.as_f64().unwrap();
    }
    let really = left / bottles;
    let (_world, server, client) = alone(&[(0, "minecraft:experience_bottle", 64)]);
    const BOTTLES: u32 = 40;
    for _ in 0..BOTTLES {
        client.use_item(0.0, 80.0);
        std::thread::sleep(TICK);
    }
    let mut points = std::collections::BTreeMap::new();
    let mut orbs = Vec::new();
    for payload in client.gather(Duration::from_secs(3)) {
        if let Some(spawn) = read::<SpawnEntity>(&payload)
            && client.kind_of(&spawn) == "experience_orb"
        {
            orbs.push(spawn.entity_id);
        }
        if let Some(data) = read::<SetEntityData>(&payload) {
            for entry in &data.entries {
                if let (true, EntityDataValue::Int(value)) = (
                    orbs.contains(&data.entity_id) && entry.index == 8,
                    &entry.value,
                ) {
                    points.insert(data.entity_id, *value);
                }
            }
        }
    }
    let total = points.values().map(|value| f64::from(*value)).sum::<f64>();
    let mean = total / f64::from(BOTTLES);
    // The totals spread by about 2, so 1.6 is five times what 40 bottles are off by.
    assert!(
        (mean - really).abs() <= 1.6,
        "{mean} points a bottle, the real ones leave {really}"
    );
    server.shutdown().unwrap();
}

#[test]
fn some_eggs_have_a_chick() {
    let real = &recorded("chances")["eggs"];
    let number = |name: &str| real[name].as_f64().unwrap();
    let share = (number("one_chick") + number("four_chicks")) / number("eggs");
    let carried: Vec<(i64, &str, i64)> = (0..36).map(|slot| (slot, "minecraft:egg", 16)).collect();
    let (_world, server, client) = alone(&carried);
    const EGGS: usize = 9 * 16;
    let mut places = std::collections::BTreeSet::new();
    for slot in 0..9 {
        client.hold(slot);
        for _ in 0..16 {
            client.use_item(0.0, 90.0);
        }
        std::thread::sleep(TICK);
    }
    for payload in client.gather(Duration::from_secs(2)) {
        if let Some(spawn) = read::<SpawnEntity>(&payload)
            && client.kind_of(&spawn) == "chicken"
            && near(&spawn, [0.5, f64::from(FLOOR), 0.5])
        {
            places.insert(spawn.entity_id);
        }
    }
    // With the real chance of one in eight, fewer than 2 or more than 60 chicks come out of 144
    // eggs less than once in a million runs.
    assert!(
        (2..=60).contains(&places.len()),
        "{} chicks from {EGGS} eggs, real share {share}",
        places.len()
    );
    server.shutdown().unwrap();
}

#[test]
fn a_pearl_takes_its_thrower_along_and_hurts() {
    let (_world, server, client) = alone(&[(0, "minecraft:ender_pearl", 4)]);
    client.use_item(0.0, 0.0);
    let cooldown: Cooldown = client
        .packet(SOON, |_| true)
        .expect("the pearl has to rest");
    assert_eq!(
        (cooldown.cooldown_group.as_str(), cooldown.cooldown_ticks),
        ("minecraft:ender_pearl", 20)
    );
    let mut health = None;
    let mut to = None;
    client.find(Duration::from_secs(4), |payload| {
        if let Some(sync) = read::<SyncPosition>(payload) {
            to = Some(sync);
        }
        health = read::<SetHealth>(payload).map(|set| set.health).or(health);
        (to.is_some() && health.is_some()).then_some(())
    });
    let to = to.expect("the thrower is taken along");
    assert!(
        to.position[2] > 5.0,
        "to where the pearl came down: {:?}",
        to.position
    );
    assert_eq!(health, Some(15.0), "for five points of health");
    server.shutdown().unwrap();
}

#[test]
fn a_pearl_that_rests_cannot_be_thrown() {
    let (world, server, client) = alone(&[(0, "minecraft:ender_pearl", 4)]);
    client.use_item(0.0, -80.0);
    client.appears("ender_pearl");
    std::thread::sleep(TICK * 4);
    client.use_item(0.0, -80.0);
    let second = client.packet(TICK * 8, |spawn: &SpawnEntity| {
        client.kind_of(spawn) == "ender_pearl"
    });
    assert!(second.is_none(), "{second:?}");
    drop(client);
    server.shutdown().unwrap();
    let saved = read_player(&world.dir(), ALPHA).unwrap().unwrap();
    assert_eq!(saved.inventory[0].stack.count, 3);
}

#[test]
fn a_chorus_fruit_takes_its_eater_somewhere_near() {
    let (_world, server, client) = alone(&[(0, "minecraft:chorus_fruit", 4)]);
    client.use_item(0.0, 0.0);
    let to: SyncPosition = client
        .packet(Duration::from_secs(4), |_| true)
        .expect("the eater is taken somewhere");
    let far = [0, 2].map(|axis| (to.position[axis] - 0.5).abs());
    assert!(far[0] <= 8.0 && far[1] <= 8.0, "{:?}", to.position);
    assert!(far != [0.0, 0.0]);
    server.shutdown().unwrap();
}
