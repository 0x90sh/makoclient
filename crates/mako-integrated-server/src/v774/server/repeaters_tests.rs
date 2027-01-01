//! Repeaters and comparators as the real 1.21.11 server plays them (`1.21.11-redstone-repeaters`).

use super::block_tests::Stage;

const SCENES: &str = "1.21.11-redstone-repeaters";

fn plays(scene: &str) {
    Stage::set(SCENES, scene).check(&[]);
}

#[test]
fn a_repeater_passes_pulses_on_after_its_delay() {
    plays("repeater_pulses");
}

#[test]
fn a_repeater_is_locked_from_the_side() {
    plays("repeater_lock");
}

#[test]
fn what_points_into_a_diode_goes_first() {
    plays("priorities");
}

#[test]
fn a_comparator_compares_and_subtracts() {
    plays("comparator_sums");
}

#[test]
fn only_some_blocks_count_at_the_side() {
    plays("comparator_inputs");
}

#[test]
fn a_comparator_follows_its_input() {
    plays("comparator_times");
}

#[test]
fn comparators_around_a_block_are_told_in_order() {
    plays("comparators_around");
}

#[test]
fn a_comparator_that_subtracts_itself_ticks() {
    plays("comparator_clock");
}

#[test]
fn rings_of_repeaters_keep_going() {
    plays("repeater_clocks");
}

#[test]
fn diodes_power_through_solid_blocks() {
    plays("through_stone_diodes");
}

#[test]
fn blocks_are_read_by_their_state() {
    plays("reading_times");
}

#[test]
fn a_diode_that_goes_tells_what_it_powered() {
    plays("diodes_gone");
}

#[test]
fn diodes_of_an_old_world_come_right() {
    plays("stale_diodes");
}

#[test]
fn what_chance_put_together_works_too() {
    plays("diodes_by_chance_0");
    plays("diodes_by_chance_1");
    plays("diodes_by_chance_2");
    plays("diodes_by_chance_3");
}
