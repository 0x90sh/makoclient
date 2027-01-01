//! Redstone as the real 1.21.11 server plays it (`1.21.11-redstone-power`): dust, torches, lamps, levers,
//! buttons and redstone blocks, compared line by line.

use super::block_tests::{Hand, Stage};

const SCENES: &str = "1.21.11-redstone-power";

fn plays(scene: &str) {
    Stage::set(SCENES, scene).check(&[]);
}

#[test]
fn a_lever_lights_fifteen_dusts() {
    let lever = Hand::Use([-1, 4, 2]);
    Stage::set("1.21.11-block-changes", "lever_dust").check(&[(11, lever), (41, lever)]);
}

#[test]
fn dust_tells_its_neighbours_in_the_order_of_its_place() {
    for scene in [
        "dust_order_near",
        "dust_order_west",
        "dust_order_height",
        "dust_order_far",
    ] {
        plays(scene);
    }
}

#[test]
fn dust_between_two_sources_has_the_stronger_one() {
    plays("dust_two_sources");
}

#[test]
fn dust_climbs_up_everything_but_comes_down_only_solid_blocks() {
    plays("dust_stairs");
}

#[test]
fn a_solid_block_over_dust_cuts_it() {
    plays("dust_roof");
}

#[test]
fn dust_powers_the_sides_it_reaches() {
    plays("dust_sides");
}

#[test]
fn dust_takes_the_shape_of_what_is_beside_it() {
    plays("dust_shapes");
    plays("dust_diagonals");
}

#[test]
fn a_click_makes_a_cross_of_a_dot() {
    let click = Hand::Use([0, 4, 2]);
    Stage::set(SCENES, "dust_click").check(&[(11, click), (27, click)]);
}

#[test]
fn a_field_of_dust_goes_out_step_by_step() {
    plays("dust_big_8");
}

#[test]
fn power_goes_through_solid_blocks() {
    plays("through_stone");
}

#[test]
fn every_source_powers_its_sides() {
    plays("sides_weak");
    plays("sides_strong");
}

#[test]
fn a_torch_goes_out_and_comes_back() {
    plays("torch_pulses");
}

#[test]
fn a_torch_that_switches_too_often_burns_out() {
    plays("torch_burn_out");
}

#[test]
fn a_lamp_goes_out_four_ticks_later() {
    plays("lamp_pulses");
}

#[test]
fn what_a_source_powered_hears_that_it_is_gone() {
    plays("sources_gone");
}

/// What `/setblock strict` puts down is like a block of an old world, which nobody ever told anything.
#[test]
fn what_got_stuck_in_an_old_world_comes_right_when_something_beside_it_changes() {
    plays("old_worlds");
    plays("dust_lies");
}

#[test]
fn a_ring_a_latch_and_a_ladder_of_torches_work() {
    plays("circuits");
}

/// Blocks and changes drawn by chance.
#[test]
fn dust_among_any_blocks_is_right() {
    for scene in [
        "dust_by_chance_0",
        "dust_by_chance_1",
        "dust_by_chance_2",
        "dust_by_chance_3",
    ] {
        plays(scene);
    }
}
