//! Doors, trapdoors and fence gates follow power as on the real 1.21.11 server (`1.21.11-redstone-openers`).

use super::block_tests::Stage;

const SCENES: &str = "1.21.11-redstone-openers";

fn plays(scene: &str) {
    Stage::set(SCENES, scene).check(&[]);
}

#[test]
fn every_kind_opens_and_shuts_with_power() {
    plays("all_openers");
}

#[test]
fn power_counts_from_every_side() {
    plays("door_sides");
}

#[test]
fn what_a_hand_did_stays_until_the_power_changes() {
    plays("door_steps");
}

#[test]
fn a_pulse_of_one_tick_opens_and_shuts() {
    plays("door_pulses");
}

#[test]
fn two_doors_open_together() {
    plays("double_door");
}

#[test]
fn a_door_feels_power_through_a_block() {
    plays("through_stone_doors");
}
