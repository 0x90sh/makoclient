//! What a player shoots and throws in an own world, next to the real 1.21.11 server.
//!
//! The numbers are in `crates/mako-difftest/traces/1.21.11-thrown`, which `tools/server-probe/thrown.py`
//! asked the real server for, and in the older recordings of the real client that each test names.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod bow;
mod flight;
mod home;
mod own_world;
mod small;

use serde_json::Value;

/// One file of the answers of the real server.
fn recorded(name: &str) -> Value {
    let path = format!(
        "{}/../mako-difftest/traces/1.21.11-thrown/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}
