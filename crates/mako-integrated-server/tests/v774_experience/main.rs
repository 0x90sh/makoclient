//! Experience of blocks, furnaces and dead players, compared with what the real 1.21.11 server
//! gives (`traces/1.21.11-experience`, asked by `tools/server-probe/orexp.py`, run 53168766877).
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod blocks;
mod client;
mod furnace;
