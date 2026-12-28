//! The first-person hand of 1.21.11 against the real client: per tick the
//! heights of both hands, the item each hand draws and the lagging view
//! angles, recorded by `tools/oracle-1211` with the scenario flag `hand`
//! (`crates/mako-difftest/scenarios/1.21.11-hand`).

use std::collections::HashMap;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};

use mako_client_v774::v774_hand_motion::{HandMotion, HandTick};
use mako_protocol::v774::slot::{DataComponent, Slot};
use serde_json::Value;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const SET: &str = "1.21.11-hand";
/// A sword taken by the server's Set Held Slot, with its frames.
const SLOT_SET: &str = "1.21.11-shots-held-name";
const TRACE_HINT: &str = "record it with tools/oracle-1211 (see docs/17-minecraft-1-21-11.md)";
/// Ticks the model runs before the first recorded tick, so it starts raised.
const WARMUP: usize = 40;

fn dir(set: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("traces")
        .join(set)
}

fn float(v: &Value) -> Result<f32> {
    Ok(f32::from_bits(u32::from_str_radix(
        v.as_str().ok_or("expected hex float")?,
        16,
    )?))
}

fn load(set: &str, name: &str) -> Result<Vec<Value>> {
    let path = dir(set).join(format!("{name}.json"));
    let text = fs::read_to_string(&path)
        .map_err(|e| format!("cannot read {}: {e}; {TRACE_HINT}", path.display()))?;
    let trace: Value = serde_json::from_str(&text)?;
    Ok(trace["ticks"].as_array().ok_or("ticks")?.clone())
}

/// Item ids for the names in a trace; the ids are only labels here.
#[derive(Default)]
struct Ids(HashMap<String, i32>);

impl Ids {
    fn id(&mut self, name: &str) -> i32 {
        let next = self.0.len() as i32 + 1;
        *self.0.entry(name.to_string()).or_insert(next)
    }

    fn name(&self, id: i32) -> Option<&str> {
        self.0
            .iter()
            .find(|(_, v)| **v == id)
            .map(|(k, _)| k.as_str())
    }

    /// `minecraft:stone*5` with its component fingerprint and damage.
    fn slot(
        &mut self,
        stack: Option<&str>,
        fingerprint: Option<&str>,
        damage: i64,
    ) -> Result<Slot> {
        let Some(stack) = stack else {
            return Ok(Slot::empty());
        };
        let (name, count) = stack.split_once('*').ok_or("name*count")?;
        let mut added = Vec::new();
        if damage > 0 {
            added.push(DataComponent::Damage(damage as i32));
        }
        if let Some(fp) = fingerprint.filter(|fp| !fp.is_empty() && *fp != "{}") {
            added.push(DataComponent::ItemModel(fp.to_string()));
        }
        Ok(Slot {
            count: count.parse()?,
            item_id: self.id(name),
            added,
            removed: Vec::new(),
        })
    }

    fn label(&self, slot: &Slot) -> Option<String> {
        if slot.is_empty() {
            return None;
        }
        Some(format!("{}*{}", self.name(slot.item_id)?, slot.count))
    }
}

fn attack_speed(stack: Option<&str>) -> f32 {
    match stack.map(|s| s.split('*').next().unwrap_or("")) {
        Some("minecraft:diamond_sword") => 1.6,
        Some("minecraft:diamond_pickaxe") => 1.2,
        _ => 4.0,
    }
}

fn is_thrown(name: &str) -> bool {
    matches!(name, "minecraft:snowball" | "minecraft:ender_pearl")
}

fn text<'a>(hand: &'a Value, key: &str) -> Option<&'a str> {
    hand.get(key).and_then(Value::as_str)
}

/// Replays the inputs of a trace through the model and compares every tick.
fn replay(set: &str, name: &str) -> Result {
    let ticks = load(set, name)?;
    let mut ids = Ids::default();
    let mut motion = HandMotion::default();
    let mut attacks = 0u32;
    let mut checked = 0;
    let mut before: Option<String> = None;
    let mut past_warmup = false;
    let slot_of = |ids: &mut Ids, tick: &Value| -> Result<(Slot, Slot, Option<String>, i64)> {
        let hand = &tick["hand"];
        let main = ids.slot(
            text(hand, "held_item"),
            text(hand, "held_fp"),
            hand["held_damage"].as_i64().unwrap_or(0),
        )?;
        let off = ids.slot(text(hand, "off_held_item"), text(hand, "off_held_fp"), 0)?;
        Ok((main, off, text(hand, "held_item").map(str::to_string), 0))
    };
    for (index, tick) in ticks.iter().enumerate() {
        let (main, off, main_name, _) = slot_of(&mut ids, tick)?;
        let packets: Vec<&str> = tick["packets"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|p| p["type"].as_str())
            .collect();
        let swing = packets.contains(&"swing");
        let use_air = packets.contains(&"use");
        let use_block = packets.contains(&"use_item");
        let using = tick["using"].as_bool().unwrap_or(false);
        // The click used what was in hand before this tick's update emptied it.
        let in_hand = main_name.clone().or(before.clone());
        let item = in_hand.as_deref().and_then(|s| s.split('*').next());
        // The click kinds, as the client decides them in `v774_player`.
        let attacked = swing && !use_air && !use_block;
        let used = (use_air && (using || item.is_some_and(is_thrown))) || (use_block && swing);
        let busy = tick.get("vehicle").is_some() && tick["input"].as_i64().unwrap_or(0) & 0xf != 0;
        let runs = if index == 0 { WARMUP } else { 1 };
        for run in 0..runs {
            if run == 0 && attacked {
                attacks += 1;
            }
            if run + 1 == runs && (use_air || use_block) {
                motion.allow_shrink();
            }
            if run + 1 == runs && used {
                motion.used(false);
            }
            motion.tick(HandTick {
                yaw: float(&tick["yaw"])?,
                pitch: float(&tick["pitch"])?,
                main: &main,
                off: &off,
                attack_speed: attack_speed(main_name.as_deref()),
                hands_busy: busy,
                attacks,
                selected: tick["selected"].as_i64().unwrap_or(0) as i16,
                stays_up: false,
            });
        }
        before = main_name.clone();
        past_warmup = true;
        let hand = &tick["hand"];
        let [main_o, main_h, off_o, off_h] = motion.heights();
        let lag = motion.lag();
        let want = [
            ("main_o", main_o),
            ("main", main_h),
            ("off_o", off_o),
            ("off", off_h),
            ("x_bob_o", lag[0]),
            ("x_bob", lag[1]),
            ("y_bob_o", lag[2]),
            ("y_bob", lag[3]),
        ];
        for (key, ours) in want {
            let real = float(&hand[key])?;
            assert!(
                (real - ours).abs() < 1e-4,
                "{name} tick {index}: {key} is {real} in the real client, {ours} in ours"
            );
        }
        let frame = motion.main_frame(1.0, 0.0, 0.0);
        assert_eq!(
            ids.label(frame.visible),
            text(hand, "main_item").map(str::to_string),
            "{name} tick {index}: the drawn main hand item"
        );
        checked += 1;
    }
    assert!(past_warmup && checked > 0, "{name} has no ticks");
    Ok(())
}

macro_rules! scenario {
    ($($test:ident => $name:literal),* $(,)?) => {
        $(
            #[test]
            fn $test() -> Result {
                replay(SET, $name)
            }
        )*
    };
}

scenario! {
    equip_swap_matches_vanilla => "equip_swap",
    sword_charge_matches_vanilla => "sword_charge",
    same_item_matches_vanilla => "same_item",
    placing_blocks_matches_vanilla => "place_blocks",
    placing_blocks_in_creative_matches_vanilla => "place_creative",
    eating_matches_vanilla => "use_eat",
    throwing_matches_vanilla => "use_throw",
    throwing_the_last_one_matches_vanilla => "throw_last",
    view_sway_matches_vanilla => "sway",
    off_hand_matches_vanilla => "offhand",
    paddling_a_boat_matches_vanilla => "boat_paddle",
}

#[test]
fn a_slot_change_by_the_server_matches_vanilla() -> Result {
    replay(SLOT_SET, "02_server_sword")
}
