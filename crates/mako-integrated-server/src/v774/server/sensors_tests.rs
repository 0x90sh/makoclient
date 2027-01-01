//! Observers, targets, bulbs, note blocks and bells as on the real 1.21.11 server (`1.21.11-redstone-sensors`).

use super::block_tests::Stage;

const SCENES: &str = "1.21.11-redstone-sensors";

fn plays(scene: &str) {
    Stage::set(SCENES, scene).check(&[]);
}

#[test]
fn an_observer_gives_a_pulse_for_a_change() {
    plays("observer_sees");
    plays("observer_ways");
}

#[test]
fn bulbs_notes_and_bells_answer_a_new_signal() {
    plays("bulbs_notes_bells");
    plays("through_stone_more");
}

#[test]
fn an_observer_counts_beside_a_comparator_and_not_beside_a_repeater() {
    plays("sensors_beside");
}

#[test]
fn what_a_sensor_powered_hears_that_it_is_gone() {
    plays("sensors_gone");
}

#[test]
fn a_daylight_detector_follows_time_and_weather() {
    plays("daylight_clear");
    plays("daylight_rain");
    plays("daylight_thunder");
}
