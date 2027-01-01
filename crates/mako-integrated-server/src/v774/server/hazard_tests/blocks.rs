//! Magma, campfires, berry bushes and soul fire.

use super::*;

#[test]
fn blocks_hurt_like_on_the_real_server() {
    all_like_the_real_server(&scenes(include_str!(
        "../../../../../mako-difftest/traces/1.21.11-hazards/blocks.json"
    )));
}
