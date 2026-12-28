//! What the real 1.21.11 client makes of attributes beyond their range (`1.21.11-attribute-values`):
//! the server sets each one far above and far below, adds modifiers of all three kinds, up to totals
//! that are infinite or not a number, and the recorder writes the value the client works out.

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};

use mako_physics_v774::attribute_value;
use mako_physics_v774::attributes::RANGES;
use mako_protocol::Packet;
use mako_protocol::v774::entities::clientbound::UpdateAttributes;
use mako_world_v774::AttributeInstance;
use serde_json::Value;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn traces(set: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("traces")
        .join(set)
}

fn read(path: &Path) -> Result<Value> {
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}

fn unhex(text: &str) -> Result<Vec<u8>> {
    (0..text.len())
        .step_by(2)
        .map(|at| {
            Ok(u8::from_str_radix(
                text.get(at..at + 2).ok_or("odd hex")?,
                16,
            )?)
        })
        .collect()
}

/// Tick, attribute, the real value, ours and the number of modifiers.
type Seen = (usize, String, f64, f64, usize);

/// Every value of the recording next to ours.
fn values(name: &str) -> Result<Vec<Seen>> {
    let registry = read(&traces("1.21.11-tooltips").join("static-registries.json"))?;
    let names = registry["minecraft:attribute"].as_array().ok_or("names")?;
    let trace = read(&traces("1.21.11-attribute-values").join(format!("{name}.json")))?;
    let own = trace["ticks"][0]["entity_id"].as_i64().ok_or("entity id")?;
    let mut sent: BTreeMap<String, AttributeInstance> = BTreeMap::new();
    let mut list = Vec::new();
    for (tick, state) in trace["ticks"].as_array().ok_or("ticks")?.iter().enumerate() {
        for packet in state["packets"].as_array().into_iter().flatten() {
            if packet["type"] != "recv_update_attributes" {
                continue;
            }
            let bytes = unhex(packet["wire"].as_str().ok_or("wire")?)?;
            let packet = UpdateAttributes::decode_body(&mut bytes.as_slice())?;
            if i64::from(packet.entity_id) != own {
                continue;
            }
            for attribute in packet.attributes {
                let name = names[usize::try_from(attribute.id)?].as_str();
                sent.insert(
                    name.ok_or("attribute name")?.into(),
                    AttributeInstance {
                        base: attribute.base,
                        modifiers: attribute
                            .modifiers
                            .into_iter()
                            .map(|m| (m.id, (m.amount, m.operation)))
                            .collect(),
                    },
                );
            }
        }
        for (name, theirs) in state["attribute_values"].as_object().into_iter().flatten() {
            let theirs = u64::from_str_radix(theirs.as_str().ok_or("value")?, 16)?;
            if let Some(instance) = sent.get(name) {
                let ours = attribute_value(name, instance);
                let modifiers = instance.modifiers.len();
                list.push((tick, name.clone(), f64::from_bits(theirs), ours, modifiers));
            }
        }
    }
    Ok(list)
}

fn check(name: &str) -> Result<Vec<Seen>> {
    let list = values(name)?;
    let wrong: Vec<_> = list
        .iter()
        .filter(|(_, _, theirs, ours, _)| theirs.to_bits() != ours.to_bits())
        .collect();
    assert!(!list.is_empty());
    assert!(
        wrong.is_empty(),
        "{} of {}: {wrong:?}",
        wrong.len(),
        list.len()
    );
    Ok(list)
}

/// Never sent to a player's client, so it keeps the default: the first three are the server's
/// business, the rest belong to mobs. The waypoint ranges start at their upper limit.
const NOT_SENT: [&str; 9] = [
    "attack_damage",
    "attack_knockback",
    "flying_speed",
    "follow_range",
    "knockback_resistance",
    "spawn_reinforcements",
    "tempt_range",
    "waypoint_receive_range",
    "waypoint_transmit_range",
];

#[test]
fn every_attribute_stays_in_the_range_of_the_real_client() -> Result {
    let list = check("limits")?;
    let reached: BTreeSet<_> = list
        .iter()
        .map(|(_, name, value, ..)| (name.trim_start_matches("minecraft:"), value.to_bits()))
        .collect();
    let mut unseen = Vec::new();
    for &(name, low, high) in RANGES {
        if !reached.contains(&(name, low.to_bits())) || !reached.contains(&(name, high.to_bits())) {
            unseen.push(name);
        }
    }
    assert_eq!(unseen, NOT_SENT);
    Ok(())
}

#[test]
fn modifiers_add_up_like_in_the_real_client() -> Result {
    check("modifiers")?;
    check("no_number")?;
    // One attribute twice in a packet: the later one counts.
    check("attribute_twice")?;
    Ok(())
}

/// With up to four modifiers the packet's order gives every bit. With more the real client adds some
/// up in another order, which nothing in the packets shows: the last bits differ, the 32-bit number
/// the client moves and digs with does not.
#[test]
fn many_modifiers_add_up_in_the_order_of_the_packet() -> Result {
    let list = values("order")?;
    let few = list.iter().filter(|seen| seen.4 <= 4).count();
    assert!(few > 100 && list.len() - few > 100, "{few}");
    for (tick, name, theirs, ours, modifiers) in &list {
        assert_eq!(*theirs as f32, *ours as f32, "tick {tick}: {name}");
        if *modifiers <= 4 {
            assert_eq!(theirs.to_bits(), ours.to_bits(), "tick {tick}: {name}");
        }
    }
    Ok(())
}

/// The server sets the base speed to 700 and to 5000 while the player sprints. In the first ticks of
/// a sprint, and in the first ones after it, the server's packet has not come yet.
#[test]
fn the_sprint_bonus_stays_under_the_limit() -> Result {
    let list = values("sprint")?;
    let waiting = list
        .iter()
        .filter(|(_, _, theirs, ours, _)| theirs.to_bits() != ours.to_bits());
    let with_bonus = |speed: f64| {
        let sum = speed * (1.0 + mako_physics_v774::SPRINT_SPEED_MODIFIER);
        sum.min(1024.0).to_bits()
    };
    for (tick, _, theirs, ours, _) in waiting {
        let started = theirs.to_bits() == with_bonus(*ours);
        let stopped = with_bonus(*theirs) == ours.to_bits();
        assert!(started || stopped, "tick {tick}: {theirs} {ours}");
    }
    assert!(
        list.iter()
            .any(|(_, _, theirs, _, _)| *theirs == 910.000_008_344_650_3)
    );
    assert!(list.iter().any(|(_, _, theirs, _, _)| *theirs == 1024.0));
    Ok(())
}
