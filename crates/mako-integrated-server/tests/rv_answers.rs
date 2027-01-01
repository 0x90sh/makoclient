//! Throwaway: which wrong rules the recorded clicks notice.
use std::panic::{AssertUnwindSafe, catch_unwind};

#[path = "../../mako-difftest/tests/block_answers_1211.rs"]
mod answers;

use answers::own_clicks::{OwnWorld, differences};

fn tries(what: impl FnOnce() -> Result<String, String>) -> String {
    match catch_unwind(AssertUnwindSafe(what)) {
        Ok(Ok(fine)) => fine,
        Ok(Err(wrong)) => wrong,
        Err(_) => "RED (panic)".into(),
    }
}

fn clicks(text: &str) -> Result<String, String> {
    let own = &mut OwnWorld::new().map_err(|e| e.to_string())?;
    let (_, wrong) = differences(own, text).map_err(|e| format!("RED {e}"))?;
    if wrong.is_empty() {
        Ok("green".into())
    } else {
        Err(format!("RED {}", wrong.len()))
    }
}

fn test(run: fn() -> answers::own_clicks::Result) -> Result<String, String> {
    run()
        .map(|()| "green".into())
        .map_err(|e| format!("RED {e}"))
}

#[test]
fn rv_wrong_rules() {
    for n in 0..=30 {
        mako_physics_v774::rv::set(n);
        println!(
            "WRONG {n}: answers {} | stone {} | drops {} | tools {} | lighting {} | buckets {}",
            tries(|| clicks(include_str!(
                "../../mako-difftest/traces/1.21.11-block-answers/clicks.jsonl"
            ))),
            tries(|| test(answers::no_stone_goes_onto_a_block_that_takes_the_click)),
            tries(|| test(answers::berries_and_combs_drop_as_on_a_real_server)),
            tries(|| clicks(include_str!(
                "../../mako-difftest/traces/1.21.11-tools-on-blocks/clicks.jsonl"
            ))),
            tries(|| clicks(include_str!(
                "../../mako-difftest/traces/1.21.11-lighting/clicks.jsonl"
            ))),
            tries(|| clicks(include_str!(
                "../../mako-difftest/traces/1.21.11-buckets/clicks.jsonl"
            ))),
        );
    }
    mako_physics_v774::rv::set(0);
    panic!("only to see the lines");
}

/// Clicks of the raw recording that the record leaves out; only on the reviewer's computer.
#[test]
fn rv_left_out() {
    let Ok(file) = std::env::var("RV_CLICKS") else {
        return;
    };
    let text = std::fs::read_to_string(file).unwrap();
    let (clicks, wrong) = differences(&mut OwnWorld::new().unwrap(), &text).unwrap();
    println!("LEFT {clicks} clicks, {} differ", wrong.len());
    for line in wrong {
        println!("DIFF {line}");
    }
}
