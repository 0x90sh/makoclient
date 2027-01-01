//! How long the check takes.
use std::time::{Duration, Instant};

use mako_protocol::packet::Packet;
use mako_protocol::v774::slot::serverbound::SetCreativeModeSlot;
use mako_protocol::v774::slot::{DataComponent, Slot};
use mako_world_v774::ItemRegistry;

use super::data_size;
use super::made::{Check, MOST_LEVELS};

fn stack(item_id: i32, added: Vec<DataComponent>) -> Slot {
    Slot {
        count: 1,
        item_id,
        added,
        removed: Vec::new(),
    }
}

fn best(mut run: impl FnMut()) -> Duration {
    (0..5)
        .map(|_| {
            let begun = Instant::now();
            run();
            begun.elapsed()
        })
        .min()
        .unwrap()
}

#[test]
fn cost() {
    let names = ["air", "dirt", "bundle", "crossbow"];
    let listing = names.map(|name| (format!("minecraft:{name}"), 64, serde_json::Map::new()));
    let items = ItemRegistry::from_listing(listing.into_iter());
    let mut lines = Vec::new();
    for (what, pad, depth, leaves, chains) in [
        ("2 MiB, nested", 240, 8, 49, 71),
        ("2 MiB, flat", 240, 0, 1, 4090),
        ("512 KiB, nested", 55, 8, 49, 71),
        ("no padding, nested", 0, 8, 49, 71),
        ("no padding, flat", 0, 0, 1, 4090),
    ] {
        let mut leaf = stack(1, vec![DataComponent::Unbreakable; pad]);
        leaf.added.push(DataComponent::MaxStackSize(99));
        leaf.removed = vec![100; pad];
        let chain = if depth == 0 {
            leaf.clone()
        } else {
            let first = stack(
                2,
                vec![DataComponent::BundleContents(vec![leaf.clone(); leaves])],
            );
            (1..depth).fold(first, |inner, _| {
                stack(2, vec![DataComponent::BundleContents(vec![inner])])
            })
        };
        let item = stack(
            3,
            vec![DataComponent::ChargedProjectiles(vec![chain; chains])],
        );
        let packet = SetCreativeModeSlot { slot: 36, item };
        let bytes = packet.encode().unwrap();
        let item = packet.item;
        let decode = best(|| drop(SetCreativeModeSlot::decode(&bytes).unwrap()));
        let mut passed = false;
        let check = best(|| passed = Check::new(&items).passes(&item, MOST_LEVELS));
        let size = best(|| assert!(data_size(&item).is_some()));
        lines.push(format!(
            "COST {what}: {} bytes, passes {passed}, decode {decode:?}, check {check:?}, size {size:?}",
            bytes.len()
        ));
    }
    panic!("{}", lines.join("\n"));
}
