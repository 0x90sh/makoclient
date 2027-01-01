//! What moving costs.

use super::*;

/// Four points of exhaustion become one of saturation or food.
const ROUND: f32 = 4.0;
/// A step more or less: a sprinting jump aside, none costs more.
const A_STEP: f32 = 0.06;

#[test]
fn moving_exhausts_like_on_the_real_server() {
    nothing_else(
        &scenes(include_str!(
            "../../../../../mako-difftest/traces/1.21.11-hazards/hunger.json"
        )),
        |scene| {
            let (want, got) = (
                scene.ticks.last()?.state.1,
                scene.play().ticks.last()?.state.1,
            );
            let apart = (want - got).rem_euclid(ROUND);
            (apart.min(ROUND - apart) > A_STEP)
                .then(|| format!("exhaustion {got}, the real server {want}"))
        },
    );
}
