//! View bobbing of 1.21.11 against the real client: the walk phase (`walkDist`, `walkDistO`) and the
//! bob amount (`bob`, `oBob`) the camera and the hand read, recorded every tick by `tools/oracle-1211`
//! with the scenario flag `hand` (`scenarios/1.21.11-hand-bob`: walking, sprinting, jumping, sneaking,
//! walking into a wall and through water). The model gets the same facts our player gives it (how far
//! the player moved in the tick, its horizontal speed after it, on ground, swimming).

use std::error::Error;
use std::fs;
use std::path::Path;

use mako_client_v774::v774_bob::{BobTick, ViewBob};
use serde_json::Value;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const SET: &str = "1.21.11-hand-bob";

fn f32_of(v: &Value) -> Result<f32> {
    Ok(f32::from_bits(u32::from_str_radix(
        v.as_str().ok_or("expected hex float")?,
        16,
    )?))
}

fn f64_of(v: &Value) -> Result<f64> {
    Ok(f64::from_bits(u64::from_str_radix(
        v.as_str().ok_or("expected hex double")?,
        16,
    )?))
}

struct Report {
    ticks: usize,
    moving: usize,
    worst_phase: f32,
    worst_amount: f32,
    problems: Vec<String>,
}

fn replay(name: &str) -> Result<Report> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("traces")
        .join(SET)
        .join(format!("{name}.json"));
    let trace: Value = serde_json::from_str(&fs::read_to_string(&path)?)?;
    let ticks = trace["ticks"].as_array().ok_or("ticks")?;
    let mut report = Report {
        ticks: 0,
        moving: 0,
        worst_phase: 0.0,
        worst_amount: 0.0,
        problems: Vec::new(),
    };
    let mut bob: Option<ViewBob> = None;
    let mut previous = [0.0f64; 2];
    let mut speed = 0.0f64;
    let mut on_ground = true;
    let mut swimming = false;
    for (i, tick) in ticks.iter().enumerate() {
        let hand = &tick["hand"];
        let walked = f32_of(&hand["walk_dist"])?;
        let amount = f32_of(&hand["bob"])?;
        let x = f64_of(&tick["x"])?;
        let z = f64_of(&tick["z"])?;
        let Some(model) = bob.as_mut() else {
            bob = Some(ViewBob::started_at(walked, amount));
            previous = [x, z];
            speed = f64_of(&tick["motion_x"])?.hypot(f64_of(&tick["motion_z"])?);
            on_ground = tick["on_ground"].as_bool().ok_or("on_ground")?;
            swimming = tick["pose"].as_str() == Some("SWIMMING");
            continue;
        };
        let mx = f64_of(&tick["motion_x"])?;
        let mz = f64_of(&tick["motion_z"])?;
        let moved = (x - previous[0]).hypot(z - previous[1]);
        previous = [x, z];
        model.tick(BobTick {
            moved,
            speed,
            on_ground,
            swimming,
            dead: false,
            riding: false,
        });
        // The real client reads the motion, the ground flag and the pose the tick started with (the
        // previous tick's end).
        speed = mx.hypot(mz);
        on_ground = tick["on_ground"].as_bool().ok_or("on_ground")?;
        swimming = tick["pose"].as_str() == Some("SWIMMING");
        let ours = model.sample(0.0);
        let real_amount_before = f32_of(&hand["bob_o"])?;
        let sample_end = model.sample(1.0);
        let dp = (ours.walked - walked).abs();
        let da = (sample_end.amount - amount)
            .abs()
            .max((ours.amount - real_amount_before).abs());
        report.ticks += 1;
        if moved > 1e-9 {
            report.moving += 1;
        }
        report.worst_phase = report.worst_phase.max(dp);
        report.worst_amount = report.worst_amount.max(da);
        // Wading in flowing water the real client's start-of-tick motion also holds the
        // flow's push, which the recorded end-of-tick motion lacks: 2e-2 there, exact elsewhere.
        let slack = if name == "04_water" { 2e-2 } else { 0.0 };
        if dp > 0.0 || da > slack {
            report.problems.push(format!(
                "{name} tick {i}: phase ours {} real {walked}, amount ours {} real {amount}, previous amount real {real_amount_before}",
                ours.walked, sample_end.amount
            ));
        }
    }
    Ok(report)
}

#[test]
fn walk_phase_and_bob_amount_match_the_real_client() -> Result {
    let mut all = Vec::new();
    let mut moving = 0;
    for name in ["01_walk", "02_jump_sneak", "03_wall", "04_water"] {
        let r = replay(name)?;
        eprintln!(
            "{name}: {} ticks ({} moving), worst phase {:e}, worst amount {:e}",
            r.ticks, r.moving, r.worst_phase, r.worst_amount
        );
        moving += r.moving;
        all.extend(r.problems);
    }
    assert!(moving > 150, "only {moving} moving ticks");
    assert!(
        all.is_empty(),
        "{} differences, first:\n{}",
        all.len(),
        all.iter().take(8).cloned().collect::<Vec<_>>().join("\n")
    );
    Ok(())
}
