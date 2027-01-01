//! Pistons as the real 1.21.11 server moves them (`1.21.11-redstone-pistons`).

use super::block_tests::Stage;

const SCENES: &str = "1.21.11-redstone-pistons";

fn plays(scene: &str) {
    Stage::set(SCENES, scene).check(&[]);
}

#[test]
fn a_piston_feels_power_beside_and_above_it() {
    plays("near_up");
    plays("near_north");
    plays("near_down");
}

#[test]
fn short_pulses_leave_a_block_behind() {
    plays("pulses");
}

#[test]
fn twelve_blocks_go_along() {
    plays("push_limit");
}

#[test]
fn slime_and_honey_take_blocks_along() {
    plays("sticky_blocks");
    plays("slime_order");
}

#[test]
fn head_and_piston_go_together() {
    plays("parts_gone");
}

#[test]
fn moved_power_works_where_it_arrives() {
    plays("together");
}

#[test]
fn a_door_of_two_by_two_opens() {
    plays("piston_door");
}

#[test]
fn a_piston_feels_power_through_a_block() {
    plays("through_stone_pistons");
}

#[test]
fn pistons_of_an_old_world_come_right() {
    plays("stale_pistons");
}

#[test]
fn what_chance_put_before_a_piston_moves_too() {
    plays("pistons_by_chance_0");
    plays("pistons_by_chance_1");
    plays("pistons_by_chance_2");
    plays("pistons_by_chance_3");
}
