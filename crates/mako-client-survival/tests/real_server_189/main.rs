//! Blocks of 1.8.9 that change by themselves, against the answers of a real server. The records are in
//! `crates/mako-difftest/traces/1.8.9-block-ticks`; `tools/server-probe/ticks189.py` asked for them.
#![allow(clippy::unwrap_used)]

mod common;
mod growth;
mod melting;
mod redstone;
mod supports;
