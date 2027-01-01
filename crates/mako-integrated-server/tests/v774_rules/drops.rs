//! What falls out of blocks and mobs, and what mobs may break.

use mako_integrated_server::GameMode;
use mako_integrated_server::v774::{
    EntityIds, ItemPatch, SavedContainerV774, SavedItemV774, SavedSlotV774, write_containers,
};
use mako_protocol::v774::hud::clientbound::DamageEvent;
use mako_protocol::v774::play::clientbound as play_cb;

use crate::harness::*;

fn health(came: &[Vec<u8>]) -> Option<f32> {
    all::<play_cb::SetHealth>(came).last().map(|now| now.health)
}

fn harmed(came: &[Vec<u8>]) -> bool {
    !all::<DamageEvent>(came).is_empty() || health(came).is_some_and(|health| health < 20.0)
}

/// How many stacks come to lie around when these commands run.
fn dropped(rule: &str, commands: &[&str]) -> usize {
    with_rules(&[rule], |_, client| {
        let mut came = Vec::new();
        for command in commands {
            came.extend(client.run(command));
        }
        came.extend(client.wait(1.5));
        came_in(&came, EntityIds::default().item)
    })
}

#[test]
fn broken_blocks_drop_only_with_block_drops() {
    let stone = ["setblock 3 -60 3 stone", "setblock 3 -60 3 air destroy"];
    assert_eq!(dropped("block_drops true", &stone), 1);
    assert_eq!(dropped("block_drops false", &stone), 0);
    let filled = [
        "fill 3 -60 3 4 -60 3 stone",
        "fill 3 -60 3 4 -60 3 air destroy",
    ];
    assert_eq!(dropped("block_drops true", &filled), 2);
    assert_eq!(dropped("block_drops false", &filled), 0);
}

/// Recorded: the chest itself is a block's drop, the diamonds in it are not.
#[test]
fn what_a_chest_holds_drops_without_block_drops() {
    for (rule, stacks) in [("block_drops true", 2), ("block_drops false", 1)] {
        let world = World::new(GameMode::Survival);
        let dir = world.meta().parent().unwrap().to_owned();
        let server = world.open();
        Client::join(&server, NAME, UUID).run("setblock 3 -60 3 chest");
        server.shutdown().unwrap();
        let diamonds = SavedSlotV774 {
            slot: 0,
            stack: SavedItemV774 {
                item: "minecraft:diamond".into(),
                count: 5,
                patch: ItemPatch::default(),
            },
        };
        let chest = SavedContainerV774 {
            position: [3, FLOOR, 3],
            items: vec![diamonds],
            furnace: None,
        };
        write_containers(&dir, &[chest]).unwrap();
        let server = world.open();
        let client = Client::join(&server, NAME, UUID);
        client.run(&format!("gamerule {rule}"));
        let mut came = client.run("setblock 3 -60 3 air destroy");
        came.extend(client.wait(0.3));
        assert_eq!(came_in(&came, EntityIds::default().item), stacks, "{rule}");
        server.shutdown().unwrap();
    }
}

/// Recorded: sand that cannot stay on a torch is what an entity drops, not a block.
#[test]
fn sand_on_a_torch_drops_with_entity_drops() {
    let sand = ["setblock 3 -60 3 torch", "setblock 3 -56 3 sand"];
    assert_eq!(dropped("entity_drops true", &sand), 1);
    assert_eq!(dropped("block_drops false", &sand), 1);
    assert_eq!(dropped("entity_drops false", &sand), 0);
}

#[test]
fn killed_mobs_drop_only_with_mob_drops() {
    let cow = ["summon cow 3 -60 3", "kill @e[type=cow]"];
    assert!(dropped("mob_drops true", &cow) > 0);
    assert_eq!(dropped("mob_drops false", &cow), 0);
}

/// A creeper blows up between dirt and the player: how many blocks are gone, how many stacks lie
/// around, and whether the player was hurt.
fn blown_up(rule: &str) -> (usize, usize, bool) {
    with_rules(&[rule], |_, client| {
        client.run("fill 2 -61 -2 6 -61 2 dirt");
        client.run("tp 0.5 -60 0.5");
        client.run("summon creeper 2.5 -60 0.5");
        let mut came = Vec::new();
        for _ in 0..40 {
            came.extend(client.wait(0.25));
            if !all::<play_cb::Explosion>(&came).is_empty() {
                break;
            }
        }
        came.extend(client.wait(0.3));
        assert!(!all::<play_cb::Explosion>(&came).is_empty(), "no blast");
        let sections = all::<play_cb::SectionBlocksUpdate>(&came);
        let gone = all::<play_cb::BlockUpdate>(&came).len()
            + sections.iter().map(|s| s.records.len()).sum::<usize>();
        let stacks = came_in(&came, EntityIds::default().item);
        (gone, stacks, harmed(&came))
    })
}

#[test]
fn a_creeper_breaks_blocks_only_with_mob_griefing() {
    let (gone, _, hurt) = blown_up("mob_griefing true");
    assert!(gone > 0 && hurt);
    assert_eq!(blown_up("mob_griefing false"), (0, 0, true));
}

/// Recorded over 12 blasts each: a third of the broken blocks drops, or every one of them.
#[test]
fn a_blast_drops_everything_without_drop_decay() {
    let (gone, stacks, _) = blown_up("mob_explosion_drop_decay true");
    assert!(
        gone > 40 && stacks * 10 < gone * 6,
        "{stacks} of {gone} with decay"
    );
    let (gone, stacks, _) = blown_up("mob_explosion_drop_decay false");
    assert!(
        gone > 40 && stacks * 10 > gone * 9,
        "{stacks} of {gone} without decay"
    );
    assert_eq!(blown_up("block_drops false").1, 0);
}
