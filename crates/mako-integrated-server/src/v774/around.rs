//! What the real client knows about a block state as the neighbour of another one, read off its
//! own answers (`1.21.11-block-place-around`, written by `tools/gen-around-record.py`).

use std::collections::HashMap;
use std::sync::OnceLock;

use mako_world_v774::BlockState;

const TABLE: &str = include_str!("around.txt");

/// Which columns of a wall below the state covers: north, east, south and west in the low bits.
pub(super) const POST_ALWAYS: u8 = 1 << 4;
/// The post stands unless two opposite arms are tall.
pub(super) const POST_OVER: u8 = 1 << 5;

#[derive(Default)]
struct Table {
    wall: HashMap<BlockState, u8>,
    note: HashMap<BlockState, &'static str>,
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
                        "wall" => table.wall.insert(state, bits),
                        "weak" => table.weak.insert(state, bits),
                        "strong" => table.strong.insert(state, bits),
                        "conductor" => table.conductor.insert(state, bits),
                        _ => {
                            table.note.insert(state, value);
                            None
                        }
                    };
                }
            }
        }
        table
    })
}

pub(super) fn wall_cover(above: BlockState) -> u8 {
    table().wall.get(&above).copied().unwrap_or(0)
}

/// The instrument of a note block on top of `below`.
pub(super) fn instrument(below: BlockState) -> &'static str {
    table().note.get(&below).copied().unwrap_or("harp")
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
