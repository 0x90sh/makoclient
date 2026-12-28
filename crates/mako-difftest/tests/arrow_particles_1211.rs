//! The particles a flying or stuck arrow leaves in the real 1.21.11 client
//! (`traces/1.21.11-arrow-particles`, scenarios in `scenarios/1.21.11-arrow-particles`).
//!
//! The oracle recorded every particle with its age and the arrow's entity data. The rules our
//! client follows (`projectiles::arrow_trails`) must give the same count of new particles every
//! tick: two effect particles in the air, one on every fifth tick it sits stuck, from the first, none for a plain arrow; four crit particles a tick while a critical arrow flies; the
//! effect particles take the arrow's colour and sit inside its 0.5 box.

use std::error::Error;
use std::fs;
use std::path::Path;

use mako_client_v774::v774_effects::Effects;
use serde_json::Value;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn double(v: &Value) -> Result<f64> {
    let bits = u64::from_str_radix(v.as_str().ok_or("hex")?, 16)?;
    Ok(f64::from_bits(bits))
}

#[test]
fn tipped_and_critical_arrows_leave_the_recorded_particles() -> Result {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("traces/1.21.11-arrow-particles");
    let mut files: Vec<_> = fs::read_dir(dir)?.filter_map(|e| e.ok()).collect();
    files.sort_by_key(|e| e.file_name());
    let (mut tipped_ticks, mut stuck_particles, mut crit_ticks, mut rings) = (0, 0, 0, 0);
    for file in files {
        let name = file.file_name().to_string_lossy().into_owned();
        let trace: Value = serde_json::from_str(&fs::read_to_string(file.path())?)?;
        for tick in trace["ticks"].as_array().ok_or("ticks")? {
            let at = tick["tick"].as_i64().ok_or("tick")?;
            for arrow in tick["projectiles"].as_array().ok_or("projectiles")? {
                let data = &arrow["data"];
                let colour = data.get("11").and_then(Value::as_str);
                let stuck = data.get("10").is_some();
                // Ticks the client itself has had the arrow in the ground: it may have stopped
                // its own flight before the server's flag arrives.
                let ground_time = arrow["ground_time"].as_i64().ok_or("ground_time")?;
                let crit = data.get("8").and_then(Value::as_str) == Some("1");
                let new_effects: Vec<&Value> = tick["particles"]
                    .as_array()
                    .ok_or("particles")?
                    .iter()
                    .filter(|p| {
                        p["age"] == 0
                            && p["class"]
                                .as_str()
                                .is_some_and(|c| c.ends_with("SpellParticle"))
                    })
                    .collect();
                let expected = match (colour, stuck) {
                    (None, _) | (Some("-1"), _) => 0,
                    (Some(_), false) => 2,
                    (Some(_), true) => usize::from(ground_time >= 0 && ground_time % 5 == 0),
                };
                // Particles of other things in the scene (a splash, a fall) are not arrows': only
                // the scenes with one arrow and no other effect are counted.
                if !name.contains("water") && !name.contains("entity") && !name.contains("spectral")
                {
                    assert_eq!(
                        new_effects.len(),
                        expected,
                        "{name} tick {at} (in ground {ground_time})"
                    );
                }
                if name.contains("spectral") {
                    assert_eq!(new_effects.len(), usize::from(!stuck), "{name} tick {at}");
                    for ring in new_effects.iter() {
                        for axis in ["x", "y", "z"] {
                            let away = ring[axis].as_f64().ok_or(axis)? - double(&arrow[axis])?;
                            assert!(away.abs() < 1e-6, "{name} tick {at}: {away}");
                        }
                        rings += 1;
                    }
                }
                if colour.is_some() && !stuck && expected == 2 && new_effects.len() == 2 {
                    tipped_ticks += 1;
                    let (x, y, z) = (
                        double(&arrow["x"])?,
                        double(&arrow["y"])?,
                        double(&arrow["z"])?,
                    );
                    for p in new_effects {
                        let (px, py, pz) = (
                            p["x"].as_f64().ok_or("x")?,
                            p["y"].as_f64().ok_or("y")?,
                            p["z"].as_f64().ok_or("z")?,
                        );
                        assert!(
                            (px - x).abs() <= 0.25 && (pz - z).abs() <= 0.25,
                            "{name} {at}"
                        );
                        assert!((0.0..=0.5).contains(&(py - y)), "{name} {at}");
                    }
                }
                if stuck && expected == 1 && !name.contains("water") && !name.contains("entity") {
                    stuck_particles += 1;
                }
                if crit && !stuck {
                    let crits = tick["particles"]
                        .as_array()
                        .ok_or("particles")?
                        .iter()
                        .filter(|p| {
                            p["age"] == 1
                                && p["class"]
                                    .as_str()
                                    .is_some_and(|c| c.ends_with("CritParticle"))
                        })
                        .count();
                    // Four a tick, as long as the scene shows no other crit.
                    if !name.contains("entity") && !name.contains("water") {
                        assert_eq!(crits, 4, "{name} tick {at}");
                        crit_ticks += 1;
                    }
                }
            }
        }
    }
    assert_eq!(rings, 8);
    assert!(tipped_ticks > 30 && stuck_particles > 10 && crit_ticks > 10);
    Ok(())
}

/// How far four crits in a row lie beside the even line through them, on each axis: the arrow's
/// own way is even, so only their random speed is left. Two of the four places are free, hence the
/// root of two.
fn beside_the_line(mut four: [[f64; 3]; 4]) -> [[f64; 4]; 3] {
    four.sort_by(|a, b| a[2].total_cmp(&b[2]));
    [0, 1, 2].map(|axis| {
        let at = four.map(|p| p[axis]);
        let mean = at.iter().sum::<f64>() / 4.0;
        let slope = (3.0 * (at[3] - at[0]) + at[2] - at[1]) / 10.0;
        [0, 1, 2, 3].map(|i| (at[i] - mean - slope * (i as f64 - 1.5)) * f64::sqrt(2.0))
    })
}

#[test]
fn the_crits_of_an_arrow_spread_like_the_recorded_ones() -> Result {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("traces/1.21.11-arrow-particles");
    let mut real: [Vec<f64>; 3] = Default::default();
    for file in fs::read_dir(dir)? {
        let trace: Value = serde_json::from_str(&fs::read_to_string(file?.path())?)?;
        for tick in trace["ticks"].as_array().ok_or("ticks")? {
            let crits = tick["particles"].as_array().ok_or("particles")?.iter();
            let crits = crits.filter(|p| {
                let class = p["class"].as_str().unwrap_or_default();
                p["age"] == 1 && class.ends_with("CritParticle")
            });
            let places = crits
                .map(|p| Some([p["x"].as_f64()?, p["y"].as_f64()?, p["z"].as_f64()?]))
                .collect::<Option<Vec<_>>>()
                .ok_or("place")?;
            // Four a tick are one arrow's; a hit makes more.
            if let Ok(four) = <[_; 4]>::try_from(places) {
                for (all, new) in real.iter_mut().zip(beside_the_line(four)) {
                    all.extend(new);
                }
            }
        }
    }
    assert!(real[0].len() > 200, "{}", real[0].len());

    let mut ours: [Vec<f64>; 3] = Default::default();
    for seed in 0..500 {
        let mut effects = Effects::new(seed);
        effects.arrow_crit_trail([0.5, 5.6, 0.0], [0.0, 0.0, 2.9]);
        let places: Vec<[f64; 3]> = effects.particles().iter().map(|p| p.pos).collect();
        let four = <[_; 4]>::try_from(places).map_err(|all| format!("{} crits", all.len()))?;
        for (all, new) in ours.iter_mut().zip(beside_the_line(four)) {
            all.extend(new);
        }
    }
    let spread = |all: &[f64]| (all.iter().map(|d| d * d).sum::<f64>() / all.len() as f64).sqrt();
    let furthest = |all: &[f64]| all.iter().fold(0.0f64, |most, d| most.max(d.abs()));
    for axis in 0..3 {
        let (real, ours) = (&real[axis], &ours[axis]);
        println!("{axis}: {:.5} {:.5}", spread(real), spread(ours));
        let share = spread(ours) / spread(real);
        assert!((0.85..1.15).contains(&share), "axis {axis}: {share}");
        assert!((furthest(real) - furthest(ours)).abs() < 0.008);
    }
    Ok(())
}
