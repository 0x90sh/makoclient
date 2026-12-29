//! What the real client knows about a block state as the neighbour of another one, read off its
//! own answers (`1.21.11-block-place-around`, written by `tools/gen-around-record.py`).

use std::collections::HashMap;
use std::sync::OnceLock;

use mako_world_v774::BlockState;

const TABLE: &str = include_str!("around.txt");

#[derive(Default)]
struct Table {
    weak: HashMap<BlockState, u8>,
    strong: HashMap<BlockState, u8>,
    conductor: HashMap<BlockState, u8>,
}

fn table() -> &'static Table {
    static LOADED: OnceLock<Table> = OnceLock::new();
    LOADED.get_or_init(|| {
        let mut table = Table::default();
        for line in TABLE.lines() {
            let mut fields = line.split(' ');
            let (Some(kind), Some(value), Some(ranges)) =
                (fields.next(), fields.next(), fields.next())
            else {
                continue;
            };
            for range in ranges.split(',') {
                let (first, last) = range.split_once('-').unwrap_or((range, range));
                let (Ok(first), Ok(last)) = (first.parse::<u32>(), last.parse::<u32>()) else {
                    continue;
                };
                for state in first..=last {
                    let bits = value.parse().unwrap_or(0);
                    match kind {
                        "weak" => table.weak.insert(state, bits),
                        "strong" => table.strong.insert(state, bits),
                        _ => table.conductor.insert(state, bits),
                    };
                }
            }
        }
        table
    })
}

/// The sides, as bits of the direction from the powered block to `state`, on which it powers.
pub(super) fn weak_power(state: BlockState) -> u8 {
    table().weak.get(&state).copied().unwrap_or(0)
}

/// Like [`weak_power`], for a solid block that then powers its own neighbours.
pub(super) fn strong_power(state: BlockState) -> u8 {
    table().strong.get(&state).copied().unwrap_or(0)
}

pub(super) fn conducts(state: BlockState) -> bool {
    table().conductor.contains_key(&state)
}
