//! The local player's own model in third person after a hit, against the real 1.21.11 client
//! (`traces/1.21.11-model-own`): the walk values its legs swing by and the red flash.

use std::error::Error;
use std::fs;
use std::path::Path;

use mako_protocol::v774::entities::clientbound::SpawnEntity;
use mako_world_v774::{
    Entity, EntityStore, MotionEvent, MotionRules, Motions, TICK_SECONDS, motion_rules,
};
use serde_json::Value;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

/// The recorder prints four decimals.
const SLACK: f64 = 2e-3;

fn f64_at(v: &Value, key: &str) -> Result<f64> {
    let hex = v[key].as_str().ok_or("expected hex")?;
    Ok(f64::from_bits(u64::from_str_radix(hex, 16)?))
}

fn own_rules(_: &Entity) -> MotionRules {
    MotionRules {
        exact: true,
        ..motion_rules("minecraft:player")
    }
}

#[test]
fn the_own_model_kicks_after_a_hit_like_the_real_one() -> Result {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("traces/1.21.11-model-own/own_hurt.json");
    let trace: Value = serde_json::from_str(&fs::read_to_string(path)?)?;
    let ticks = trace["ticks"].as_array().ok_or("ticks")?;
    let position = |tick: &Value| -> Result<[f64; 3]> {
        Ok([f64_at(tick, "x")?, f64_at(tick, "y")?, f64_at(tick, "z")?])
    };
    let mut store = EntityStore::new();
    store.spawn(&SpawnEntity {
        entity_id: 1,
        uuid: 1,
        kind: 0,
        position: position(&ticks[0])?,
        velocity: Default::default(),
        pitch: 0,
        yaw: 0,
        head_yaw: 0,
        data: 0,
    });
    let mut motions = Motions::default();
    motions.track_rules(&store, own_rules);
    let mut frames = 0;
    let mut problems = Vec::new();
    for tick in &ticks[1..] {
        let packets = tick["packets"].as_array().ok_or("packets")?;
        // The recorder's frame comes before the packets of its tick.
        if let Some(model) = tick["models"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|model| model["model"] == "PlayerModel")
        {
            let partial = model["partial"].as_f64().ok_or("partial")?;
            let pose = motions.get(1).ok_or("motion")?.sample(partial as f32);
            let state = &model["state"];
            frames += 1;
            for (what, ours, key) in [
                ("position", pose.limb_swing, "walkAnimationPos"),
                ("speed", pose.limb_amount, "walkAnimationSpeed"),
            ] {
                let real = state[key].as_f64().ok_or("walk value")?;
                if (f64::from(ours) - real).abs() > SLACK {
                    problems.push(format!(
                        "tick {}: {what} ours {ours} vs {real}",
                        tick["tick"]
                    ));
                }
            }
            if Some(pose.hurt) != state["hasRedOverlay"].as_bool() {
                problems.push(format!("tick {}: flash ours {}", tick["tick"], pose.hurt));
            }
        }
        if packets.iter().any(|p| p["type"] == "recv_damage_event") {
            motions.event(1, MotionEvent::Damage);
        }
        let entity = store.get_mut(1).ok_or("entity")?;
        entity.position = position(tick)?;
        motions.advance(TICK_SECONDS as f32, &store);
    }
    assert!(frames > 60, "only {frames} frames");
    assert!(problems.is_empty(), "{}", problems.join("\n"));
    Ok(())
}

#[test]
fn the_own_model_walks_and_turns_like_the_real_one_while_sprinting_and_sneaking() -> Result {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("traces/1.21.11-model-own/own_sneak_sprint.json");
    let trace: Value = serde_json::from_str(&fs::read_to_string(path)?)?;
    let ticks = trace["ticks"].as_array().ok_or("ticks")?;
    let position = |tick: &Value| -> Result<[f64; 3]> {
        Ok([f64_at(tick, "x")?, f64_at(tick, "y")?, f64_at(tick, "z")?])
    };
    let angle = |tick: &Value, key: &str| -> Result<f32> {
        let hex = tick[key].as_str().ok_or("expected hex")?;
        Ok(f32::from_bits(u32::from_str_radix(hex, 16)?))
    };
    let mut store = EntityStore::new();
    store.spawn(&SpawnEntity {
        entity_id: 1,
        uuid: 1,
        kind: 0,
        position: position(&ticks[0])?,
        velocity: Default::default(),
        pitch: 0,
        yaw: 0,
        head_yaw: 0,
        data: 0,
    });
    let mut motions = Motions::default();
    motions.track_rules(&store, own_rules);
    let mut frames = 0;
    let mut problems = Vec::new();
    for tick in &ticks[1..] {
        // The first frame still eases from the look the player had before the scenario.
        if let Some(model) = tick["models"].as_array().and_then(|models| models.first())
            && tick["tick"].as_i64() > Some(1)
        {
            let partial = model["partial"].as_f64().ok_or("partial")?;
            let pose = motions.get(1).ok_or("motion")?.sample(partial as f32);
            let state = &model["state"];
            frames += 1;
            for (what, ours, key) in [
                ("position", pose.limb_swing, "walkAnimationPos"),
                ("speed", pose.limb_amount, "walkAnimationSpeed"),
                ("body", pose.body_yaw, "bodyRot"),
                ("head", pose.head_yaw, "yRot"),
                ("pitch", pose.pitch, "xRot"),
            ] {
                let real = state[key].as_f64().ok_or("model value")?;
                if (f64::from(ours) - real).abs() > SLACK {
                    problems.push(format!(
                        "tick {}: {what} ours {ours} vs {real}",
                        tick["tick"]
                    ));
                }
            }
        }
        let entity = store.get_mut(1).ok_or("entity")?;
        entity.position = position(tick)?;
        entity.yaw = angle(tick, "yaw")?;
        entity.head_yaw = entity.yaw;
        entity.pitch = angle(tick, "pitch")?;
        motions.advance(TICK_SECONDS as f32, &store);
    }
    assert!(frames > 150, "only {frames} frames");
    assert!(
        problems.is_empty(),
        "{} differ: {:#?}",
        problems.len(),
        &problems[..problems.len().min(20)]
    );
    Ok(())
}
