//! Game rules of an own world against the real 1.21.11 server (`tools/server-probe/rules.py`,
//! recordings in `mako-difftest/traces/1.21.11-game-rules`). One file for each group of rules.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod command;
mod drops;
mod harness;
mod player;
mod world;
