//! What blocks drop: the answers of the real 1.21.11 server (`traces/1.21.11-drops`, asked with
//! `tools/loot-oracle`, GitHub run 53174534727). Here only that they are whole.

#![allow(clippy::unwrap_used)]

mod game_blocks;

use std::collections::BTreeSet;
use std::path::PathBuf;

fn read(name: &str) -> String {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("traces/1.21.11-drops");
    std::fs::read_to_string(dir.join(name)).unwrap()
}

/// Every block is there but the two other airs, every state exists, and the results of a line add up to its samples.
#[test]
fn the_real_server_answered_for_every_block() {
    let blocks = game_blocks::game().unwrap().registry;
    let mut asked = BTreeSet::new();
    for line in ["blocks.txt", "own.txt"].map(read).join("").lines() {
        if line.starts_with('#') {
            continue;
        }
        let fields: Vec<&str> = line.split('\t').collect();
        let [names, states, _, _, samples, results] = fields[..] else {
            panic!("{line}");
        };
        let samples: u32 = samples.parse().unwrap();
        let times = results
            .split('|')
            .map(|result| match result.rsplit_once('*') {
                Some((_, times)) => times.parse().unwrap(),
                None => samples,
            });
        assert_eq!(times.sum::<u32>(), samples, "{line}");
        for name in names.split(' ') {
            let state = blocks.default_state(&format!("minecraft:{name}")).unwrap();
            for given in states.split(';') {
                let pairs = given.split(',').filter_map(|part| part.split_once('='));
                for (key, value) in pairs {
                    let known = blocks.with_property(state, key, value).is_some();
                    assert!(known, "{name}[{given}]");
                }
            }
            asked.insert(name.to_string());
        }
    }
    for state in 0..blocks.state_count() as u32 {
        if let Some(name) = blocks.short_name(state)
            && !blocks.is_air(state)
        {
            assert!(asked.contains(name), "{name}");
        }
    }
}
