//! Crawling, sneaking and swimming where a standing player has no room.

use super::*;

const AIR_JITTER: i32 = 4;

const CEILINGS: &str =
    include_str!("../../../../../mako-difftest/traces/1.21.11-hazards/ceilings.json");

#[test]
fn the_head_is_where_the_pose_puts_it() {
    let scenes = scenes(CEILINGS);
    all_like_the_real_server(&scenes);
    nothing_else(&scenes, |scene| {
        let (want, got) = (
            scene.ticks.last()?.state.3,
            scene.play().ticks.last()?.state.3,
        );
        (want.abs_diff(got) > AIR_JITTER.unsigned_abs())
            .then(|| format!("air {got}, the real server {want}"))
    });
}

/// Whoever saved the world while crawling, also with a version that knew no poses here.
#[test]
fn who_joins_in_a_gap_is_not_hurt() {
    let played = scenes(CEILINGS)["crawl"].play_with(Session::join_recorded);
    let hits = listed(played.ticks.iter().map(|tick| &tick.hurt));
    assert_eq!(hits, []);
}
