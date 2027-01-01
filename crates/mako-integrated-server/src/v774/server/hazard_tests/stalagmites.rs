//! Falls onto the tip of a pointed dripstone.

use super::*;

#[test]
fn a_stalagmite_makes_a_fall_worse_like_on_the_real_server() {
    all_like_the_real_server(&scenes(include_str!(
        "../../../../../mako-difftest/traces/1.21.11-hazards/stalagmites.json"
    )));
}
