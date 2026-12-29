//! What a note block plays over each block (`data/instruments.txt`), as the real client shows it
//! when one is placed there (`1.21.11-block-place-probe`; `placed_joins_1211.rs` checks every state).

use std::sync::OnceLock;

use rustc_hash::FxHashMap;

/// The instrument of a note block over the block called `short_name`.
pub fn instrument_over(short_name: &str) -> &'static str {
    static TABLE: OnceLock<FxHashMap<&'static str, &'static str>> = OnceLock::new();
    let table = TABLE.get_or_init(|| {
        include_str!("../data/instruments.txt")
            .lines()
            .filter_map(|line| line.split_once(' '))
            .flat_map(|(instrument, blocks)| blocks.split(' ').map(move |name| (name, instrument)))
            .collect()
    });
    table.get(short_name).copied().unwrap_or("harp")
}
