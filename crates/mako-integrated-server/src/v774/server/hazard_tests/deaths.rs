//! What a death is called.

use super::*;

#[test]
fn a_death_has_the_name_the_real_server_gives_it() {
    all_like_the_real_server(&scenes(include_str!(
        "../../../../../mako-difftest/traces/1.21.11-hazards/deaths.json"
    )));
}
