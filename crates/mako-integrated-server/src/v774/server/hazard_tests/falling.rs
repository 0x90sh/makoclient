//! Anvils and stalactites that come down on a player.

use mako_protocol::v774::slot::DataComponent;

use super::*;

const FALLING: &str =
    include_str!("../../../../../mako-difftest/traces/1.21.11-hazards/falling.json");

fn like_the_real_server(stalactites: bool) {
    let mut scenes = scenes(FALLING);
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

/// An anvil that took 10 points cost the helmet 3 and every other piece 1 in the real game (Oracle
/// traces runs 53171237045, 53178633340 and 53182082653).
#[test]
fn a_helmet_wears_more_than_the_rest_by_an_anvil() {
    let played = scenes(FALLING)["anvil_iron"].play();
    let slots = &played.server.state.peers[&OWNER]
        .session
        .inventory()
        .player_slots;
    let worn = [5, 6, 7, 8].map(|slot: usize| slots[slot].added.clone());
    assert_eq!(
        worn,
        [3, 1, 1, 1].map(|cost| vec![DataComponent::Damage(cost)])
    );
}
