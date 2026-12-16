//! Sounds of the 1.21.11 client checked against what the real client played in the "Oracle traces"
//! workflow (`scenarios/1.21.11-sound`): the sound group of every block, and the sounds the player
//! makes by walking, jumping, landing and swimming.

use std::error::Error;
use std::fs;
use std::path::Path;

use mako_world_v774::block_sounds::group_of_name;
use serde_json::Value;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

const SET: &str = "1.21.11-sound";

fn read(name: &str) -> Result<Value> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("traces")
        .join(SET)
        .join(name);
    Ok(serde_json::from_str(&fs::read_to_string(path)?)?)
}

fn hex32(v: &Value) -> Result<f32> {
    Ok(f32::from_bits(u32::from_str_radix(
        v.as_str().ok_or("expected hex")?,
        16,
    )?))
}

fn short(id: &Value) -> Result<&str> {
    let id = id.as_str().ok_or("sound id")?;
    Ok(id.strip_prefix("minecraft:").unwrap_or(id))
}

/// Every block of the real game: the volume, pitch and the break, step, place, hit and fall events
/// of its sound group.
#[test]
fn every_block_sound_group_matches_vanilla_1_21_11() -> Result<()> {
    let table = read("block-sounds.json")?;
    let blocks = table.as_object().ok_or("block table")?;
    assert!(blocks.len() > 1000, "{} blocks", blocks.len());
    let mut missing = Vec::new();
    for (name, groups) in blocks {
        let short_name = name.strip_prefix("minecraft:").unwrap_or(name);
        let groups = groups.as_array().ok_or("groups")?;
        let Some(ours) = group_of_name(short_name) else {
            missing.push(short_name.to_string());
            continue;
        };
        let matches = groups.iter().any(|g| {
            let events = ["break", "step", "place", "hit", "fall"]
                .map(|key| short(&g[key]).unwrap_or("?").to_string());
            hex32(&g["volume"]).ok() == Some(ours.volume)
                && hex32(&g["pitch"]).ok() == Some(ours.pitch)
                && events
                    .iter()
                    .zip(ours.events.iter())
                    .all(|(theirs, ours)| theirs == ours)
        });
        assert!(
            matches,
            "{short_name}: ours {ours:?} is none of the vanilla groups {groups:?}"
        );
    }
    assert!(missing.is_empty(), "blocks without a sound group: {missing:?}");
    Ok(())
}
