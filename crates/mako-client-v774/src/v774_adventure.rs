//! What an item allows in Adventure Mode: its `can_break` and `can_place_on` components (Minecraft
//! Wiki, "Data component format") name the blocks it works on.

use mako_protocol::v774::slot::{BlockPredicate, DataComponent, HolderSet, PropertyValue, Slot};
use mako_world_v774::{BlockRegistry, BlockState, RegistryLookups};

/// Whether `stack` may break the block or be placed on it.
pub fn works_on(
    stack: &Slot,
    block: BlockState,
    blocks: &BlockRegistry,
    lookups: &RegistryLookups,
) -> bool {
    !stack.is_empty()
        && stack
            .added
            .iter()
            .filter_map(|component| match component {
                DataComponent::CanBreak(list) | DataComponent::CanPlaceOn(list) => Some(list),
                _ => None,
            })
            .flatten()
            .any(|predicate| matches(predicate, block, blocks, lookups))
}

/// A predicate about a block entity's data never matches: this client does not keep that data.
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
    kind && predicate.nbt.is_none()
        && predicate.properties.iter().flatten().all(|wanted| {
            let Some(value) = blocks.property(block, &wanted.name) else {
                return false;
            };
            match &wanted.value {
                PropertyValue::Exact(exact) => exact == value,
                PropertyValue::Range { min, max } => in_range(value, min, max),
            }
        })
}

/// Only numbers have an order here; an empty bound is open.
fn in_range(value: &str, min: &str, max: &str) -> bool {
    let Ok(value) = value.parse::<i32>() else {
        return false;
    };
    let within = |bound: &str, ok: fn(i32, i32) -> bool| {
        bound.is_empty() || bound.parse().is_ok_and(|bound| ok(value, bound))
    };
    within(min, |value, min| value >= min) && within(max, |value, max| value <= max)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_range_holds_its_bounds() {
        assert!(in_range("3", "1", "3") && in_range("3", "", "7") && in_range("3", "3", ""));
        assert!(!in_range("3", "4", "") && !in_range("3", "", "2") && !in_range("north", "", ""));
    }
}
