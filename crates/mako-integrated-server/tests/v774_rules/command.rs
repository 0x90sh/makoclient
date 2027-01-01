//! `/gamerule` itself, and how the rules are kept with the world.

use std::path::Path;

use mako_integrated_server::GameMode;
use mako_protocol::packet::Packet;
use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::play::clientbound as play_cb;
use serde_json::Value;

use crate::harness::*;

fn recorded() -> Value {
    let traces = concat!(env!("CARGO_MANIFEST_DIR"), "/../mako-difftest/traces");
    let path = Path::new(traces).join("1.21.11-game-rules/commands.json");
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

/// Every rule asked, changed, asked again and put back, and every refusal.
#[test]
fn gamerule_answers_like_the_real_server() {
    let recorded = recorded();
    // The script had set these two before it began to write down.
    let before = ["spawn_mobs false", "keep_inventory true"];
    let wrong = with_rules(&before, |_, client| {
        let rows = recorded["answers"].as_array().unwrap();
        assert!(rows.len() > 250);
        rows.iter()
            .filter_map(|row| {
                let typed = row["typed"].as_str().unwrap();
                let real: Vec<String> = row["lines"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|line| plain(&content(line.as_str().unwrap())))
                    .collect();
                let ours = chat(&client.run(typed));
                (ours != real).then(|| format!("/{typed}\n  ours {ours:?}\n  real {real:?}"))
            })
            .collect::<Vec<_>>()
    });
    let shown = &wrong[..wrong.len().min(5)];
    assert!(
        wrong.is_empty(),
        "{} wrong answers, the first:\n{}",
        wrong.len(),
        shown.join("\n")
    );
}

/// The content of a recorded System Chat packet.
fn content(hex: &str) -> Nbt {
    let mut payload = vec![u8::try_from(play_cb::SystemChat::ID).unwrap()];
    payload.extend(
        (0..hex.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap()),
    );
    play_cb::SystemChat::decode(&payload).unwrap().content
}

/// The rules in the command tree, with and without `minecraft:`, as the command report has them.
#[test]
fn the_command_tree_has_every_rule() {
    with_rules(&[], |_, client| {
        let tree = all::<play_cb::Commands>(&client.joined).pop().unwrap();
        let node = |index: i32| &tree.nodes[usize::try_from(index).unwrap()];
        let children = |index: i32| node(index).children.iter().copied();
        let gamerule = children(tree.root)
            .find(|index| node(*index).name.as_deref() == Some("gamerule"))
            .expect("no gamerule in the tree");
        let mut names: Vec<&str> = children(gamerule)
            .map(|index| node(index).name.as_deref().unwrap())
            .collect();
        names.sort_unstable();
        let recorded = recorded();
        let rules = recorded["rules"].as_object().unwrap();
        let mut real: Vec<String> = rules
            .keys()
            .flat_map(|name| [name.clone(), format!("minecraft:{name}")])
            .collect();
        real.sort_unstable();
        assert_eq!(names, real);
    });
}

#[test]
fn rules_are_kept_with_the_world() {
    let world = World::new(GameMode::Survival);
    let server = world.open();
    let client = Client::join(&server, NAME, UUID);
    client.run("gamerule keep_inventory true");
    client.run("gamerule random_tick_speed 7");
    // Put back: as in a new world.
    client.run("gamerule pvp false");
    client.run("gamerule pvp true");
    drop(client);
    server.shutdown().unwrap();

    let server = world.open();
    let client = Client::join(&server, NAME, UUID);
    for (rule, value) in [
        ("keep_inventory", "true"),
        ("random_tick_speed", "7"),
        ("pvp", "true"),
        ("immediate_respawn", "false"),
    ] {
        let said = chat(&client.run(&format!("gamerule {rule}")));
        assert!(
            said.len() == 1 && said[0].contains("gamerule.query") && said[0].contains(value),
            "{rule}: {said:?}"
        );
    }
    server.shutdown().unwrap();
    let rules = serde_json::json!({"keep_inventory": true, "random_tick_speed": 7});
    assert_eq!(world.read_meta()["rules"], rules);
}

/// A world file somebody edited or a newer Mako wrote: what makes no sense counts as not written,
/// what is unknown stays in the file.
#[test]
fn odd_rules_in_the_file_harm_nothing() {
    let world = World::new(GameMode::Survival);
    let mut meta = world.read_meta();
    meta["rules"] = serde_json::json!({
        "keep_inventory": "yes",
        "pvp": 1,
        "random_tick_speed": -4,
        "max_snow_accumulation_height": 9,
        "respawn_radius": 99_999_999_999_i64,
        "mob_griefing": false,
        "rule_of_tomorrow": {"a": [1]},
    });
    std::fs::write(world.meta(), serde_json::to_vec(&meta).unwrap()).unwrap();
    let server = world.open();
    let client = Client::join(&server, NAME, UUID);
    for (rule, value) in [
        ("keep_inventory", "false"),
        ("pvp", "true"),
        ("random_tick_speed", "3"),
        ("max_snow_accumulation_height", "1"),
        ("respawn_radius", "10"),
        ("mob_griefing", "false"),
    ] {
        let said = chat(&client.run(&format!("gamerule {rule}")));
        assert!(
            said.len() == 1 && said[0].contains("gamerule.query") && said[0].contains(value),
            "{rule}: {said:?}"
        );
    }
    server.shutdown().unwrap();
    let rules = serde_json::json!({"mob_griefing": false, "rule_of_tomorrow": {"a": [1]}});
    assert_eq!(world.read_meta()["rules"], rules);
}

/// A world of today's release has no rules in its file; it plays by those of a new world and its
/// file gets none until somebody changes one.
#[test]
fn a_world_from_before_the_rules_opens_as_it_was() {
    let world = World::new(GameMode::Survival);
    let mut meta = world.read_meta();
    meta.as_object_mut().unwrap().remove("rules");
    meta["time_of_day"] = 30_000.into();
    std::fs::write(world.meta(), serde_json::to_vec(&meta).unwrap()).unwrap();
    let server = world.open();
    let client = Client::join(&server, NAME, UUID);
    client.run("seed");
    server.shutdown().unwrap();
    let after = world.read_meta();
    assert!(after.get("rules").is_none());
    assert_eq!(after["format"], meta["format"]);
    assert!(after["time_of_day"].as_i64().unwrap() >= 30_000);
}

#[test]
fn without_feedback_only_refusals_are_answered() {
    with_rules(&["send_command_feedback false"], |_, client| {
        assert!(chat(&client.run("time query gametime")).is_empty());
        assert!(chat(&client.run("gamerule pvp")).is_empty());
        assert_eq!(chat(&client.run("gamerule nothing")).len(), 2);
    });
}

#[test]
fn one_command_changes_as_many_blocks_as_the_rule_allows() {
    with_rules(&["max_block_modifications 8"], |_, client| {
        let nine = chat(&client.run("fill 3 -60 3 5 -60 5 stone"));
        assert!(nine[0].contains("commands.fill.toobig"), "{nine:?}");
        assert!(nine[0].contains('8') && nine[0].contains('9'), "{nine:?}");
        let eight = chat(&client.run("fill 3 -60 3 4 -59 4 stone"));
        assert!(eight[0].contains("commands.fill.success"), "{eight:?}");
        // No limit for one block.
        client.run("gamerule max_block_modifications 1");
        let one = chat(&client.run("setblock 6 -60 6 stone"));
        assert!(one[0].contains("commands.setblock.success"), "{one:?}");
    });
}

/// The one who typed gets the plain answer; others who may use commands get it grey and italic
/// with the name in front, and only when something was changed (29 commands in run 53175092314).
#[test]
fn others_with_commands_hear_what_was_changed() {
    with_rules(&[], |server, client| {
        let other = Client::join(server, "Other", 8);
        for (typed, heard) in [
            ("gamerule pvp false", true),
            ("gamerule pvp", false),
            ("weather clear", true),
            ("time set 1000", true),
            ("time query gametime", false),
            ("give @s stone", true),
            ("gamemode survival", false),
            ("gamemode creative", true),
            ("difficulty", false),
            ("difficulty hard", true),
            ("difficulty hard", false),
            ("setblock 3 -60 3 stone", true),
            ("setblock 3 -60 3 stone", false),
            ("seed", false),
            ("gamerule nothing", false),
        ] {
            client.run(typed);
            let lines = chat(&other.answers());
            assert_eq!(lines.len(), usize::from(heard), "/{typed}: {lines:?}");
            for line in lines {
                let parts = ["chat.type.admin", "gray", "italic", NAME];
                assert!(parts.iter().all(|part| line.contains(part)), "{line}");
            }
        }
        client.run("gamerule send_command_feedback false");
        client.run("gamerule pvp true");
        assert!(chat(&other.answers()).is_empty());
    });
}
