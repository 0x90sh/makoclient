//! What a death is called.

use super::*;

/// A frozen player is hurt in every 40th tick of its life, and the recording does not say how old the
/// real one was. The hit in tick 157 of `die_frozen` does: this, or a multiple of 40 more.
const AGE: u64 = 2;

#[test]
fn a_death_has_the_name_the_real_server_gives_it() {
    let scenes = scenes(include_str!(
        "../../../../../mako-difftest/traces/1.21.11-hazards/deaths.json"
    ));
    nothing_else(&scenes, |scene| {
        scene.differences(&scene.play_with(|session| session.age_recorded(AGE)))
    });
}
