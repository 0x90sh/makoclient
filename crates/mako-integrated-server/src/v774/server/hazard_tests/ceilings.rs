//! Crawling, sneaking and swimming where a standing player has no room.

use super::*;

const AIR_JITTER: i32 = 4;

#[test]
fn the_head_is_where_the_pose_puts_it() {
    let scenes = scenes(include_str!(
        "../../../../../mako-difftest/traces/1.21.11-hazards/ceilings.json"
    ));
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
