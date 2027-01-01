//! Trial only.

use mako_protocol::Packet;
use mako_protocol::v774::entities::serverbound::ContainerClick;
use mako_protocol::v774::play::clientbound::{Commands, SystemChat};
use mako_protocol::v774::play::serverbound::{ClientCommand, MovePlayerPos};

use super::hostile_tests::{OWNER, Server, command, config};
use crate::v774::guests::Guest;
use crate::v774::session::PlayerMode;

fn run(server: &mut Server, typed: &str) {
    server.send(OWNER, &command(typed));
}

fn held(server: &Server) -> i32 {
    let inventory = server.session(OWNER).inventory();
    let slots: i32 = inventory.player_slots.iter().map(|slot| slot.count).sum();
    slots + inventory.cursor.count
}

fn lying(server: &Server) -> i32 {
    server.state.items.iter().map(|item| item.stack.count).sum()
}

fn die_and_switch(before: &str, after: &str) -> String {
    let mut server = Server::new(config());
    run(&mut server, before);
    run(&mut server, "give @s stone 64");
    run(&mut server, "xp set @s 12 levels");
    let had = server.session(OWNER).experience_total();
    run(&mut server, "kill @s");
    server.state.tick();
    let orbs = server.state.mobs.orb_count();
    let (fell, dead_xp) = (lying(&server), server.session(OWNER).experience_total());
    run(&mut server, after);
    server.send(OWNER, &ClientCommand { action: 0 });
    format!(
        "{before} -> {after}: had {had} points, dead {dead_xp}, orbs {orbs}, items fell {fell}, \
         after: points {}, held {}",
        server.session(OWNER).experience_total(),
        held(&server)
    )
}

#[test]
fn x1_rule_changes_while_dead() {
    let (on, off) = (
        "gamerule keep_inventory true",
        "gamerule keep_inventory false",
    );
    let all = [(on, on), (on, off), (off, on), (off, off)];
    let found = all.map(|(a, b)| die_and_switch(a, b));
    panic!("RESULT {found:#?}");
}

#[test]
fn x2_full_inventory_and_cursor() {
    let mut server = Server::new(config());
    run(&mut server, "gamerule keep_inventory true");
    for _ in 0..36 {
        run(&mut server, "give @s stone 64");
    }
    let pick_up = ContainerClick {
        container_id: 0,
        state_id: server.session(OWNER).inventory().player_state_id,
        slot: 36,
        button: 0,
        mode: 0,
        changed_slots: Vec::new(),
        cursor: None,
    };
    server.send(OWNER, &pick_up);
    run(&mut server, "give @s stone 64");
    let before = held(&server) + lying(&server);
    run(&mut server, "kill @s");
    panic!(
        "RESULT before {before}, held {}, lying {}",
        held(&server),
        lying(&server)
    );
}

#[test]
fn x3_trailing_space_and_who_hears() {
    let mut server = Server::new(config());
    let with = server.guest_known(
        Guest::new("With".into(), None),
        2,
        PlayerMode::Survival,
        true,
    );
    let without = server.guest_known(
        Guest::new("Without".into(), None),
        3,
        PlayerMode::Survival,
        false,
    );
    let lines = |came: Vec<Vec<u8>>| -> Vec<String> {
        came.iter()
            .filter_map(|payload| SystemChat::decode(payload).ok())
            .map(|line| format!("{:?}", line.content))
            .collect()
    };
    server.owner.try_iter().for_each(drop);
    run(&mut server, "gamerule keep_inventory ");
    let space = lines(server.owner.try_iter().collect());
    let heard = with.rx.try_iter().chain(without.rx.try_iter()).count();
    run(&mut server, "gamerule pvp false");
    let one: Vec<_> = with.rx.try_iter().collect();
    let none = lines(without.rx.try_iter().collect());
    let bytes: usize = one.iter().map(Vec::len).sum();
    panic!(
        "RESULT space {space:?}\nothers then {heard}\nwith {bytes} bytes {:?}\nwithout {none:?}",
        lines(one)
    );
}

#[test]
fn x4_falls_over_a_change() {
    let mut found = Vec::new();
    for (start, switch) in [(false, true), (true, false)] {
        let mut server = Server::new(config());
        run(&mut server, &format!("gamerule fall_damage {start}"));
        let y = f64::from(server.y);
        run(&mut server, &format!("tp 0.5 {} 0.5", y + 20.0));
        for down in 1..=20 {
            if down == 10 {
                run(&mut server, &format!("gamerule fall_damage {switch}"));
            }
            let flags = u8::from(down == 20);
            let y = y + 20.0 - f64::from(down);
            server.send(
                OWNER,
                &MovePlayerPos {
                    x: 0.5,
                    y,
                    z: 0.5,
                    flags,
                },
            );
        }
        let vitals = server.session(OWNER).vitals();
        found.push((start, switch, vitals.health, vitals.fall_distance));
    }
    panic!("RESULT {found:?}");
}

#[test]
fn x5_size_of_the_command_tree() {
    let tree = super::commands::tree(true);
    let nodes = tree.nodes.len();
    let bytes = Packet::encode(&tree).map(|payload| payload.len()).unwrap();
    let _: &Commands = &tree;
    panic!("RESULT {nodes} nodes, {bytes} bytes");
}
