//! Advancements in a world with several players.

use mako_protocol::v774::play::clientbound::{SetExperience, SystemChat};
use mako_protocol::v774::screens::clientbound::{SelectAdvancementsTab, UpdateAdvancements};
use mako_protocol::v774::screens::serverbound::AdvancementTab;
use serde_json::json;

use super::super::advancements::Advancements;
use super::super::guests::Guest as Known;
use super::hostile_tests::{OWNER, Server, command, config};
use super::*;

const GUEST: u64 = 2;

fn with_advancements() -> ServerConfig {
    let config = config();
    let file = |parent: Option<&str>, item: &str, experience: i32| {
        let criterion = json!({
            "trigger": "minecraft:inventory_changed",
            "conditions": {"items": [{"items": item}]}
        });
        let mut file = json!({
            "criteria": {"c": criterion},
            "display": {"icon": {"id": item}, "title": "t", "description": "d"},
            "rewards": {"experience": experience}
        });
        if let Some(parent) = parent {
            file["parent"] = parent.into();
        }
        file.to_string().into_bytes()
    };
    let files = [
        ("a:root".to_owned(), file(None, "minecraft:stone", 0)),
        (
            "a:child".to_owned(),
            file(Some("a:root"), "minecraft:stick", 12),
        ),
    ];
    let all = Advancements::read(&files, &config.items, &mut |_| None);
    assert_eq!(all.len(), 2);
    ServerConfig {
        advancements: Arc::new(all),
        ..config
    }
}

/// Chat lines about advancements, updates, experience and tabs, in the order they came.
fn heard(packets: &Receiver<Vec<u8>>) -> Vec<String> {
    let name = |payload: Vec<u8>| match packet_id(&payload).unwrap() {
        SystemChat::ID => {
            let content = SystemChat::decode(&payload).unwrap().content;
            let key = content.get("translate")?.as_str()?;
            key.contains("advancement").then(|| key.to_owned())
        }
        UpdateAdvancements::ID => {
            let update = UpdateAdvancements::decode(&payload).unwrap();
            let added = update.added.iter().map(|entry| entry.id.as_str());
            let added: Vec<&str> = added.collect();
            Some(format!("{} {}", update.reset, added.join(" ")))
        }
        SetExperience::ID => {
            let total = SetExperience::decode(&payload).unwrap().total;
            (total > 0).then(|| format!("{total} points"))
        }
        SelectAdvancementsTab::ID => {
            let tab = SelectAdvancementsTab::decode(&payload).unwrap();
            Some(format!("tab {:?}", tab.id))
        }
        _ => None,
    };
    packets.try_iter().filter_map(name).collect()
}

#[test]
fn everybody_hears_of_it_and_only_the_player_gets_it() {
    const TASK: &str = "chat.type.advancement.task";
    let mut server = Server::new(with_advancements());
    let known = Known::new("Guest".into(), None);
    let guest = server.guest_known(known, GUEST, PlayerMode::Survival, true);
    server.state.tick();
    assert_eq!(heard(&server.owner), ["true "]);
    assert_eq!(heard(&guest.rx), ["true "]);

    server.send(OWNER, &command("give Guest minecraft:stone"));
    server.state.tick();
    assert_eq!(heard(&server.owner), [TASK]);
    assert_eq!(heard(&guest.rx), [TASK, "false a:root a:child"]);

    server.send(OWNER, &command("give Guest minecraft:stick"));
    server.state.tick();
    assert_eq!(heard(&server.owner), [TASK]);
    assert_eq!(heard(&guest.rx), [TASK, "12 points", "false "]);

    server.send(OWNER, &command("give Owner minecraft:stone"));
    server.state.tick();
    assert_eq!(heard(&server.owner), [TASK, "false a:root a:child"]);
    assert_eq!(heard(&guest.rx), [TASK]);

    server.state.tick();
    assert!(heard(&server.owner).is_empty() && heard(&guest.rx).is_empty());
}

#[test]
fn a_tab_is_answered_when_another_one_is_chosen() {
    let mut server = Server::new(with_advancements());
    server.state.tick();
    heard(&server.owner);
    let mut open = |id: &str| {
        server.send(OWNER, &AdvancementTab::Open(id.into()));
        server.send(OWNER, &AdvancementTab::Close);
        heard(&server.owner)
    };
    assert!(open("a:nowhere").is_empty());
    assert_eq!(open("a:root"), [r#"tab Some("a:root")"#]);
    assert!(open("a:root").is_empty());
    assert!(open("a:nowhere").is_empty());
    assert_eq!(open("a:child"), ["tab None"]);
    assert_eq!(open("a:root"), [r#"tab Some("a:root")"#]);
}

#[test]
fn without_files_nothing_is_sent() {
    let mut server = Server::new(config());
    server.send(OWNER, &command("give Owner minecraft:stone"));
    server.state.tick();
    assert!(heard(&server.owner).is_empty());
}
