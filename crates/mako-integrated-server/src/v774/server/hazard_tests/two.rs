//! Two dangers in one tick.

use super::*;

const POINTS: i32 = 40;

/// The second danger kills: its name, the items and the experience must not get lost.
#[test]
fn a_second_danger_in_the_same_tick_kills_like_the_first() {
    let scenes = scenes(include_str!(
        "../../../../../mako-difftest/traces/1.21.11-hazards/two.json"
    ));
    nothing_else(&scenes, |scene| {
        let mut played = scene.play_with(|session| {
            let out = &mut Output::default();
            session.add_experience(POINTS, out).unwrap();
            session.carry_recorded("minecraft:stone", 5);
        });
        if let Some(different) = scene.differences(&played) {
            return Some(different);
        }
        scene.death()?;
        let state = &mut played.server.state;
        let session = &state.peers[&OWNER].session;
        let mut slots = session.inventory().player_slots.iter();
        (slots.any(|slot| !slot.is_empty()) || state.items.len() != 1)
            .then(|| "the items were not dropped".to_string())
    });
}
