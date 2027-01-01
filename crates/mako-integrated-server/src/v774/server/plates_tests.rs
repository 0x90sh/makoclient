//! Pressure plates and tripwire as on the real 1.21.11 server (`1.21.11-redstone-plates`).

use super::block_tests::Stage;

const SCENES: &str = "1.21.11-redstone-plates";

fn plays(scene: &str) {
    Stage::set(SCENES, scene).check(&[]);
}

#[test]
fn a_pressed_plate_that_goes_tells_what_it_powered() {
    plays("plates_gone");
}

#[test]
fn strings_join_hooks() {
    plays("strings_by_chance_0");
    plays("strings_by_chance_1");
    plays("strings_by_chance_2");
}
