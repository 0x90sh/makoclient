//! Pressure plates and tripwire as on the real 1.21.11 server (`1.21.11-redstone-plates`).

use mako_world_v774::Dimension;

use super::block_tests::{Stage, config, state_of};
use super::hostile_tests::{OWNER, joining};
use super::tests::state_with;
use super::*;

const SCENES: &str = "1.21.11-redstone-plates";

fn plays(scene: &str) {
    Stage::set(SCENES, scene).check(&[]);
}

#[test]
fn a_pressed_plate_that_goes_tells_what_it_powered() {
    plays("plates_gone");
}

#[test]
fn strings_join_hooks() {
    plays("strings_by_chance_0");
    plays("strings_by_chance_1");
    plays("strings_by_chance_2");
}

/// Somebody stands on a plate (`who_presses` and `plate_steps`, run 53192512794, not in the repository:
/// our `/summon` reads no tags). An item presses wood and both weighted plates and not stone. The plate comes
/// back at the next look after the item is gone: every 20 ticks, a weighted one every 10.
#[test]
fn an_item_presses_wood_and_weighted_plates() {
    let plates = [
        ("oak_pressure_plate", "powered", "true", "false", 20),
        ("stone_pressure_plate", "powered", "false", "false", 20),
        ("light_weighted_pressure_plate", "power", "1", "0", 10),
        ("heavy_weighted_pressure_plate", "power", "1", "0", 10),
    ];
    for (name, key, pressed, free, look) in plates {
        let config = config();
        let blocks = config.blocks.clone();
        let item_id = config.items.index("minecraft:stone").unwrap();
        let mut world = ServerWorld::flat(Dimension::OVERWORLD, FlatBlocks::from_registry(&blocks));
        world.set_registry(blocks.clone());
        assert!(world.set_block(0, 3, 0, state_of(&blocks, "stone")));
        assert!(world.set_block(0, 4, 0, state_of(&blocks, name)));
        let mut state = state_with(config, world);
        let (tx, _owner) = crossbeam_channel::unbounded();
        state.handle(Inbound::Open(OWNER, Outlet::new(tx, None), None));
        for payload in joining("Owner", 7) {
            state.handle(Inbound::Packet(OWNER, payload));
        }
        state.spawn_drops(vec![ItemDrop {
            stack: Slot {
                count: 1,
                item_id: i32::from(item_id),
                ..Slot::empty()
            },
            position: [0.5, 4.3, 0.5],
            velocity: [0.0; 3],
            pickup_delay: 32_767,
        }]);
        let shown = |state: &mut State| {
            let now = state.world.block(0, 4, 0).unwrap();
            blocks.property(now, key).unwrap().to_owned()
        };
        for _ in 0..30 {
            state.tick();
        }
        assert_eq!(shown(&mut state), pressed, "{name} with an item on it");
        state.items = ItemEntities::new();
        for _ in 0..=look {
            state.tick();
        }
        assert_eq!(shown(&mut state), free, "{name} after the item is gone");
    }
}
