//! Trial only: what merges without a word.

use super::hostile_tests::{OWNER, Server, command, config};
use crate::v774::rules::Rule;

#[test]
fn x7_armour_in_fire_without_fire_damage() {
    let mut found = Vec::new();
    for rule in [true, false] {
        let mut server = Server::new(config());
        server.send(OWNER, &command(&format!("gamerule fire_damage {rule}")));
        server.send(OWNER, &command("give @s leather_boots"));
        let y = server.y;
        let boots = server.session(OWNER).inventory().player_slots[36].clone();
        assert_eq!(boots.count, 1);
        let peer = server.state.peers.get_mut(&OWNER).unwrap();
        peer.session.wear_for_trial(boots);
        server.send(OWNER, &command(&format!("setblock 0 {y} 0 fire")));
        server.send(OWNER, &command(&format!("tp 0.5 {y} 0.5")));
        let mut worn = Vec::new();
        for tick in 1..=100 {
            server.state.tick();
            if tick % 20 == 0 {
                let boots = &server.session(OWNER).inventory().player_slots[8];
                worn.push(format!("tick {tick}: {} x {:?}", boots.count, boots.added));
            }
        }
        let session = server.session(OWNER);
        found.push((rule, session.vitals().health, worn));
    }
    panic!("RESULT {found:#?}");
}

#[test]
fn x8_random_tick_speed() {
    let mut server = Server::new(config());
    server.send(OWNER, &command("gamerule random_tick_speed 0"));
    panic!(
        "RESULT rule {}, what plants go by {}",
        server.state.config.rules.number(Rule::RandomTickSpeed),
        server.state.config.random_tick_speed
    );
}
