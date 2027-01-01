//! What a block leaves behind when it breaks.

use mako_protocol::v774::slot::Slot;
use mako_world_v774::{BlockRegistry, BlockState, ItemRegistry};

use super::drops::harvest_drop;

/// What a block is broken with.
#[derive(Debug, Clone, Copy, Default)]
pub struct Tool<'a> {
    /// The item's full name; empty for an empty hand.
    pub item: &'a str,
    /// The full name and the level of each enchantment on it.
    pub enchantments: &'a [(&'a str, i32)],
}

/// A block that breaks, as it stood before.
#[derive(Debug, Clone, Copy)]
pub struct Breaking<'a> {
    pub state: BlockState,
    pub below: Option<BlockState>,
    pub above: Option<BlockState>,
    pub tool: Tool<'a>,
    /// Somebody breaks it, not a command or the loss of its support.
    pub by_entity: bool,
    /// The power of the explosion that takes it, where an explosion loses some of the items.
    pub blast: Option<f32>,
}

/// What the blocks drop: for now the short list of [`harvest_drop`], whatever breaks them.
#[derive(Debug, Default)]
pub struct LootTables {}

impl LootTables {
    /// The stacks the block leaves, in order. `unit` gives random numbers in `0..1`.
    pub fn roll(
        &self,
        breaking: &Breaking<'_>,
        blocks: &BlockRegistry,
        items: &ItemRegistry,
        _unit: &mut dyn FnMut() -> f64,
    ) -> Vec<Slot> {
        let drop = blocks.short_name(breaking.state).and_then(harvest_drop);
        let stack = drop.and_then(|(name, count)| {
            Some(Slot {
                count,
                item_id: i32::from(items.index(&name)?),
                ..Slot::empty()
            })
        });
        stack.into_iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_tables_the_short_list_decides() {
        let blocks = br#"{"minecraft:air": {"states": [{"id": 0, "default": true}]},
            "minecraft:stone": {"states": [{"id": 1, "default": true}]},
            "minecraft:glass": {"states": [{"id": 2, "default": true}]},
            "minecraft:dirt": {"states": [{"id": 3, "default": true}]}}"#;
        let items = br#"{"minecraft:cobblestone": {}, "minecraft:glass": {}}"#;
        let blocks = BlockRegistry::from_blocks_report(blocks).unwrap();
        let items = ItemRegistry::from_items_report(items).unwrap();
        let left = |state, tool| {
            let breaking = Breaking {
                state,
                below: None,
                above: None,
                tool,
                by_entity: true,
                blast: None,
            };
            LootTables::default().roll(&breaking, &blocks, &items, &mut || 0.5)
        };
        let silk = Tool {
            item: "minecraft:diamond_pickaxe",
            enchantments: &[("minecraft:silk_touch", 1)],
        };
        let cobblestone = Slot {
            count: 1,
            item_id: i32::from(items.index("minecraft:cobblestone").unwrap()),
            ..Slot::empty()
        };
        for tool in [Tool::default(), silk] {
            assert_eq!(left(1, tool), std::slice::from_ref(&cobblestone));
            assert_eq!(left(2, tool), []);
            assert_eq!(left(3, tool), [], "an item the registry does not know");
            assert_eq!(left(99, tool), [], "a state that does not exist");
        }
    }
}
