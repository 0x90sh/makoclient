//! What a dug block leaves behind for everybody. Which block leaves water was asked block by block
//! (`left_water_1211.rs` of the difftest); here is what goes with it.

use super::*;

const BLOCKS: &[u8] = br#"{
    "minecraft:air": {"states": [{"id": 0, "default": true}]},
    "minecraft:stone": {"states": [{"id": 1, "default": true}]},
    "minecraft:water": {"states": [
        {"id": 86, "default": true, "properties": {"level": "0"}},
        {"id": 89, "properties": {"level": "3"}}
    ]},
    "minecraft:lava": {"states": [{"id": 102, "default": true, "properties": {"level": "0"}}]},
    "minecraft:oak_slab": {"states": [
        {"id": 200, "properties": {"type": "bottom", "waterlogged": "true"}},
        {"id": 201, "default": true, "properties": {"type": "bottom", "waterlogged": "false"}}
    ]},
    "minecraft:tall_seagrass": {"states": [
        {"id": 210, "properties": {"half": "upper"}},
        {"id": 211, "default": true, "properties": {"half": "lower"}}
    ]},
    "minecraft:small_dripleaf": {"states": [
        {"id": 220, "properties": {"facing": "north", "half": "upper", "waterlogged": "true"}},
        {"id": 221, "properties": {"facing": "north", "half": "upper", "waterlogged": "false"}},
        {"id": 222, "properties": {"facing": "north", "half": "lower", "waterlogged": "true"}},
        {"id": 223, "default": true, "properties": {"facing": "north", "half": "lower", "waterlogged": "false"}}
    ]},
    "minecraft:oak_door": {"states": [
        {"id": 230, "default": true, "properties": {"facing": "north", "half": "lower"}},
        {"id": 231, "properties": {"facing": "north", "half": "upper"}}
    ]},
    "minecraft:chest": {"states": [
        {"id": 240, "properties": {"facing": "north", "type": "single", "waterlogged": "true"}},
        {"id": 241, "default": true, "properties": {"facing": "north", "type": "single", "waterlogged": "false"}},
        {"id": 242, "properties": {"facing": "north", "type": "left", "waterlogged": "true"}},
        {"id": 243, "properties": {"facing": "north", "type": "right", "waterlogged": "true"}}
    ]}
}"#;
const WATER: u32 = 86;
const WET_SLAB: u32 = 200;
const AT: BlockPos = BlockPos { x: 2, y: -60, z: 0 };
const ABOVE: BlockPos = BlockPos { x: 2, y: -59, z: 0 };

fn joined(game_mode: GameMode) -> (Session, ServerWorld) {
    let config = ServerConfig {
        game_mode,
        items: Arc::new(ItemRegistry::from_items_report(CRAFT_ITEMS).unwrap()),
        blocks: Arc::new(BlockRegistry::from_blocks_report(BLOCKS).unwrap()),
        ..Default::default()
    };
    let mut session = Session::new(config);
    let mut world = world();
    join(&mut session, &mut world);
    move_to(&mut session, &mut world, 0.5, -60.0, 0.5, 1);
    (session, world)
}

fn put(world: &mut ServerWorld, at: BlockPos, state: u32) {
    assert!(world.set_block(at.x, at.y, at.z, state));
}

fn there(world: &mut ServerWorld, at: BlockPos) -> Option<u32> {
    world.block(at.x, at.y, at.z)
}

fn updates(out: &Output) -> Vec<(BlockPos, i32)> {
    let packets = out.broadcast.iter();
    packets
        .filter_map(|packet| play_cb::BlockUpdate::decode(packet).ok())
        .map(|update| (update.location, update.block_state))
        .collect()
}

#[test]
fn a_wet_block_becomes_water_in_one_step() {
    for mode in [GameMode::Creative, GameMode::Survival] {
        let (mut session, mut world) = joined(mode);
        put(&mut world, AT, WET_SLAB);
        let mut out = dig(&mut session, &mut world, AT, 1);
        if mode == GameMode::Survival {
            assert!(out.broadcast.is_empty());
            ticks(&mut session, 200);
            out = action(&mut session, &mut world, ACTION_STOP_DESTROY, AT, 2);
        }
        assert_eq!(there(&mut world, AT), Some(WATER), "{mode:?}");
        assert_eq!(updates(&out), [(AT, WATER as i32)], "{mode:?}: never air");
        let first = hud_cb::LevelEvent::decode(&out.broadcast[0]).unwrap();
        assert_eq!(
            (first.event, first.location, first.data),
            (LEVEL_EVENT_BLOCK_BREAK, AT, WET_SLAB as i32),
            "{mode:?}"
        );
    }
}

#[test]
fn each_half_leaves_its_own_water() {
    for (lower, upper, left) in [
        (211, 210, [WATER; 2]),
        (222, 220, [WATER; 2]),
        (222, 221, [WATER, AIR]),
        (230, 231, [AIR; 2]),
    ] {
        for hit in [AT, ABOVE] {
            let (mut session, mut world) = joined(GameMode::Creative);
            put(&mut world, AT, lower);
            put(&mut world, ABOVE, upper);
            let out = dig(&mut session, &mut world, hit, 1);
            let found = [AT, ABOVE].map(|at| there(&mut world, at).unwrap());
            assert_eq!(found, left, "{lower} and {upper}, hit at {}", hit.y);
            assert_eq!(updates(&out).len(), 2, "one for each half");
        }
    }
}

#[test]
fn nobody_digs_water_or_lava() {
    for mode in [GameMode::Creative, GameMode::Survival] {
        for fluid in [WATER, 89, 102] {
            let (mut session, mut world) = joined(mode);
            put(&mut world, AT, fluid);
            let mut out = dig(&mut session, &mut world, AT, 1);
            if mode == GameMode::Survival {
                ticks(&mut session, 200);
                out = action(&mut session, &mut world, ACTION_STOP_DESTROY, AT, 2);
            }
            assert_eq!(there(&mut world, AT), Some(fluid));
            assert!(out.broadcast.is_empty() && out.broken.is_none());
            assert!(out.drops.is_empty());
            // The digger hears what is there, in case its client thought otherwise.
            assert_eq!(
                ids(&out),
                [play_cb::BlockUpdate::ID, AcknowledgeBlockChange::ID]
            );
            let shown = play_cb::BlockUpdate::decode(&out.own[0]).unwrap();
            assert_eq!((shown.location, shown.block_state), (AT, fluid as i32));
        }
    }
}

#[test]
fn a_chest_in_water_gives_back_all_it_holds() {
    for mode in [GameMode::Creative, GameMode::Survival] {
        let (mut session, mut world) = joined(mode);
        // The left half looks north and has the right one in the east.
        let other = BlockPos { x: 3, ..AT };
        put(&mut world, AT, 242);
        put(&mut world, other, 243);
        let planks = item(&session, "minecraft:oak_planks");
        for (at, count) in [(AT, 5), (other, 9)] {
            let mut rows = vec![Slot::empty(); 27];
            rows[0] = stack(planks, count);
            rows[26] = stack(planks, count + 1);
            session.chests().set((at.x, at.y, at.z), &rows);
        }
        let out = if mode == GameMode::Creative {
            dig(&mut session, &mut world, AT, 1)
        } else {
            mine(&mut session, &mut world, AT, 1)
        };
        let planks_out = out.drops.iter().filter(|d| d.stack.item_id == planks);
        let counts: Vec<i32> = planks_out.map(|drop| drop.stack.count).collect();
        assert_eq!(counts, [5, 6], "{mode:?}");
        assert_eq!(there(&mut world, AT), Some(WATER));
        // The half that stays keeps its items and its water.
        assert_eq!(there(&mut world, other), Some(240));
        let kept = session.chests().slots((other.x, other.y, other.z));
        assert_eq!(kept.iter().map(|slot| slot.count).sum::<i32>(), 19);
    }
}

#[test]
fn who_stands_in_the_cell_stays_unhurt() {
    let (mut session, mut world) = joined(GameMode::Survival);
    let feet = BlockPos { x: 0, ..AT };
    put(&mut world, feet, WET_SLAB);
    move_to(&mut session, &mut world, 0.5, -59.5, 0.5, 1);
    let health = session.vitals.health;
    let out = mine(&mut session, &mut world, feet, 1);
    assert_eq!(there(&mut world, feet), Some(WATER));
    assert_eq!(session.position(), [0.5, -59.5, 0.5]);
    assert!(
        !ids(&out).contains(&play_cb::SyncPosition::ID),
        "nobody is put elsewhere"
    );
    move_to(&mut session, &mut world, 0.5, -59.8, 0.5, 0);
    move_to(&mut session, &mut world, 0.5, -60.0, 0.5, 1);
    for _ in 0..40 {
        session.tick(&mut Output::default()).unwrap();
        let out = &mut Output::default();
        session.environment_tick(&mut world, false, out).unwrap();
    }
    assert_eq!(session.vitals.health, health);
}
