//! Shulker boxes: the item that comes back for a broken one, when the lid has room to open, and the
//! lock (`1.21.11-own-boxes`, run 53168524547; `1.21.11-own-boxes-more`, run 53171417460).

use mako_physics_v774::collision::{classify_block, push_block_boxes};
use mako_physics_v774::{Aabb, Direction};
use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::play::BlockPos;
use mako_protocol::v774::slot::{DataComponent, Slot};
use mako_world_v774::{BlockRegistry, ItemRegistry};

use super::session::{MAX_GUEST_STACK, data_size};
use super::world::ServerWorld;

pub fn is_box(block: &str) -> bool {
    block.ends_with("shulker_box")
}

/// What the loot table of a box takes over from the block.
fn is_handed_back(component: &DataComponent) -> bool {
    matches!(
        component,
        DataComponent::CustomName(_) | DataComponent::Lock(_) | DataComponent::ContainerLoot(_)
    )
}

/// The box `block` as the item it breaks into, with `held` in it; `kept` is the item it came from.
/// In Creative an empty one is gone, and any other keeps all its data. More than the file of a player
/// can take in one item lies beside it, because it would be saved without.
pub fn broken(
    block: &str,
    mut held: Vec<Slot>,
    kept: Option<Slot>,
    creative: bool,
    items: &ItemRegistry,
) -> Vec<Slot> {
    while held.last().is_some_and(Slot::is_empty) {
        held.pop();
    }
    if creative && held.is_empty() {
        return Vec::new();
    }
    let Some(item_id) = items.index(&format!("minecraft:{block}")) else {
        held.retain(|slot| !slot.is_empty());
        return held;
    };
    let mut item = Slot {
        count: 1,
        item_id: i32::from(item_id),
        ..kept.unwrap_or_else(Slot::empty)
    };
    if !creative {
        item.added.retain(is_handed_back);
        item.removed.clear();
    }
    if !held.is_empty() {
        item.added.push(DataComponent::Container(held));
    }
    item.added.sort_by_key(DataComponent::id);
    if data_size(&item).is_some_and(|bytes| bytes <= MAX_GUEST_STACK) {
        return vec![item];
    }
    let mut loose = Vec::new();
    for component in &mut item.added {
        if let DataComponent::Container(held) = component {
            loose = std::mem::take(held);
        }
    }
    item.added
        .retain(|component| !matches!(component, DataComponent::Container(_)));
    loose.retain(|slot| !slot.is_empty());
    loose.insert(0, item);
    loose
}

/// Whether the lid can open: by half a block, in the direction the box faces.
pub fn has_room(registry: &BlockRegistry, world: &mut ServerWorld, pos: BlockPos) -> bool {
    let state = world.block(pos.x, pos.y, pos.z);
    let facing = state.and_then(|state| registry.property(state, "facing"));
    let ahead = match facing {
        Some("down") => Direction::Down,
        Some("north") => Direction::North,
        Some("south") => Direction::South,
        Some("west") => Direction::West,
        Some("east") => Direction::East,
        _ => Direction::Up,
    };
    let (dx, dy, dz) = ahead.offset();
    let (x, y, z) = (pos.x + dx, pos.y + dy, pos.z + dz);
    // The far half of the cell before the lid stays free.
    let near = |step: i32| if step < 0 { 0.5 } else { 0.0 };
    let far = |step: i32| if step > 0 { 0.5 } else { 1.0 };
    let (fx, fy, fz) = (f64::from(x), f64::from(y), f64::from(z));
    let lid = Aabb::new(
        fx + near(dx),
        fy + near(dy),
        fz + near(dz),
        fx + far(dx),
        fy + far(dy),
        fz + far(dz),
    );
    let before = world.block(x, y, z);
    if before.and_then(|state| registry.short_name(state)) == Some("scaffolding") {
        // It stops nobody who is inside, so it has no shape here, but it stops the lid.
        return false;
    }
    let mut boxes = Vec::new();
    // A fence reaches into the cell above it.
    for y in [y - 1, y]
        .into_iter()
        .filter(|&below| (x, below, z) != (pos.x, pos.y, pos.z))
    {
        if let Some(state) = world.block(x, y, z) {
            push_block_boxes(classify_block(registry, state), x, y, z, &mut boxes);
        }
    }
    !boxes.iter().any(|one| one.intersects(&lid))
}

/// Whether `held` opens the lock. What a lock can ask beside the kind of the item is not known here,
/// so such a one stays shut.
pub fn unlocks(lock: &Nbt, held: &Slot, items: &ItemRegistry) -> bool {
    let Nbt::Compound(asked) = lock else {
        return false;
    };
    let name = u16::try_from(held.item_id)
        .ok()
        .filter(|_| !held.is_empty())
        .and_then(|id| items.name(id));
    let is_it = |wanted: &Nbt| {
        let wanted = wanted.as_str();
        wanted.is_some() && wanted == name
    };
    asked
        .iter()
        .all(|(key, value)| match (key.as_str(), value) {
            ("items", Nbt::List(names)) => names.iter().any(is_it),
            ("items", one) => is_it(one),
            _ => false,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items() -> ItemRegistry {
        let report = br#"{"minecraft:air": {}, "minecraft:stick": {}, "minecraft:apple": {},
            "minecraft:shulker_box": {}}"#;
        ItemRegistry::from_items_report(report).unwrap()
    }

    fn stack(name: &str) -> Slot {
        Slot {
            count: 1,
            item_id: i32::from(items().index(name).unwrap()),
            ..Slot::empty()
        }
    }

    #[test]
    fn a_lock_opens_for_the_item_it_names() {
        let (stick, apple) = (stack("minecraft:stick"), stack("minecraft:apple"));
        let text = |name: &str| Nbt::String(name.into());
        let lock = |entries: Vec<(&str, Nbt)>| {
            let entries = entries.into_iter().map(|(key, value)| (key.into(), value));
            Nbt::Compound(entries.collect())
        };
        let one = lock(vec![("items", text("minecraft:stick"))]);
        let opens = |lock: &Nbt, held: &Slot| unlocks(lock, held, &items());
        assert!(opens(&one, &stick));
        assert!(!opens(&one, &apple));
        assert!(!opens(&one, &Slot::empty()));
        let names = ["minecraft:apple", "minecraft:stick"].map(text).to_vec();
        assert!(opens(&lock(vec![("items", Nbt::List(names))]), &stick));
        let more = vec![("items", text("minecraft:stick")), ("count", Nbt::Int(3))];
        assert!(!opens(&lock(more), &stick));
        assert!(!opens(&text("minecraft:stick"), &stick));
    }

    /// Something in it no packet can hold, so neither can the item.
    #[test]
    fn what_cannot_be_written_lies_beside_the_box() {
        let nested = (0..40).fold(stack("minecraft:apple"), |inner, _| Slot {
            added: vec![DataComponent::BundleContents(vec![inner])],
            ..stack("minecraft:stick")
        });
        for creative in [false, true] {
            let held = vec![Slot::empty(), nested.clone(), Slot::empty()];
            let out = broken("shulker_box", held, None, creative, &items());
            assert_eq!(out, [stack("minecraft:shulker_box"), nested.clone()]);
        }
    }
}
