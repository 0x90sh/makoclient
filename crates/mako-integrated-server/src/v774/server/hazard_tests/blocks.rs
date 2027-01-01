//! Magma, campfires, berry bushes and soul fire.

use super::*;
use crate::v774::session::PlayerMode;

const BLOCKS: &str =
    include_str!("../../../../../mako-difftest/traces/1.21.11-hazards/blocks.json");

#[test]
fn blocks_hurt_like_on_the_real_server() {
    all_like_the_real_server(&scenes(BLOCKS));
}

#[test]
fn blocks_leave_who_builds_or_looks_on_alone() {
    let scenes = scenes(BLOCKS);
    for mode in [PlayerMode::Creative, PlayerMode::Spectator] {
        for name in ["magma_walk", "campfire", "soul_fire_stand", "bush_3"] {
            let played = scenes[name].play_with(|session| session.mode_recorded(mode));
            let hits = listed(played.ticks.iter().map(|tick| &tick.hurt));
            assert_eq!(hits, [], "{name}, {mode:?}");
        }
    }
}
