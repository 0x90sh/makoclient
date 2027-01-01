//! Bow, crossbow and arrows that stay.

use std::time::Duration;

use mako_integrated_server::GameMode;
use mako_integrated_server::v774::{LocalServer, read_player};
use mako_protocol::v774::entities::clientbound::{RemoveEntities, SpawnEntity};
use mako_protocol::v774::hud::clientbound::{DamageEvent, TakeItemEntity};
use mako_protocol::v774::metadata::EntityDataValue;
use mako_protocol::v774::metadata::clientbound::SetEntityData;

use crate::home::sticks;
use crate::own_world::{
    ALPHA, BETA, Carried, Client, FLOOR, SOON, STONE, TICK, WAIT, alone, read, shared, wall,
    with_mode,
};
use crate::recorded;

const FULL: Duration = Duration::from_millis(1300);
const FLAGS: u8 = 8;
const CRITICAL: i8 = 1;
const BOW: Carried<'static> = &[(0, "minecraft:bow", 1), (1, "minecraft:arrow", 8)];

fn speed(spawn: &SpawnEntity) -> f64 {
    spawn.velocity.0.iter().map(|v| v * v).sum::<f64>().sqrt()
}

/// Whether the data of `id` that follows its spawn says that it is critical.
fn is_critical(client: &Client, id: i32) -> bool {
    let flags = client.packet(TICK * 4, |data: &SetEntityData| {
        data.entity_id == id
            && data
                .entries
                .iter()
                .any(|entry| entry.index == FLAGS && entry.value == EntityDataValue::Byte(CRITICAL))
    });
    flags.is_some()
}

#[test]
fn a_fully_drawn_bow_shoots_a_critical_arrow() {
    let real = &recorded("bow")["full"];
    let (world, server, client) = alone(BOW);
    client.draw(0.0, 0.0, FULL);
    let arrow = client.appears("arrow");
    let speed = speed(&arrow);
    let (least, most) = (real[0].as_f64().unwrap(), real[1].as_f64().unwrap());
    assert!(
        (least - 0.03..=most + 0.03).contains(&speed),
        "{speed}, the real ones fly at {least} to {most}"
    );
    assert_eq!(arrow.data, client.id);
    assert!(is_critical(&client, arrow.entity_id));
    drop(client);
    server.shutdown().unwrap();
    let saved = read_player(&world.dir(), ALPHA).unwrap().unwrap();
    let arrows = saved
        .inventory
        .iter()
        .find(|slot| slot.stack.item == "minecraft:arrow");
    assert_eq!(arrows.map(|slot| slot.stack.count), Some(7));
}

#[test]
fn a_half_drawn_bow_shoots_a_slower_arrow() {
    let (_world, server, client) = alone(BOW);
    client.draw(0.0, 0.0, TICK * 10);
    let arrow = client.appears("arrow");
    // Between 7 and 14 ticks, in case the machine is busy.
    let by_ticks = &recorded("bow")["speed_by_ticks"];
    let at = |ticks: usize| by_ticks[ticks].as_f64().unwrap();
    let speed = speed(&arrow);
    assert!(
        (at(7) * 0.97..=at(14) * 1.03).contains(&speed),
        "{speed} after about ten ticks"
    );
    assert!(!is_critical(&client, arrow.entity_id));
    server.shutdown().unwrap();
}

#[test]
fn a_bow_without_arrows_shoots_nothing() {
    let (_world, server, client) = alone(&[(0, "minecraft:bow", 1)]);
    client.draw(0.0, 0.0, FULL);
    let arrow = client.packet(TICK * 10, |spawn: &SpawnEntity| {
        client.kind_of(spawn) == "arrow"
    });
    assert!(arrow.is_none());
    server.shutdown().unwrap();
}

fn shoot_into_wall(server: &LocalServer, client: &Client) -> i32 {
    wall(server, 4, STONE);
    client.draw(0.0, 0.0, FULL);
    let arrow = client.appears("arrow").entity_id;
    let stuck = client.packet(SOON, |data: &SetEntityData| sticks(data, arrow));
    assert!(stuck.is_some(), "the arrow sits in the wall");
    arrow
}

#[test]
fn who_shot_an_arrow_can_take_it_back() {
    let (world, server, client) = alone(BOW);
    let arrow = shoot_into_wall(&server, &client);
    // It shakes for a moment before it can be taken.
    std::thread::sleep(TICK * 10);
    client.stand([0.5, f64::from(FLOOR), 3.5]);
    let taken: TakeItemEntity = client
        .packet(WAIT, |taken: &TakeItemEntity| taken.item_entity_id == arrow)
        .expect("the arrow is taken");
    assert_eq!((taken.collector_id, taken.amount), (client.id, 1));
    let gone = |packet: &RemoveEntities| packet.entity_ids.contains(&arrow);
    assert!(client.packet(SOON, gone).is_some());
    drop(client);
    server.shutdown().unwrap();
    let saved = read_player(&world.dir(), ALPHA).unwrap().unwrap();
    let arrows = saved
        .inventory
        .iter()
        .filter(|slot| slot.stack.item == "minecraft:arrow");
    assert_eq!(arrows.map(|slot| slot.stack.count).sum::<i64>(), 8);
}

#[test]
fn an_arrow_shot_in_creative_mode_gives_nobody_in_survival_one() {
    let (_world, server, client) = with_mode(GameMode::Creative, BOW);
    let arrow = shoot_into_wall(&server, &client);
    client.command("gamemode survival");
    std::thread::sleep(TICK * 10);
    client.stand([0.5, f64::from(FLOOR), 3.5]);
    let taken = client.packet(TICK * 20, |taken: &TakeItemEntity| {
        taken.item_entity_id == arrow
    });
    assert!(taken.is_none());
    server.shutdown().unwrap();
}

#[test]
fn an_arrow_hurts_a_mob_in_its_way() {
    let (_world, server, client) = alone(BOW);
    // The bow is drawn before the cow comes, so that it has no time to walk away.
    client.use_item(0.0, 12.0);
    std::thread::sleep(FULL);
    client.command("summon cow 0.5 -60 4.5");
    let cow = client
        .appears_at("cow", [0.5, f64::from(FLOOR), 4.5])
        .entity_id;
    client.release();
    let arrow = client.appears("arrow").entity_id;
    let mut gone = false;
    let hurt = client.find(SOON, |payload| {
        gone |=
            read::<RemoveEntities>(payload).is_some_and(|gone| gone.entity_ids.contains(&arrow));
        read::<DamageEvent>(payload).filter(|hurt| hurt.entity_id == cow)
    });
    let hurt = hurt.expect("the cow is hit");
    assert_eq!(hurt.source_cause_id, Some(client.id), "by the one who shot");
    assert_eq!(hurt.source_direct_id, Some(arrow), "with the arrow");
    server.shutdown().unwrap();
}

#[test]
fn an_arrow_hurts_another_player() {
    let (_world, server, client) = shared(BOW);
    let other = Client::connect(&server, "Beta", BETA);
    other.stand([0.5, f64::from(FLOOR), 6.5]);
    client.draw(0.0, 5.0, FULL);
    let arrow = client.appears("arrow").entity_id;
    let hurt = other.packet(SOON, |hurt: &DamageEvent| hurt.entity_id == other.id);
    let hurt = hurt.expect("the other player is hit");
    assert_eq!(hurt.source_cause_id, Some(client.id));
    assert_eq!(hurt.source_direct_id, Some(arrow));
    server.shutdown().unwrap();
}

#[test]
fn a_crossbow_is_loaded_first_and_shoots_with_the_next_click() {
    let (_world, server, client) =
        alone(&[(0, "minecraft:crossbow", 1), (1, "minecraft:arrow", 8)]);
    client.draw(0.0, 0.0, Duration::from_millis(1700));
    let early = client.packet(TICK * 6, |spawn: &SpawnEntity| {
        client.kind_of(spawn) == "arrow"
    });
    assert!(early.is_none(), "loading shoots nothing");
    client.use_item(0.0, 0.0);
    let arrow = client.appears("arrow");
    let real = &recorded("bow")["crossbow"];
    let (least, most) = (real[0].as_f64().unwrap(), real[1].as_f64().unwrap());
    let speed = speed(&arrow);
    assert!(
        (least - 0.03..=most + 0.03).contains(&speed),
        "{speed}, the real ones fly at {least} to {most}"
    );
    server.shutdown().unwrap();
}

#[test]
fn an_arrow_of_a_skeleton_stays_where_it_lands() {
    let (_world, server, client) = alone(&[]);
    client.command("time set midnight");
    client.command("summon skeleton 0.5 -60 9.5");
    let skeleton = client
        .appears_at("skeleton", [0.5, f64::from(FLOOR), 9.5])
        .entity_id;
    let arrow = client.packet(WAIT, |spawn: &SpawnEntity| client.kind_of(spawn) == "arrow");
    let arrow = arrow.expect("the skeleton shoots");
    assert_eq!(arrow.data, skeleton);
    client.stand([5.5, f64::from(FLOOR), 0.5]);
    let arrow = arrow.entity_id;
    let stuck = client.packet(Duration::from_secs(3), |data: &SetEntityData| {
        sticks(data, arrow)
    });
    assert!(stuck.is_some(), "the arrow sits in the ground");
    let gone = |packet: &RemoveEntities| packet.entity_ids.contains(&arrow);
    assert!(client.packet(Duration::from_secs(2), gone).is_none());
    server.shutdown().unwrap();
}
