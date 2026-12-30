//! What an item allows in Adventure Mode: its `can_break` and `can_place_on` components (Minecraft
//! Wiki, "Data component format") name the blocks it works on.

use mako_protocol::v774::slot::{BlockPredicate, DataComponent, HolderSet, PropertyValue, Slot};
use mako_world_v774::{BlockRegistry, BlockState, RegistryLookups};

/// Whether `stack` may break the block or be placed on it: such a block gets an outline.
pub fn works_on(
    stack: &Slot,
    block: BlockState,
    blocks: &BlockRegistry,
    lookups: &RegistryLookups,
) -> bool {
    can_break(stack, block, blocks, lookups) || can_place_on(stack, block, blocks, lookups)
}

pub fn can_break(
    stack: &Slot,
    block: BlockState,
    blocks: &BlockRegistry,
    lookups: &RegistryLookups,
) -> bool {
    any(stack, block, blocks, lookups, |component| match component {
        DataComponent::CanBreak(list) => Some(list),
        _ => None,
    })
}

pub fn can_place_on(
    stack: &Slot,
    block: BlockState,
    blocks: &BlockRegistry,
    lookups: &RegistryLookups,
) -> bool {
    any(stack, block, blocks, lookups, |component| match component {
        DataComponent::CanPlaceOn(list) => Some(list),
        _ => None,
    })
}

fn any(
    stack: &Slot,
    block: BlockState,
    blocks: &BlockRegistry,
    lookups: &RegistryLookups,
    list: impl Fn(&DataComponent) -> Option<&Vec<BlockPredicate>>,
) -> bool {
    !stack.is_empty()
        && stack
            .added
            .iter()
            .filter_map(list)
            .flatten()
            .any(|predicate| matches(predicate, block, blocks, lookups))
}

/// A predicate about a block entity's data or components never matches: this client does not keep
/// them.
fn matches(
    predicate: &BlockPredicate,
    block: BlockState,
    blocks: &BlockRegistry,
    lookups: &RegistryLookups,
) -> bool {
    let Some(id) = blocks.block_protocol_id(block) else {
        return false;
    };
    let kind = match &predicate.blocks {
        Some(HolderSet::Ids(ids)) => ids.contains(&id),
        Some(HolderSet::Tag(tag)) => lookups.block_in_tag(tag, id),
        None => true,
    };
    let plain = predicate.nbt.is_none()
        && predicate.components.exact.is_empty()
        && predicate.components.partial.is_empty();
    kind && plain
        && predicate.properties.iter().flatten().all(|wanted| {
            let Some(value) = blocks.property(block, &wanted.name) else {
                return false;
            };
            match &wanted.value {
                PropertyValue::Exact(exact) => exact == value,
                PropertyValue::Range { min, max } => {
                    in_range(value, min.as_deref(), max.as_deref())
                }
            }
        })
}

/// Only numbers have an order here; a missing bound is open.
fn in_range(value: &str, min: Option<&str>, max: Option<&str>) -> bool {
    let Ok(value) = value.parse::<i32>() else {
        return false;
    };
    let within = |bound: Option<&str>, ok: fn(i32, i32) -> bool| {
        bound.is_none_or(|bound| bound.parse().is_ok_and(|bound| ok(value, bound)))
    };
    within(min, |value, min| value >= min) && within(max, |value, max| value <= max)
}

#[cfg(test)]
mod tests {
    use mako_protocol::v774::slot::{DataComponentMatchers, PropertyMatcher};

    use super::*;

    const REPORT: &[u8] = br#"{
        "minecraft:air": {"states": [{"id": 0, "default": true}]},
        "minecraft:stone": {"states": [{"id": 1, "default": true}]},
        "minecraft:wheat": {
            "properties": {"age": ["0", "7"]},
            "states": [
                {"id": 2, "default": true, "properties": {"age": "0"}},
                {"id": 3, "properties": {"age": "7"}}
            ]
        }
    }"#;

    fn tool(blocks: Option<HolderSet>, properties: Option<Vec<PropertyMatcher>>) -> Slot {
        Slot {
            item_id: 1,
            count: 1,
            added: vec![DataComponent::CanBreak(vec![BlockPredicate {
                blocks,
                properties,
                nbt: None,
                components: DataComponentMatchers {
                    exact: Vec::new(),
                    partial: Vec::new(),
                },
            }])],
            ..Slot::empty()
        }
    }

    #[test]
    fn a_tool_works_on_the_blocks_it_names() {
        let blocks = BlockRegistry::from_blocks_report(REPORT).unwrap();
        let stone = blocks.block_protocol_id(1).unwrap();
        let mut lookups = RegistryLookups::default();
        lookups.set_tag("minecraft:block", "minecraft:rocks", &[stone]);
        let on = |stack: &Slot, id| works_on(stack, id, &blocks, &lookups);
        let named = tool(Some(HolderSet::Ids(vec![stone])), None);
        assert!(on(&named, 1) && !on(&named, 2));
        let tagged = tool(Some(HolderSet::Tag("minecraft:rocks".into())), None);
        assert!(on(&tagged, 1) && !on(&tagged, 2));
        let ripe = PropertyMatcher {
            name: "age".into(),
            value: PropertyValue::Exact("7".into()),
        };
        let ripe = tool(None, Some(vec![ripe]));
        assert!(on(&ripe, 3) && !on(&ripe, 2) && !on(&ripe, 1));
        assert!(!on(&Slot::empty(), 1));
    }

    #[test]
    fn a_range_holds_its_bounds() {
        let (within, open) = (|min, max| in_range("3", min, max), None);
        assert!(within(Some("1"), Some("3")) && within(open, Some("7")) && within(Some("3"), open));
        assert!(!within(Some("4"), open) && !within(open, Some("2")));
        assert!(!in_range("north", open, open));
    }
}
