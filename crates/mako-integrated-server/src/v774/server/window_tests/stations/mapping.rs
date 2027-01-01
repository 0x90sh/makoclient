//! What a cartography table makes of maps.

use super::super::super::super::maps::MapStore;
use super::replay::{TO_THE_END, plays_like_the_real_one};
use super::*;

/// What is done to a map, as the component of the preview says it.
const LOCK: i32 = 0;
const SCALE: i32 = 1;

#[test]
fn a_cartography_table_works_like_the_real_one() {
    let scenes = [
        ("c1_zoom", 99),
        ("c2_copy", 144),
        ("c3_lock", 99),
        ("c4_full_paper", TO_THE_END),
    ];
    plays_like_the_real_one(CARTOGRAPHY, &scenes);
}

/// Puts two maps with the number `map` and two of `item` in. Returns the result and what two of them
/// became with a shift click.
fn work(seat: &mut Seat, map: i32, item: &str) -> (Slot, Vec<(i32, i32)>) {
    seat.order("clear @s");
    let stacks = [
        seat.with("filled_map", 2, vec![DataComponent::MapId(map)]),
        seat.stack(item, 2),
    ];
    seat.give((HOTBAR..).zip(stacks));
    seat.open();
    seat.click(30, LEFT, MODE_QUICK_MOVE);
    seat.click(31, LEFT, MODE_QUICK_MOVE);
    seat.ask();
    let result = seat.slots[2].clone();
    seat.click(2, LEFT, MODE_QUICK_MOVE);
    seat.ask();
    let made = seat.slots[3..].iter().filter(|slot| !slot.is_empty());
    let made = made.map(|slot| match slot.added[..] {
        [DataComponent::MapId(id)] => (id, slot.count),
        _ => panic!("{slot:?}"),
    });
    let made = made.collect();
    seat.close();
    (result, made)
}

/// The answers of the real server (scene `maps`).
#[test]
fn maps_grow_to_scale_four_and_a_locked_one_never_changes() {
    let mut seat = Seat::at(CARTOGRAPHY);
    // A first map of scale 1, as crafting makes it.
    let first = seat.server.state.config.maps.lock().unwrap().zoom_out(-1);
    let preview = |seat: &Seat, map, work| {
        let added = vec![
            DataComponent::MapId(map),
            DataComponent::MapPostProcessing(work),
        ];
        seat.with("filled_map", 1, added)
    };
    let mut map = first;
    for scale in 2..=4 {
        let (result, made) = work(&mut seat, map, "paper");
        assert_eq!(result, preview(&seat, map, SCALE));
        // Each is a map of its own. The later one lies further in front.
        assert_eq!(made, [(map + 2, 1), (map + 1, 1)]);
        let maps = seat.maps.split_off(0);
        let told: Vec<_> = maps
            .iter()
            .map(|map| (map.map_id, map.scale, map.locked))
            .collect();
        assert!(told.contains(&(map + 1, scale, false)), "{told:?}");
        assert!(told.contains(&(map + 2, scale, false)), "{told:?}");
        map += 2;
    }
    let nothing = (Slot::empty(), Vec::new());
    assert_eq!(work(&mut seat, map, "paper"), nothing, "scale 4");

    let (result, made) = work(&mut seat, first, "glass_pane");
    assert_eq!(result, preview(&seat, first, LOCK));
    let locked = map + 1;
    assert_eq!(made, [(locked + 1, 1), (locked, 1)]);
    let told: Vec<&MapItemData> = seat
        .maps
        .iter()
        .filter(|map| map.map_id == locked)
        .collect();
    assert!(!told.is_empty() && told.iter().all(|map| map.locked && map.scale == 1));
    assert_eq!(work(&mut seat, locked, "glass_pane"), nothing);
    assert_eq!(work(&mut seat, locked, "paper"), nothing);

    for known in [locked, map, first] {
        let (result, made) = work(&mut seat, known, "map");
        assert_eq!(
            result,
            seat.with("filled_map", 2, vec![DataComponent::MapId(known)])
        );
        assert_eq!(made, [(known, 4)]);
    }
    for item in ["paper", "map", "glass_pane"] {
        assert_eq!(
            work(&mut seat, 5000, item),
            nothing,
            "nobody knows this map"
        );
    }
}

#[test]
fn a_locked_map_stays_locked_in_the_save() {
    let mut seat = Seat::at(CARTOGRAPHY);
    let maps = seat.server.state.config.maps.clone();
    let first = maps.lock().unwrap().zoom_out(-1);
    let (_, made) = work(&mut seat, first, "glass_pane");
    let (locked, _) = made[0];
    let dir = tempfile::tempdir().unwrap();
    maps.lock().unwrap().save(dir.path()).unwrap();
    *maps.lock().unwrap() = MapStore::load(dir.path());
    assert!(work(&mut seat, locked, "paper").0.is_empty());
    assert!(!work(&mut seat, first, "paper").0.is_empty());
    // A file from before there were locked maps.
    std::fs::write(
        dir.path().join("maps.json"),
        r#"{"next_id":3,"scales":{"2":1}}"#,
    )
    .unwrap();
    *maps.lock().unwrap() = MapStore::load(dir.path());
    let (result, made) = work(&mut seat, 2, "paper");
    assert!(!result.is_empty());
    assert_eq!(made, [(4, 1), (3, 1)]);
}
