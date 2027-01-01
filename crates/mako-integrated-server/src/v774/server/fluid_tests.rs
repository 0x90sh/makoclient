//! Water and lava as they run on the real server (`1.21.11-fluids`, run 53186308512, and the four scenes of
//! `1.21.11-block-changes`), line by line: every cell, every waiting tick and every level event in its order.

use super::block_tests::Stage;

const FIRST: &str = "1.21.11-block-changes";
const FLUIDS: &str = "1.21.11-fluids";

/// Left out on both sides: what washed blocks drop, because some of it is chance (`spec-D1.md` has the tables), and
/// asks for lava that already waits. The real server asks some of them with 120 ticks by chance, and nothing
/// comes of it, because the first ask counts.
fn counts(line: &str) -> bool {
    !line.contains(" spawn ") && !(line.contains(" flowing_lava ") && line.ends_with(" waits"))
}

fn same(folder: &str, scene: &str) {
    Stage::set(folder, scene).check_lines(&[], counts);
}

#[test]
fn water_runs_seven_far_on_flat_ground_and_dries_up() {
    same(FIRST, "water_flat");
}

#[test]
fn water_runs_over_an_edge_and_falls() {
    same(FIRST, "water_edge");
}

#[test]
fn water_looks_for_an_edge_four_steps_away() {
    same(FLUIDS, "water_look");
}

#[test]
fn falling_water_spreads_where_it_lands() {
    same(FLUIDS, "water_falls");
}

#[test]
fn water_runs_out_of_blocks_that_hold_it() {
    same(FLUIDS, "waterlogged");
}

#[test]
fn a_dam_breaks_and_filled_water_runs() {
    same(FLUIDS, "fills");
}

#[test]
fn water_nobody_touched_stays_where_it_is() {
    same(FLUIDS, "at_rest");
}

#[test]
fn lava_runs_three_far_on_flat_ground_and_dries_up() {
    same(FIRST, "lava_flat");
}

#[test]
fn lava_runs_over_an_edge_and_falls() {
    same(FIRST, "lava_edge");
}

#[test]
fn lava_looks_for_an_edge_two_steps_away() {
    same(FLUIDS, "lava_look");
}

#[test]
fn falling_lava_spreads_where_it_lands() {
    same(FLUIDS, "lava_falls");
}

#[test]
fn lava_rises_to_a_new_source() {
    same(FLUIDS, "lava_rises");
}

#[test]
fn water_washes_things_away() {
    same(FLUIDS, "water_washes");
}

#[test]
fn lava_burns_things_away() {
    same(FLUIDS, "lava_washes");
}

#[test]
fn water_and_lava_make_stone() {
    same(FLUIDS, "meet");
}

#[test]
fn water_comes_before_blue_ice_by_its_side() {
    same(FLUIDS, "meet_more");
}

#[test]
fn two_sources_of_water_make_a_third() {
    same(FLUIDS, "water_sources");
}

#[test]
fn two_sources_of_lava_make_none() {
    same(FLUIDS, "lava_sources");
}

#[test]
fn what_lies_in_a_pit_decides_whether_water_runs_there() {
    same(FLUIDS, "water_edges");
}

#[test]
fn what_lies_in_a_pit_decides_whether_lava_runs_there() {
    same(FLUIDS, "lava_edges");
}

#[test]
fn the_game_rules_decide_about_new_sources() {
    same(FLUIDS, "water_rule");
    same(FLUIDS, "lava_rule");
}
