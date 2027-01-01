//! Falls into plants, vines, water and lava.

use super::*;

/// The player can be a step ahead of the real one.
const A_STEP: f64 = 1.5;

#[test]
fn soft_landings_like_on_the_real_server() {
    let scenes = scenes(include_str!(
        "../../../../../mako-difftest/traces/1.21.11-hazards/landings.json"
    ));
    nothing_else(&scenes, |scene| {
        let played = scene.play();
        scene.differences(&played).or_else(|| {
            let (want, got) = (scene.ticks.last()?.state.4, played.ticks.last()?.state.4);
            ((want - got).abs() > A_STEP)
                .then(|| format!("still falls {got} blocks, the real player {want}"))
        })
    });
}
