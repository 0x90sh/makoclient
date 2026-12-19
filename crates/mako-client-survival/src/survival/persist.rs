use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use mako_integrated_server::{SavedEnchantment, SavedSlot, SavedStack};
use mako_inventory::items::{is_known, max_damage, max_stack};
use mako_world::inventory::{Enchantment, PLAYER_WINDOW_SLOTS};
use mako_world::{Inventory, ItemStack};

const MAX_ENCHANTMENTS: usize = 16;
const MAX_ENCHANTMENT_ID: i64 = 255;
const MAX_TAG_BYTES: usize = 32 * 1024;
const MAX_DYE: i64 = 0x00ff_ffff;
pub const MAX_COORD: f64 = 3.0e7;

pub fn saved_stack(stack: &ItemStack) -> SavedStack {
    SavedStack {
        item: i64::from(stack.item),
        count: i64::from(stack.count),
        damage: i64::from(stack.damage),
        enchantments: stack
            .enchantments
            .iter()
            .map(|e| SavedEnchantment {
                id: i64::from(e.id),
                level: i64::from(e.level),
            })
            .collect(),
        dye: stack.dye.map(i64::from),
        tag_hash: stack.tag_hash,
        tag: stack
            .raw_tag
            .as_deref()
            .filter(|raw| raw.len() <= MAX_TAG_BYTES)
            .map(|raw| STANDARD.encode(raw)),
    }
}

pub fn restored_stack(saved: &SavedStack) -> Option<ItemStack> {
    let item = u16::try_from(saved.item).ok().filter(|id| is_known(*id))?;
    if saved.count < 1 {
        return None;
    }
    let count = saved.count.min(i64::from(max_stack(item).max(1))) as u8;
    let ceiling = match max_damage(item) {
        0 => i64::from(i16::MAX),
        wear => i64::from(wear),
    };
    let damage = saved.damage.clamp(0, ceiling) as i16;
    let mut stack = ItemStack::new(item, count, damage);
    stack.enchantments = saved
        .enchantments
        .iter()
        .filter(|e| {
            (0..=MAX_ENCHANTMENT_ID).contains(&e.id) && (1..=i64::from(i16::MAX)).contains(&e.level)
        })
        .take(MAX_ENCHANTMENTS)
        .map(|e| Enchantment {
            id: e.id as i16,
            level: e.level as i16,
        })
        .collect();
    stack.dye = saved
        .dye
        .filter(|dye| (0..=MAX_DYE).contains(dye))
        .map(|dye| dye as u32);
    stack.raw_tag = saved
        .tag
        .as_deref()
        .filter(|text| text.len() <= MAX_TAG_BYTES * 2)
        .and_then(|text| STANDARD.decode(text).ok())
        .filter(|raw| raw.len() <= MAX_TAG_BYTES)
        .map(Vec::into_boxed_slice);
    stack.skull_owner =
        mako_protocol::skull::item_owner(item, damage, stack.raw_tag.as_deref()).map(Arc::new);
    stack.tag_hash = if stack.raw_tag.is_some() || !stack.enchantments.is_empty() {
        saved.tag_hash
    } else {
        0
    };
    Some(stack)
}

pub fn saved_inventory(inventory: &Inventory) -> Vec<SavedSlot> {
    (0..PLAYER_WINDOW_SLOTS)
        .filter_map(|slot| {
            Some(SavedSlot {
                slot: slot as i64,
                stack: saved_stack(inventory.slot(slot)?),
            })
        })
        .collect()
}

pub fn restore_inventory(inventory: &mut Inventory, saved: &[SavedSlot], selected: i64) {
    inventory.clear();
    let mut taken = [false; PLAYER_WINDOW_SLOTS];
    for entry in saved {
        let Ok(slot) = usize::try_from(entry.slot) else {
            continue;
        };
        if slot >= PLAYER_WINDOW_SLOTS || taken[slot] {
            continue;
        }
        if let Some(stack) = restored_stack(&entry.stack) {
            taken[slot] = true;
            inventory.set_slot(slot, Some(stack));
        }
    }
    inventory.select(selected.clamp(0, 8) as u8);
}

pub fn finite_in_range(values: &[f64]) -> bool {
    values.iter().all(|v| v.is_finite() && v.abs() <= MAX_COORD)
}

#[cfg(test)]
mod tests {
    use mako_world::inventory::HOTBAR_START;

    use super::*;

    fn enchanted() -> ItemStack {
        let mut stack = ItemStack::new(276, 1, 12);
        stack.enchantments = vec![Enchantment { id: 16, level: 3 }];
        stack.tag_hash = 99;
        stack.raw_tag = Some(vec![10, 0, 0, 0].into_boxed_slice());
        stack
    }

    #[test]
    fn a_full_inventory_round_trips() {
        let mut inventory = Inventory::default();
        for slot in 0..PLAYER_WINDOW_SLOTS {
            inventory.set_slot(
                slot,
                Some(ItemStack::new(1 + slot as u16 % 4, 1 + slot as u8, 0)),
            );
        }
        inventory.set_slot(HOTBAR_START + 3, Some(enchanted()));
        let mut dyed = ItemStack::new(298, 1, 0);
        dyed.dye = Some(0x00ab_cdef);
        inventory.set_slot(5, Some(dyed));
        inventory.select(6);
        let json = serde_json::to_string(&saved_inventory(&inventory)).expect("json");
        let saved: Vec<SavedSlot> = serde_json::from_str(&json).expect("parse");
        let mut loaded = Inventory::default();
        restore_inventory(&mut loaded, &saved, 6);
        for slot in 0..PLAYER_WINDOW_SLOTS {
            assert_eq!(loaded.slot(slot), inventory.slot(slot), "slot {slot}");
        }
        assert_eq!(loaded.selected(), 6);
    }

    #[test]
    fn restoring_a_head_recovers_its_owner_from_the_saved_tag() {
        use mako_protocol::nbt::{Nbt, write_root};
        use mako_world::item_data::{ITEM_SKULL, PLAYER_SKULL};
        use mako_world::{SkullOwner, Worn};

        let mut head = ItemStack::new(ITEM_SKULL, 1, i16::from(PLAYER_SKULL));
        let mut tag = Vec::new();
        write_root(
            &mut tag,
            Some(&Nbt::Compound(vec![(
                "SkullOwner".into(),
                Nbt::String("Saved_Player".into()),
            )])),
        );
        head.raw_tag = Some(tag.into_boxed_slice());

        let restored = restored_stack(&saved_stack(&head)).unwrap();
        assert_eq!(restored.raw_tag, head.raw_tag);
        assert_eq!(
            Worn::from_stack(&restored).skull_owner.as_deref(),
            Some(&SkullOwner::Name("saved_player".into()))
        );
    }

    #[test]
    fn damaged_entries_are_dropped_or_clamped() {
        let entry = |slot: i64, item: i64, count: i64, damage: i64| SavedSlot {
            slot,
            stack: SavedStack {
                item,
                count,
                damage,
                ..SavedStack::default()
            },
        };
        let saved = vec![
            entry(0, 99_999, 1, 0),
            entry(1, -4, 1, 0),
            entry(2, 1, 0, 0),
            entry(3, 1, -5, 0),
            entry(4, 1, 500, 0),
            entry(5, 276, 1, -30),
            entry(6, 276, 1, 100_000),
            entry(45, 1, 1, 0),
            entry(-1, 1, 1, 0),
            entry(7, 1, 1, 0),
            entry(7, 2, 1, 0),
            SavedSlot {
                slot: 8,
                stack: SavedStack {
                    item: 276,
                    count: 1,
                    enchantments: vec![
                        SavedEnchantment { id: -1, level: 1 },
                        SavedEnchantment { id: 16, level: 0 },
                        SavedEnchantment { id: 16, level: 2 },
                    ],
                    dye: Some(-3),
                    tag: Some("not base64!".into()),
                    tag_hash: 5,
                    ..SavedStack::default()
                },
            },
        ];
        let mut inventory = Inventory::default();
        restore_inventory(&mut inventory, &saved, 400);
        for slot in [0, 1, 2, 3, 45] {
            assert!(
                inventory.slot(slot.min(44)).is_none() || slot == 45,
                "slot {slot}"
            );
        }
        assert_eq!(inventory.slot(4).map(|s| s.count), Some(max_stack(1)));
        assert_eq!(inventory.slot(5).map(|s| s.damage), Some(0));
        let sword_wear = i16::try_from(max_damage(276)).expect("wear");
        assert_eq!(inventory.slot(6).map(|s| s.damage), Some(sword_wear));
        assert_eq!(inventory.slot(7).map(|s| s.item), Some(1));
        let hurt = inventory.slot(8).expect("sword");
        assert_eq!(hurt.enchantments, vec![Enchantment { id: 16, level: 2 }]);
        assert_eq!(hurt.dye, None);
        assert!(hurt.raw_tag.is_none());
        assert_eq!(inventory.selected(), 8);
    }
}
