//! Anvils and stalactites that come down on a player.

use super::*;

fn like_the_real_server(stalactites: bool) {
    let mut scenes = scenes(include_str!(
        "../../../../../mako-difftest/traces/1.21.11-hazards/falling.json"
    ));
    scenes.retain(|name, _| name.starts_with("stalactite") == stalactites);
    all_like_the_real_server(&scenes);
}

#[test]
fn a_falling_anvil_hurts_like_on_the_real_server() {
    like_the_real_server(false);
}

#[test]
fn a_falling_stalactite_hurts_like_on_the_real_server() {
    like_the_real_server(true);
}
