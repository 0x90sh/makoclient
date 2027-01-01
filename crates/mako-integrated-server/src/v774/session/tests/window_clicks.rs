//! Packets that name another window than the open one, and the middle click of Creative Mode.

use mako_world_v774::menu_click::MODE_SWAP;

use super::*;

const CHEST_AT: BlockPos = BlockPos { x: 2, y: -61, z: 0 };
const CHEST_ROW_SLOT: i16 = 4;
const HOTBAR_IN_CHEST: i16 = 54;
const BUTTON_MIDDLE: i8 = 2;
const PLANKS: i32 = 25;

/// A player with 5 planks in the hand who has opened a chest with 20.
fn at_an_open_chest() -> (Session, ServerWorld) {
    let config = chest_config();
    let mut world = world();
    assert!(world.set_block(CHEST_AT.x, CHEST_AT.y, CHEST_AT.z, CHEST_BLOCK));
    let mut session = chest_session(&config, &mut world);
    let planks = item(&session, "minecraft:oak_planks");
    session.inventory.player_slots[36] = stack(planks, 5);
    let mut rows = vec![Slot::empty(); 27];
    rows[CHEST_ROW_SLOT as usize] = stack(planks, 20);
    let key = (CHEST_AT.x, CHEST_AT.y, CHEST_AT.z);
    session.chests().set(key, &rows);
    place(&mut session, &mut world, CHEST_AT, 1, 1);
    (session, world)
}

fn in_the_chest(session: &Session) -> i32 {
    let rows = session.chests().slots((CHEST_AT.x, CHEST_AT.y, CHEST_AT.z));
    rows.iter().map(|slot| slot.count).sum()
}

/// All items of the chest and the player, with those on the cursor.
fn everything(session: &Session) -> i32 {
    let carried = session.inventory.player_slots.iter();
    let carried = carried.chain([&session.inventory.cursor]);
    in_the_chest(session) + carried.map(|slot| slot.count).sum::<i32>()
}

fn thrown(out: &Output) -> i32 {
    out.drops.iter().map(|drop| drop.stack.count).sum()
}

#[test]
fn a_click_in_the_own_menu_neither_doubles_nor_loses_items_of_an_open_chest() {
    let clicks = [
        (CHEST_ROW_SLOT, CLICK_LEFT, MODE_QUICK_MOVE),
        (HOTBAR_IN_CHEST, CLICK_LEFT, MODE_QUICK_MOVE),
        (CHEST_ROW_SLOT, CLICK_LEFT, MODE_PICKUP),
        (CHEST_ROW_SLOT, 3, MODE_SWAP),
        (CHEST_ROW_SLOT, 1, MODE_THROW),
    ];
    let counted = clicks.map(|(slot, button, mode)| {
        let (mut session, mut world) = at_an_open_chest();
        assert_eq!(everything(&session), PLANKS);
        // Names window 0 and the state the server knows for it.
        let out = menu_click(&mut session, &mut world, slot, button, mode);
        (everything(&session) + thrown(&out), in_the_chest(&session))
    });
    assert_eq!(counted, [(PLANKS, 20); 5], "all items, those in the chest");
}

#[test]
fn a_refused_click_is_answered_and_the_chest_goes_on() {
    let (mut session, mut world) = at_an_open_chest();
    let planks = item(&session, "minecraft:oak_planks");
    let out = menu_click(&mut session, &mut world, 36, CLICK_LEFT, MODE_PICKUP);
    let content = inventory_content(&out);
    assert_eq!(content.container_id, 0);
    assert_eq!(content.items[36], stack(planks, 5));
    assert!(content.carried_item.is_empty());
    chest_click(&mut session, &mut world, CHEST_ROW_SLOT, MODE_QUICK_MOVE);
    assert_eq!(in_the_chest(&session), 0);
    assert_eq!(total(&session, planks), PLANKS);
}

#[test]
fn no_packet_for_another_window_changes_how_much_there_is() {
    let (mut session, mut world) = at_an_open_chest();
    let planks = item(&session, "minecraft:oak_planks");
    let mut on_the_ground = 0;
    let mut check = |session: &Session, out: Output, what: &str| {
        on_the_ground += thrown(&out);
        assert_eq!(everything(session) + on_the_ground, PLANKS, "{what}");
    };
    let out = chest_click(&mut session, &mut world, HOTBAR_IN_CHEST, MODE_PICKUP);
    check(&session, out, "five on the cursor");
    for container_id in [0, 77] {
        let place = play_sb::PlaceRecipe {
            container_id,
            recipe: 0,
            make_all: true,
        };
        let out = feed(&mut session, &mut world, &place);
        check(&session, out, "recipe book");
        let click = ContainerClick {
            container_id,
            state_id: 0,
            slot: CHEST_ROW_SLOT,
            button: CLICK_LEFT,
            mode: MODE_QUICK_MOVE,
            changed_slots: Vec::new(),
            cursor: None,
        };
        let out = feed(&mut session, &mut world, &click);
        check(&session, out, "click");
        let out = feed(&mut session, &mut world, &CloseContainer { container_id });
        check(&session, out, "close");
    }
    let wish = SetCreativeModeSlot {
        slot: 40,
        item: stack(planks, 64),
    };
    let out = feed(&mut session, &mut world, &wish);
    check(&session, out, "creative slot in survival");
    for status in [ACTION_SWAP_HANDS, ACTION_SWAP_HANDS, ACTION_DROP_ITEM] {
        let out = action(&mut session, &mut world, status, CHEST_AT, 0);
        check(&session, out, "key in the world");
    }
    for slot in [CHEST_ROW_SLOT, HOTBAR_IN_CHEST] {
        let out = chest_click(&mut session, &mut world, slot, MODE_QUICK_MOVE);
        check(&session, out, "the chest itself");
    }
}

#[test]
fn a_middle_click_at_a_crafting_table_copies_a_stack_in_creative_only() {
    for (mode, copied) in [(PlayerMode::Creative, 64), (PlayerMode::Survival, 0)] {
        let (mut session, mut world) = crafting_session();
        session.mode = mode;
        let log = item(&session, "minecraft:oak_log");
        session.inventory.player_slots[36] = stack(log, 3);
        open_table(&mut session, &mut world);
        let out = menu_click(&mut session, &mut world, 37, BUTTON_MIDDLE, MODE_CLONE);
        assert_eq!(session.inventory.player_slots[36], stack(log, 3));
        assert_eq!(session.inventory.cursor.count, copied, "{mode:?}");
        let told = out
            .own
            .iter()
            .find(|p| packet_id(p).unwrap() == SetCursorItem::ID)
            .map(|p| SetCursorItem::decode(p).unwrap())
            .unwrap();
        assert_eq!(told.item, session.inventory.cursor, "{mode:?}");
    }
}

/// The store of all containers can take no more: whatever the player clicks, the stack stays theirs.
#[test]
fn a_full_store_gives_every_stack_back() {
    const STICKS: i32 = 7;
    for (slot, mode) in [(HOTBAR_IN_CHEST, MODE_QUICK_MOVE), (0, MODE_SWAP)] {
        let (mut session, mut world) = at_an_open_chest();
        let stick = item(&session, "minecraft:stick");
        session.inventory.player_slots[36] = stack(stick, STICKS);
        session.chests().fill_up();
        let before = session.inventory.player_slots.clone();
        let out = chest_click(&mut session, &mut world, slot, mode);
        assert_eq!(session.inventory.player_slots, before, "{mode}");
        assert!(session.inventory.cursor.is_empty());
        assert_eq!((in_the_chest(&session), thrown(&out)), (20, 0), "{mode}");
        // The player is told how it is.
        let window = ContainerSetContent::decode(out.own.last().unwrap()).unwrap();
        assert_eq!(window.items[HOTBAR_IN_CHEST as usize], stack(stick, STICKS));
        // What was in there can still be taken.
        chest_click(&mut session, &mut world, CHEST_ROW_SLOT, MODE_QUICK_MOVE);
        assert_eq!(in_the_chest(&session), 0);
    }
}
