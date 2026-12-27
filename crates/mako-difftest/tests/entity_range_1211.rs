//! From which distance on 1.21.11 stops drawing an entity, against what the real client answered
//! for every entity type (`scenarios/1.21.11-screens-video`, `entity_range`).

use std::error::Error;
use std::fs;
use std::path::Path;

use mako_client_v774::v774_draw_range::DrawRange;
use mako_world_v774::sizes::{baby_hitbox_scale, entity_size};
use serde_json::Value;

/// These have a box of their own in the real client: an interaction and a painting without data, and
/// a pufferfish that is not puffed up.
const OWN_BOX: [&str; 3] = ["interaction", "painting", "pufferfish"];

#[test]
fn entities_are_drawn_as_far_as_in_the_real_client() -> Result<(), Box<dyn Error>> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("traces/1.21.11-entity-range");
    let mut checked = 0;
    let mut wrong = Vec::new();
    for file in fs::read_dir(dir)? {
        let trace: Value = serde_json::from_slice(&fs::read(file?.path())?)?;
        let chunks = trace["render_distance"].as_u64().ok_or("render_distance")?;
        let option = trace["entity_distance"].as_f64().ok_or("entity_distance")?;
        let range = DrawRange::new(u32::try_from(chunks)?, option as f32);
        for (entry, real) in trace["ranges"].as_object().ok_or("ranges")? {
            let (name, baby) = entry
                .split_once('|')
                .map_or((entry.as_str(), false), |(name, _)| (name, true));
            if real.is_null() {
                continue;
            }
            let edge = |key: &str| real[key].as_f64().ok_or("edge");
            let real_mean = (edge("width")? + edge("height")? + edge("depth")?) / 3.0;
            let size = entity_size(name).ok_or("an entity without a size")?;
            let factor = if baby { baby_hitbox_scale(name) } else { 1.0 };
            let mean = f64::from((size.width * 2.0 + size.height) * factor) / 3.0;
            let hangs = name.ends_with("item_frame");
            if !hangs && !OWN_BOX.contains(&name) && (mean - real_mean).abs() > 0.01 {
                wrong.push(format!("{entry}: mean edge {mean}, real {real_mean}"));
            }
            let ours = range.of(name, real_mean);
            let same = match real["range"].as_f64() {
                Some(range) => (ours - range).abs() < 0.001,
                None => ours.is_infinite(),
            };
            if !same {
                wrong.push(format!(
                    "{entry} at {chunks}, {option}: {ours}, real {}",
                    real["range"]
                ));
            }
            checked += 1;
        }
    }
    assert!(checked > 1000, "only {checked} answers");
    assert!(wrong.is_empty(), "{wrong:#?}");
    Ok(())
}
