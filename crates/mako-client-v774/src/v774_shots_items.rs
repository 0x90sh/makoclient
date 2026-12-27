//! The components of a scenario's items that choose a model: `item_model`, `custom_model_data` and
//! how many points an item has, as a command (`minecraft:stick[item_model="a:b"]`) or an entity's
//! data (`"minecraft:item_model":"a:b"`) writes them.

use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::slot::{CustomModelData, DataComponent};

use crate::v774_shots_snbt::parse;

/// What follows `key` and its `=` or `:`.
fn value_of<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let (_, rest) = text.split_once(key)?;
    let rest = rest.strip_prefix('"').unwrap_or(rest);
    rest.strip_prefix(['=', ':'])
}

/// The compound `text` starts with. One that the text cuts off is closed.
fn compound(text: &str) -> String {
    let (mut depth, mut quoted) = (0, false);
    for (at, c) in text.char_indices() {
        match c {
            '"' => quoted = !quoted,
            '{' if !quoted => depth += 1,
            '}' if !quoted => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return text[..=at].to_string();
        }
    }
    text.to_string() + &"}".repeat(depth)
}

pub fn model_components(text: &str) -> Vec<DataComponent> {
    let model = value_of(text, "item_model")
        .and_then(|rest| rest.strip_prefix('"')?.split('"').next())
        .map(|name| DataComponent::ItemModel(name.to_string()));
    let data = value_of(text, "custom_model_data")
        .filter(|rest| rest.starts_with('{'))
        .and_then(|rest| parse(&compound(rest)).ok())
        .map(|data| {
            let list = |key: &str| match data.get(key) {
                Some(Nbt::List(list)) => list.clone(),
                _ => Vec::new(),
            };
            let whole = |value: &Nbt| match value {
                Nbt::Int(value) => Some(*value),
                Nbt::Byte(value) => Some(i32::from(*value)),
                _ => None,
            };
            DataComponent::CustomModelData(Box::new(CustomModelData {
                floats: list("floats")
                    .iter()
                    .filter_map(|value| match value {
                        Nbt::Float(value) => Some(*value),
                        Nbt::Double(value) => Some(*value as f32),
                        other => whole(other).map(|value| value as f32),
                    })
                    .collect(),
                flags: list("flags")
                    .iter()
                    .filter_map(|value| match value {
                        Nbt::String(value) => Some(value == "true"),
                        other => whole(other).map(|value| value != 0),
                    })
                    .collect(),
                strings: list("strings")
                    .iter()
                    .filter_map(|value| match value {
                        Nbt::String(value) => Some(value.clone()),
                        _ => None,
                    })
                    .collect(),
                colors: list("colors").iter().filter_map(whole).collect(),
            }))
        });
    let most = value_of(text, "max_damage")
        .and_then(|rest| {
            rest.split(|c: char| !c.is_ascii_digit())
                .next()?
                .parse()
                .ok()
        })
        .map(DataComponent::MaxDamage);
    let whole = value_of(text, "unbreakable").map(|_| DataComponent::Unbreakable);
    let points = most.into_iter().chain(whole);
    model.into_iter().chain(data).chain(points).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_and_entity_data_name_the_same_model() {
        let command = r#"[item_model="mako:a",custom_model_data={floats:[0.5f,1.0E9f],flags:[true,false],strings:["a","{"],colors:[255]}]"#;
        let entity = r#"{id:"minecraft:stick",count:1,components:{"minecraft:item_model":"mako:a","minecraft:custom_model_data":{floats:[0.5f,1.0E9f],flags:[true,false],strings:["a","{"],colors:[255]"#;
        let wanted = vec![
            DataComponent::ItemModel("mako:a".into()),
            DataComponent::CustomModelData(Box::new(CustomModelData {
                floats: vec![0.5, 1e9],
                flags: vec![true, false],
                strings: vec!["a".into(), "{".into()],
                colors: vec![255],
            })),
        ];
        assert_eq!(model_components(command), wanted);
        assert_eq!(model_components(entity), wanted);
        assert!(model_components("[dyed_color=5]").is_empty());
        assert_eq!(
            model_components("[damage=5,max_damage=10,unbreakable={}]"),
            [DataComponent::MaxDamage(10), DataComponent::Unbreakable]
        );
    }
}
