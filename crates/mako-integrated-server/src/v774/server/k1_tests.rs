//! Trial only: how long one command may hold the world.

use std::time::Instant;

use super::hostile_tests::{OWNER, Server, command, config};
use crate::v774::rules::Rule;

#[test]
fn x9_a_large_fill() {
    let mut server = Server::new(config());
    for _ in 0..200 {
        server.state.tick();
    }
    let big = command("gamerule max_block_modifications 2147483647");
    server.send(OWNER, &big);
    let mut found = Vec::new();
    for (side, top, block) in [(32, 0, "stone"), (64, 60, "dirt"), (64, 319, "stone")] {
        let y = server.y;
        let half = side / 2;
        let typed = format!("fill -{half} {y} -{half} {half} {top} {half} {block}");
        let blocks = i64::from(side + 1).pow(2) * i64::from(top - y + 1);
        server.owner.try_iter().for_each(drop);
        let begun = Instant::now();
        server.send(OWNER, &command(&typed));
        let took = begun.elapsed();
        let sent: usize = server.owner.try_iter().map(|payload| payload.len()).sum();
        found.push(format!(
            "{blocks} blocks: {took:?}, {sent} bytes to each player"
        ));
    }
    assert_eq!(
        server
            .state
            .config
            .rules
            .number(Rule::MaxBlockModifications),
        i32::MAX
    );
    panic!("RESULT {found:#?}");
}
