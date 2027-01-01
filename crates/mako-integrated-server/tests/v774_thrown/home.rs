//! The home of things that are neither mobs nor items: who sees them, and what a file keeps.

use std::time::Duration;

use mako_integrated_server::GameMode;
use mako_protocol::v774::entities::clientbound::{RemoveEntities, SpawnEntity};
use mako_protocol::v774::metadata::EntityDataValue;
use mako_protocol::v774::metadata::clientbound::SetEntityData;

use crate::own_world::{ALPHA, BETA, Client, SOON, STONE, WAIT, World, read, shared, wall};

const FULL: Duration = Duration::from_millis(1300);
const IN_GROUND: u8 = 10;
const FILE: &str = "objects.json";

/// Whether this says that the arrow `id` sits in a block.
pub fn sticks(data: &SetEntityData, id: i32) -> bool {
    data.entity_id == id
        && data
            .entries
            .iter()
            .any(|entry| entry.index == IN_GROUND && entry.value == EntityDataValue::Boolean(true))
}

#[test]
fn everybody_sees_a_thrown_thing_and_who_threw_it() {
    let (_world, server, alpha) = shared(&[(0, "minecraft:snowball", 16)]);
    let beta = Client::connect(&server, "Beta", BETA);
    alpha.use_item(0.0, 0.0);
    let (own, other) = (alpha.appears("snowball"), beta.appears("snowball"));
    assert_eq!(own, other, "both see the same");
    assert_eq!(own.data, alpha.id, "it names its thrower");
    let gone = |packet: &RemoveEntities| packet.entity_ids.contains(&own.entity_id);
    assert!(beta.packet(WAIT, gone).is_some(), "it is taken away again");
    server.shutdown().unwrap();
}

#[test]
fn who_joins_later_sees_an_arrow_that_sits_in_a_wall() {
    let (_world, server, alpha) = shared(&[(0, "minecraft:bow", 1), (1, "minecraft:arrow", 8)]);
    wall(&server, 8, STONE);
    alpha.draw(0.0, 0.0, FULL);
    let arrow = alpha.appears("arrow");
    let stuck = alpha.packet(SOON, |data: &SetEntityData| sticks(data, arrow.entity_id));
    assert!(stuck.is_some(), "the arrow sits in the wall");

    let mut shown = (false, false);
    Client::connecting(&server, "Beta", BETA, |client, payload| {
        if let Some(spawn) = read::<SpawnEntity>(payload) {
            shown.0 |= client.kind_of(&spawn) == "arrow" && spawn.entity_id == arrow.entity_id;
        }
        if let Some(data) = read::<SetEntityData>(payload) {
            shown.1 |= sticks(&data, arrow.entity_id);
        }
    });
    assert_eq!(
        shown,
        (true, true),
        "the arrow, and that it sits in the wall"
    );
    server.shutdown().unwrap();
}

#[test]
fn an_arrow_in_a_wall_is_still_there_when_the_world_opens_again() {
    let world = World::new(GameMode::Survival);
    world.give(ALPHA, &[(0, "minecraft:bow", 1), (1, "minecraft:arrow", 8)]);
    let server = world.serve();
    let alpha = Client::connect(&server, "Alpha", ALPHA);
    wall(&server, 8, STONE);
    alpha.draw(0.0, 0.0, FULL);
    let arrow = alpha.appears("arrow");
    let stuck = alpha.packet(SOON, |data: &SetEntityData| sticks(data, arrow.entity_id));
    assert!(stuck.is_some(), "the arrow sits in the wall");
    drop(alpha);
    server.shutdown().unwrap();

    let server = world.serve();
    let mut found = Vec::new();
    Client::connecting(&server, "Alpha", ALPHA, |client, payload| {
        if let Some(spawn) = read::<SpawnEntity>(payload)
            && client.kind_of(&spawn) == "arrow"
        {
            found.push(spawn.position);
        }
    });
    server.shutdown().unwrap();
    assert_eq!(found.len(), 1, "one arrow, where it was: {found:?}");
    // 0.05 before the wall (`1.21.11-projectiles`, `arrow_wall`).
    assert!((found[0][2] - 7.95).abs() < 1e-4, "{found:?}");
}

/// A newer version may keep kinds of things that this one does not know.
#[test]
fn things_of_a_newer_version_stay_in_the_file() {
    let world = World::new(GameMode::Survival);
    let strange = serde_json::json!({
        "kind": "minecraft:made_up", "position": [3.5, -60.0, 3.5], "own": {"colour": "blue"}
    });
    let file = serde_json::json!({"format": 1, "objects": [strange]});
    std::fs::write(world.dir().join(FILE), file.to_string()).unwrap();
    let server = world.serve();
    drop(Client::connect(&server, "Alpha", ALPHA));
    server.shutdown().unwrap();
    let text = std::fs::read_to_string(world.dir().join(FILE)).unwrap();
    let after: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(after["objects"], serde_json::json!([strange]));
}
