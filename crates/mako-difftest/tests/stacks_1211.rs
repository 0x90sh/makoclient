use mako_physics::stack_offsets;
use serde_json::Value;

#[test]
fn the_copies_of_a_stack_sit_where_the_real_client_draws_them() {
    let stacks: Vec<Value> =
        serde_json::from_str(include_str!("../traces/1.21.11-draws-stacks/offsets.json")).unwrap();
    assert!(stacks.len() >= 15);
    for stack in &stacks {
        let real = stack["from_first"].as_array().unwrap();
        let flat = stack["flat"].as_bool().unwrap().then_some(1.5 / 32.0);
        let ours = stack_offsets(real.len(), stack["id"].as_i64().unwrap() as i32, flat);
        for (copy, real) in real.iter().enumerate() {
            for axis in 0..3 {
                let ours = f64::from(ours[copy][axis] - ours[0][axis]);
                let real = real[axis].as_f64().unwrap();
                assert!(
                    (ours - real).abs() < 1e-4,
                    "{} copy {copy} axis {axis}: {ours} {real}",
                    stack["item"]
                );
            }
        }
    }
}
