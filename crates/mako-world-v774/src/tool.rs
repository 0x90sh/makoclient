use serde_json::Value;

pub const MAX_TOOL_RULES: usize = 256;
pub const MAX_RULE_BLOCKS: usize = 1024;
const DEFAULT_MINING_SPEED: f32 = 1.0;

#[derive(Debug, Clone, PartialEq)]
pub enum BlockSet {
    Tag(Box<str>),
    Blocks(Box<[Box<str>]>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct ToolRule {
    pub blocks: BlockSet,
    pub speed: Option<f32>,
    pub correct_for_drops: Option<bool>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Tool {
    pub rules: Box<[ToolRule]>,
    pub default_mining_speed: f32,
}

fn block_name(raw: &str) -> Box<str> {
    if raw.contains(':') {
        raw.into()
    } else {
        format!("minecraft:{raw}").into_boxed_str()
    }
}

fn block_set(value: &Value) -> Option<BlockSet> {
    match value {
        Value::String(raw) => Some(match raw.strip_prefix('#') {
            Some(tag) => BlockSet::Tag(block_name(tag)),
            None => BlockSet::Blocks(Box::new([block_name(raw)])),
        }),
        Value::Array(list) if list.len() <= MAX_RULE_BLOCKS => Some(BlockSet::Blocks(
            list.iter()
                .filter_map(Value::as_str)
                .map(block_name)
                .collect(),
        )),
        _ => None,
    }
}

fn finite_speed(value: &Value) -> Option<f32> {
    let speed = value.as_f64()? as f32;
    (speed.is_finite() && speed >= 0.0).then_some(speed)
}

fn rule(value: &Value) -> Option<ToolRule> {
    Some(ToolRule {
        blocks: block_set(value.get("blocks")?)?,
        speed: value.get("speed").and_then(finite_speed),
        correct_for_drops: value.get("correct_for_drops").and_then(Value::as_bool),
    })
}

impl Tool {
    pub fn from_component(value: &Value) -> Self {
        let rules = match value.get("rules") {
            Some(Value::Array(rules)) => {
                rules.iter().take(MAX_TOOL_RULES).filter_map(rule).collect()
            }
            _ => Box::default(),
        };
        let default_mining_speed = value
            .get("default_mining_speed")
            .and_then(finite_speed)
            .unwrap_or(DEFAULT_MINING_SPEED);
        Self {
            rules,
            default_mining_speed,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_tag_single_and_list_rules() {
        let value = serde_json::json!({
            "rules": [
                {"blocks": "#minecraft:incorrect_for_wooden_tool", "correct_for_drops": false},
                {"blocks": "#minecraft:mineable/pickaxe", "correct_for_drops": true, "speed": 2.0},
                {"blocks": "minecraft:cobweb", "speed": 15.0},
                {"blocks": ["vine", "minecraft:glow_lichen"], "speed": 2.0},
                {"speed": 4.0}
            ]
        });
        let tool = Tool::from_component(&value);
        assert_eq!(tool.default_mining_speed, 1.0);
        assert_eq!(tool.rules.len(), 4);
        assert_eq!(
            tool.rules[0].blocks,
            BlockSet::Tag("minecraft:incorrect_for_wooden_tool".into())
        );
        assert_eq!(tool.rules[0].speed, None);
        assert_eq!(tool.rules[0].correct_for_drops, Some(false));
        assert_eq!(tool.rules[1].speed, Some(2.0));
        assert_eq!(
            tool.rules[2].blocks,
            BlockSet::Blocks(Box::new(["minecraft:cobweb".into()]))
        );
        assert_eq!(
            tool.rules[3].blocks,
            BlockSet::Blocks(Box::new([
                "minecraft:vine".into(),
                "minecraft:glow_lichen".into()
            ]))
        );
    }

    #[test]
    fn keeps_the_default_speed_and_drops_bad_values() {
        let value = serde_json::json!({
            "default_mining_speed": 0.5,
            "rules": [{"blocks": "#minecraft:leaves", "speed": -3.0}]
        });
        let tool = Tool::from_component(&value);
        assert_eq!(tool.default_mining_speed, 0.5);
        assert_eq!(tool.rules[0].speed, None);
    }
}
