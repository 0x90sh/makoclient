//! The rules about the player: what is lost with a life, what hurts and heals, what clients hear.

use mako_integrated_server::v774::EntityIds;
use mako_protocol::v774::entities::clientbound::{EntityEvent, UpdateAttributes};
use mako_protocol::v774::hud::clientbound::{DamageEvent, PlayerCombatKill};
use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::play::clientbound as play_cb;
use mako_protocol::v774::play::serverbound as play_sb;
use mako_protocol::v774::slot::clientbound::ContainerSetContent;

use crate::harness::*;

/// Falls down this far and lands on the floor.
fn fall(client: &Client, height: i32) -> Vec<Vec<u8>> {
    client.run(&format!("tp 0.5 {} 0.5", FLOOR + height));
    for down in 1..=height {
        client.send(&play_sb::MovePlayerPos {
            x: 0.5,
            y: f64::from(FLOOR + height - down),
            z: 0.5,
            flags: u8::from(down == height),
        });
    }
    client.answers()
}

const DEATH: &str = "death.attack.genericKill";

fn respawn(client: &Client) -> Vec<Vec<u8>> {
    client.send(&play_sb::ClientCommand { action: 0 });
    client.answers()
}

/// What the player holds in the last inventory that came.
fn carried(came: &[Vec<u8>]) -> i32 {
    let contents = all::<ContainerSetContent>(came);
    let last = contents.last().expect("no inventory came");
    last.items.iter().map(|slot| slot.count).sum()
}

#[test]
fn keep_inventory_keeps_items_and_experience_through_a_death() {
    for (rule, kept) in [
        ("keep_inventory false", false),
        ("keep_inventory true", true),
    ] {
        with_rules(&[rule], |_, client| {
            client.run("give @s stone 64");
            client.run("give @s diamond 3");
            client.run("xp set @s 12 levels");
            // So far away that nobody gets the orbs after the respawn.
            client.run("tp 40.5 -60 40.5");
            let mut came = client.run("kill @s");
            came.extend(client.wait(0.3));
            let ids = EntityIds::default();
            let fallen = (
                came_in(&came, ids.item),
                came_in(&came, ids.experience_orb) > 0,
            );
            let came = respawn(client);
            let level = all::<play_cb::SetExperience>(&came).last().unwrap().level;
            let now = (fallen, carried(&came), level);
            // Recorded: nothing at all lies around, and the twelve levels are still there.
            let real = if kept {
                ((0, false), 67, 12)
            } else {
                ((2, true), 0, 0)
            };
            assert_eq!(now, real, "{rule}");
        });
    }
}

#[test]
fn death_messages_can_be_silenced() {
    for (rule, shown) in [
        ("show_death_messages true", true),
        ("show_death_messages false", false),
    ] {
        with_rules(&[rule], |_, client| {
            let came = client.run("kill @s");
            let said = chat(&came).iter().any(|line| line.contains(DEATH));
            let screen = all::<PlayerCombatKill>(&came).pop().expect("no death");
            let screen = plain(&screen.message);
            assert_eq!((said, screen.contains(DEATH)), (shown, shown), "{rule}");
            // Recorded: an empty text.
            assert!(
                shown || screen == plain(&Nbt::String(String::new())),
                "{screen}"
            );
        });
    }
}

fn health(came: &[Vec<u8>]) -> Option<f32> {
    all::<play_cb::SetHealth>(came).last().map(|now| now.health)
}

#[test]
fn nobody_heals_without_natural_health_regeneration() {
    for (rule, heals) in [
        ("natural_health_regeneration true", true),
        ("natural_health_regeneration false", false),
    ] {
        // Recorded in both: what Peaceful gives by itself goes by this rule too.
        for difficulty in ["easy", "peaceful"] {
            with_rules(&[rule], |_, client| {
                client.run(&format!("difficulty {difficulty}"));
                let hurt = health(&fall(client, 10)).expect("the fall hurt nobody");
                assert!(hurt < 20.0);
                let later = health(&client.wait(3.0)).unwrap_or(hurt);
                assert_eq!(later > hurt, heals, "{rule} {difficulty}: {hurt} {later}");
            });
        }
    }
}

/// Recorded for all four: no damage and no Damage Event.
#[test]
fn falls_hurt_only_with_fall_damage() {
    for (rule, hurts) in [("fall_damage true", true), ("fall_damage false", false)] {
        with_rules(&[rule], |_, client| {
            let came = fall(client, 10);
            assert_eq!(harmed(&came), hurts, "{rule}");
        });
    }
}

fn harmed(came: &[Vec<u8>]) -> bool {
    !all::<DamageEvent>(came).is_empty() || health(came).is_some_and(|health| health < 20.0)
}

/// Stands in a block for some time.
fn stand_in(rule: &str, block: &str, seconds: f32) -> Vec<Vec<u8>> {
    with_rules(&[rule], |_, client| {
        client.run(&format!("fill 0 {FLOOR} 0 0 {} 0 {block}", FLOOR + 2));
        client.run(&format!("tp 0.5 {FLOOR} 0.5"));
        client.wait(seconds)
    })
}

#[test]
fn fire_hurts_only_with_fire_damage() {
    for (rule, hurts) in [("fire_damage true", true), ("fire_damage false", false)] {
        assert_eq!(harmed(&stand_in(rule, "fire", 3.0)), hurts, "{rule}");
    }
}

#[test]
fn cold_hurts_only_with_freeze_damage() {
    for (rule, hurts) in [("freeze_damage true", true), ("freeze_damage false", false)] {
        let came = stand_in(rule, "powder_snow", 10.0);
        assert_eq!(harmed(&came), hurts, "{rule}");
        // Recorded: without the rule nobody even begins to freeze, so nobody gets slower.
        let slowed = !all::<UpdateAttributes>(&came).is_empty();
        assert_eq!(slowed, hurts, "{rule}");
    }
}

#[test]
fn water_hurts_only_with_drowning_damage() {
    for (rule, hurts) in [
        ("drowning_damage true", true),
        ("drowning_damage false", false),
    ] {
        let came = stand_in(rule, "water", 18.0);
        assert_eq!(harmed(&came), hurts, "{rule}");
    }
}

const IMMEDIATE_RESPAWN: u8 = 11;
const LIMITED_CRAFTING: u8 = 12;
const REDUCED_DEBUG: i8 = 22;
const FULL_DEBUG: i8 = 23;

/// Everybody is told at once, and who comes later with the first packet.
#[test]
fn clients_hear_about_the_rules_they_need() {
    with_rules(&[], |server, client| {
        let other = Client::join(server, "Other", 8);
        let events = |came: &[Vec<u8>]| -> Vec<(u8, f32)> {
            let events = all::<play_cb::GameEvent>(came);
            events.iter().map(|e| (e.reason, e.value)).collect()
        };
        for (rule, reason) in [
            ("immediate_respawn", IMMEDIATE_RESPAWN),
            ("limited_crafting", LIMITED_CRAFTING),
        ] {
            for (value, sent) in [("true", 1.0), ("false", 0.0)] {
                let mine = client.run(&format!("gamerule {rule} {value}"));
                assert_eq!(events(&mine), [(reason, sent)], "{rule} {value}");
                assert_eq!(events(&other.answers()), [(reason, sent)], "{rule} {value}");
                // Recorded: also when nothing changes.
                let again = client.run(&format!("gamerule {rule} {value}"));
                assert_eq!(events(&again), [(reason, sent)], "{rule} {value}");
                other.answers();
            }
        }
        for (value, status) in [("true", REDUCED_DEBUG), ("false", FULL_DEBUG)] {
            let mine = client.run(&format!("gamerule reduced_debug_info {value}"));
            for (came, who) in [(mine, client), (other.answers(), &other)] {
                let own = all::<play_cb::Login>(&who.joined)[0].entity_id;
                let told: Vec<(i32, i8)> = all::<EntityEvent>(&came)
                    .iter()
                    .map(|event| (event.entity_id, event.status))
                    .collect();
                assert_eq!(told, [(own, status)], "{value}");
            }
        }
        let login = |client: &Client| {
            let login = all::<play_cb::Login>(&client.joined).remove(0);
            (
                login.respawn_screen,
                login.reduced_debug_info,
                login.limited_crafting,
            )
        };
        assert_eq!(login(&other), (true, false, false));
        for rule in [
            "immediate_respawn",
            "reduced_debug_info",
            "limited_crafting",
        ] {
            client.run(&format!("gamerule {rule} true"));
        }
        let late = Client::join(server, "Late", 9);
        assert_eq!(login(&late), (false, true, true));
    });
}
