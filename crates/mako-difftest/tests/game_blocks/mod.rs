//! Every block of 1.21.11 with its real state ids (`1.21.11-block-place-probe`).

use std::error::Error;

use mako_world_v774::BlockRegistry;
use serde_json::{Map, Value, json};

pub const BLOCKS: &str = include_str!("../../traces/1.21.11-block-place-probe/blocks.txt");

pub struct Game {
    pub registry: BlockRegistry,
}

pub fn game() -> Result<Game, Box<dyn Error>> {
    let mut report = Map::new();
    for line in BLOCKS.lines() {
        let fields: Vec<&str> = line.split('|').collect();
        let [name, properties, first, default] = fields[..] else {
            return Err(line.into());
        };
        let properties: Vec<(&str, Vec<&str>)> = properties
            .split(';')
            .filter_map(|p| p.split_once(':'))
            .map(|(key, values)| (key, values.split(',').collect()))
            .collect();
        let default: u32 = default.parse()?;
        let mut next: u32 = first.parse()?;
        let count: usize = properties.iter().map(|(_, values)| values.len()).product();
        let states: Vec<Value> = (0..count)
            .map(|index| {
                let mut rest = index;
                let mut given = Map::new();
                for (key, values) in properties.iter().rev() {
                    given.insert((*key).into(), values[rest % values.len()].into());
                    rest /= values.len();
                }
                let id = next;
                next += 1;
                json!({"id": id, "default": id == default, "properties": given})
            })
            .collect();
        report.insert(format!("minecraft:{name}"), json!({ "states": states }));
    }
    let registry = BlockRegistry::from_blocks_report(Value::Object(report).to_string().as_bytes())?;
    Ok(Game { registry })
}
