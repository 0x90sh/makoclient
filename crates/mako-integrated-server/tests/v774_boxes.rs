//! Shulker boxes: what lies in one, and the name of it, go into the item and back
//! (`1.21.11-own-boxes`, run 53168524547; `1.21.11-own-boxes-more`; two players: run 53169135405).
#![allow(clippy::unwrap_used)]

mod own_player;

use std::time::{Duration, Instant};

use mako_protocol::v774::entities::clientbound::{
    CloseContainer as ServerCloses, OpenScreen, SpawnEntity,
};
use mako_protocol::v774::hud::SoundHolder;
use mako_protocol::v774::hud::clientbound::{BlockEvent, Sound};
use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::play::BlockPos;
use mako_protocol::v774::slot::clientbound::ContainerSetContent;
use mako_protocol::v774::slot::{
    DataComponent, FilterableNbt, FilterableString, Slot, WrittenBookContent,
};
use own_player::{
    AT, HOTBAR, OFF_HAND, Place, Player, all, ground, packet, recorded, sorted, stack,
};
use serde_json::Value;

const ANSWERS: &str = "1.21.11-own-boxes/answers.json";
const SHULKER_OPEN: i32 = 1404;
const SHULKER_CLOSE: i32 = 1403;
const LEFT: i8 = 0;
const PICKUP: i32 = 0;
const SHIFT: i32 = 1;
const SWAP: i32 = 2;
const OFF_HAND_KEY: i8 = 40;
/// The third place of the hotbar in the window of a box.
const THIRD_IN_BOX: i16 = 27 + 27 + 2;
const THIRD: i16 = HOTBAR + 2;
const BOXES: [&str; 3] = [
    "shulker_box[facing=up]",
    "red_shulker_box[facing=up]",
    "blue_shulker_box[facing=up]",
];

fn apples(place: &Place) -> Slot {
    place.item("apple", 5)
}

/// A box with apples in its fourth place and a name.
fn lunch(place: &Place) -> Slot {
    let held = vec![Slot::empty(), Slot::empty(), Slot::empty(), apples(place)];
    Slot {
        added: vec![
            DataComponent::CustomName(Nbt::String("Mine".into())),
            DataComponent::Container(held),
        ],
        ..place.item("red_shulker_box", 1)
    }
}

fn told(title: &Nbt, kind: i32) -> String {
    format!("{kind} {title:?}")
}

#[test]
fn a_broken_box_is_the_item_it_was_recorded_as() {
    let answers = recorded(ANSWERS);
    let trips = answers["broken"].as_object().unwrap();
    assert_eq!(trips.len(), 10);
    // Digging takes its time, so everybody digs at once.
    std::thread::scope(|scope| {
        for (name, trip) in trips {
            scope.spawn(move || round_trip(name, trip));
        }
    });
}

fn round_trip(name: &str, trip: &Value) {
    let by_hand = name.contains("by_hand");
    let creative = trip["mode"] == "creative";
    let place = Place::new(&BOXES);
    let server = place.open();
    let player = Player::join(&server, 1);
    let item = stack(trip["item"].as_str().unwrap());
    player.put(HOTBAR, &item);
    player.put(THIRD, &apples(&place));
    if !creative {
        player.run("gamemode survival");
    }
    for (round, recorded) in trip["broken"].as_array().unwrap().iter().enumerate() {
        if round > 0 {
            // The one that lies there is as good as the one the recorded player picked up.
            player.run("gamemode creative");
            player.put(HOTBAR, &stack(recorded_stack(&trip["broken"][0])));
            player.put(THIRD, &Slot::empty());
            if !creative {
                player.run("gamemode survival");
            }
        }
        player.place();
        let left = if creative { 1 } else { 0 };
        assert_eq!(player.own(HOTBAR as usize).count, left, "{name}: the hand");
        let came = player.click_block(AT);
        let window = all::<OpenScreen>(&came);
        if let Some(title) = trip["titles"][0].as_str() {
            let real: OpenScreen = packet(title);
            let ours = window.first().map(|open| told(&open.title, open.kind));
            assert_eq!(ours, Some(told(&real.title, real.kind)), "{name}");
        }
        if by_hand {
            let (from, mode) = if round == 0 {
                (THIRD_IN_BOX, SHIFT)
            } else {
                (0, SHIFT)
            };
            player.click(from, LEFT, mode);
        }
        player.close();
        let came = if creative {
            player.break_block(AT)
        } else {
            player.dig_out(AT)
        };
        let real = recorded["stacks"].as_array().unwrap();
        let real: Vec<Slot> = real
            .iter()
            .map(|wire| sorted(&stack(wire.as_str().unwrap())))
            .collect();
        assert_eq!(ground(&came), real, "{name}, broken {} times", round + 1);
        if !real.is_empty() {
            let middle = [0.5, -59.5, 2.5];
            let centred = all::<SpawnEntity>(&came)
                .iter()
                .all(|item| item.position == middle);
            assert_eq!(centred, recorded["centred"].as_bool().unwrap(), "{name}");
        }
    }
    drop(player);
    server.shutdown().unwrap();
}

fn recorded_stack(broken: &Value) -> &str {
    broken["stacks"][0].as_str().unwrap()
}

/// Scene `20_box_gone`.
#[test]
fn commands_drop_a_box_whole_or_not_at_all() {
    let place = Place::new(&[
        BOXES[1],
        BOXES[2],
        "red_shulker_box[facing=east]",
        "tnt[unstable=false]",
    ]);
    let server = place.open();
    let player = Player::join(&server, 1);
    let whole = vec![sorted(&lunch(&place))];
    for (typed, dropped, inside) in [
        ("setblock 0 -60 2 air destroy", &whole, None),
        ("fill 0 -60 2 0 -60 2 stone destroy", &whole, None),
        ("setblock 0 -60 2 air", &Vec::new(), None),
        // The same box in another direction keeps everything, one of another colour nothing.
        (
            "setblock 0 -60 2 red_shulker_box[facing=east]",
            &Vec::new(),
            Some(true),
        ),
        (
            "setblock 0 -60 2 blue_shulker_box",
            &Vec::new(),
            Some(false),
        ),
    ] {
        player.run("setblock 0 -60 2 air");
        player.put(HOTBAR, &lunch(&place));
        player.place();
        assert_eq!(&ground(&player.run(typed)), dropped, "{typed}");
        if let Some(kept) = inside {
            let came = player.click_block(AT);
            let content = &all::<ContainerSetContent>(&came)[0];
            let expected = if kept { apples(&place) } else { Slot::empty() };
            assert_eq!(content.items[3], expected, "{typed}");
            let title = &all::<OpenScreen>(&came)[0].title;
            assert_eq!(*title == Nbt::String("Mine".into()), kept, "{typed}");
            player.close();
        }
    }
    drop(player);
    server.shutdown().unwrap();
}

/// Scene `20_box_gone`; the loot table of a box knows no chance to be lost in a blast.
#[test]
fn a_creeper_throws_a_box_out_whole() {
    let place = Place::new(&[BOXES[1]]);
    let server = place.open();
    let player = Player::join(&server, 1);
    player.put(HOTBAR, &lunch(&place));
    player.place();
    player.run("gamemode survival");
    player.run("summon creeper 0.5 -60 3.5");
    let until = Instant::now() + Duration::from_secs(15);
    let mut came = Vec::new();
    while place.block_name(&server, AT) != "air" && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(100));
        came.extend(player.rest());
    }
    came.extend(player.rest());
    assert_eq!(place.block_name(&server, AT), "air", "the creeper did it");
    let boxes = ["apple", "red_shulker_box"].map(|name| place.item(name, 1).item_id);
    let found: Vec<Slot> = ground(&came)
        .into_iter()
        .filter(|stack| boxes.contains(&stack.item_id))
        .collect();
    assert_eq!(found, [sorted(&lunch(&place))]);
    drop(player);
    server.shutdown().unwrap();
}

/// One of three blocks in a blast drops. Of a box that would be a second one, so there are enough of
/// them here to see it.
#[test]
fn every_box_in_a_blast_comes_out_once() {
    let place = Place::new(&[BOXES[1]]);
    let server = place.open();
    let player = Player::join(&server, 1);
    player.run("fill -3 -60 1 -2 -59 5 red_shulker_box");
    player.run("fill 2 -60 1 3 -59 5 red_shulker_box");
    player.run("gamemode survival");
    let standing = || {
        let cells = [-3, -2, 2, 3].into_iter().flat_map(|x| {
            (-60..=-59).flat_map(move |y| (1..=5).map(move |z| BlockPos { x, y, z }))
        });
        cells
            .filter(|&at| place.block_name(&server, at) == "red_shulker_box")
            .count()
    };
    let all = standing();
    assert_eq!(all, 40);
    player.run("summon creeper 0.5 -60 3.5");
    let until = Instant::now() + Duration::from_secs(15);
    let mut came = Vec::new();
    while standing() == all && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(100));
        came.extend(player.rest());
    }
    came.extend(player.rest());
    let gone = all - standing();
    assert!(gone >= 15, "{gone} boxes were in the blast");
    let kind = place.item("red_shulker_box", 1).item_id;
    let found = ground(&came);
    let found = found.iter().filter(|stack| stack.item_id == kind);
    assert_eq!(found.count(), gone);
    drop(player);
    server.shutdown().unwrap();
}

#[test]
fn a_box_and_its_name_are_saved() {
    let place = Place::new(&BOXES);
    let server = place.open();
    let player = Player::join(&server, 1);
    player.put(HOTBAR, &lunch(&place));
    player.place();
    // Another one, which has a name and nothing in it.
    let named = Slot {
        added: vec![DataComponent::CustomName(Nbt::String("Empty".into()))],
        ..place.item("blue_shulker_box", 1)
    };
    let beside = BlockPos { x: 1, ..AT };
    player.put(HOTBAR, &named);
    player.use_on(0, BlockPos { y: -61, ..beside }, 1);
    assert_eq!(place.block_name(&server, beside), "blue_shulker_box");
    drop(player);
    server.shutdown().unwrap();

    for _ in 0..2 {
        let server = place.open();
        let player = Player::join(&server, 1);
        let came = player.click_block(AT);
        let content = &all::<ContainerSetContent>(&came)[0];
        assert_eq!(content.items[3], apples(&place));
        player.close();
        let title = &all::<OpenScreen>(&player.click_block(beside))[0].title;
        assert_eq!(*title, Nbt::String("Empty".into()));
        player.close();
        drop(player);
        server.shutdown().unwrap();
    }
    let server = place.open();
    let player = Player::join(&server, 1);
    let first = ground(&player.run("setblock 0 -60 2 air destroy"));
    let second = ground(&player.run("setblock 1 -60 2 air destroy"));
    assert_eq!(first, [sorted(&lunch(&place))]);
    assert_eq!(second, [named]);
    drop(player);
    server.shutdown().unwrap();
}

/// Worlds from before have boxes that nobody could open, and a file without a word about them.
#[test]
fn a_box_of_an_old_world_opens_and_takes_things() {
    let place = Place::new(&[
        BOXES[1],
        "chest[facing=north,type=single,waterlogged=false]",
    ]);
    let server = place.open();
    let player = Player::join(&server, 1);
    player.run("setblock 0 -60 2 red_shulker_box");
    player.run("setblock 1 -60 2 chest");
    drop(player);
    server.shutdown().unwrap();
    let old = r#"{"format":1,"containers":[{"position":[1,-60,2],"items":[
        {"slot":4,"item":"minecraft:apple","count":5,"patch":{"version":1}}]}]}"#;
    std::fs::write(place.dir().join("containers.json"), old).unwrap();

    let server = place.open();
    let player = Player::join(&server, 1);
    let came = player.click_block(BlockPos { x: 1, ..AT });
    let chest = &all::<ContainerSetContent>(&came)[0];
    assert_eq!(chest.items[4], apples(&place));
    player.click(4, LEFT, SHIFT);
    player.close();
    let came = player.click_block(AT);
    assert_eq!(all::<OpenScreen>(&came).len(), 1, "the box opens");
    // The apples went to the last place of the hotbar.
    player.click(27 + 27 + 8, LEFT, SHIFT);
    player.close();
    drop(player);
    server.shutdown().unwrap();

    let server = place.open();
    let player = Player::join(&server, 1);
    let full = Slot {
        added: vec![DataComponent::Container(vec![apples(&place)])],
        ..place.item("red_shulker_box", 1)
    };
    assert_eq!(ground(&player.break_block(AT)), [full]);
    drop(player);
    server.shutdown().unwrap();
}

/// Scene `19_box_in_box`.
#[test]
fn a_box_does_not_go_into_a_box() {
    let place = Place::new(&BOXES);
    let server = place.open();
    let player = Player::join(&server, 1);
    player.run("setblock 0 -60 2 blue_shulker_box");
    let inner = lunch(&place);
    player.put(THIRD, &inner);
    let other = place.item("shulker_box", 1);
    player.put(OFF_HAND, &other);
    player.run("gamemode survival");
    player.click_block(AT);
    player.click(THIRD_IN_BOX, LEFT, SHIFT);
    player.click(THIRD_IN_BOX, LEFT, PICKUP);
    player.click(4, LEFT, PICKUP);
    player.click(THIRD_IN_BOX, LEFT, PICKUP);
    player.click(5, 2, SWAP);
    let came = player.click(6, OFF_HAND_KEY, SWAP);
    let content = all::<ContainerSetContent>(&came);
    let content = content.last().expect("the window answers");
    assert!(content.items[..27].iter().all(Slot::is_empty));
    assert!(content.carried_item.is_empty());
    player.close();
    assert_eq!(sorted(&player.own(THIRD as usize)), sorted(&inner));
    assert_eq!(player.own(OFF_HAND as usize), other);
    drop(player);
    server.shutdown().unwrap();
}

/// A box opens by half a block in the direction of its lid. What is in the way there keeps it shut.
#[test]
fn a_box_needs_room_for_its_lid() {
    let answers = recorded(ANSWERS);
    let covers = answers["covered"].as_array().unwrap();
    assert!(covers.len() > 50, "{}", covers.len());
    let text = |value: &Value| value.as_str().unwrap().to_owned();
    let mut states = vec!["red_shulker_box[facing=up]".to_owned()];
    for cover in covers {
        for state in [text(&cover["block"]), text(&cover["beside"]["state"])] {
            if state != "air" && state != "stone" && !states.contains(&state) {
                states.push(state);
            }
        }
    }
    let names: Vec<&str> = states.iter().map(String::as_str).collect();
    let place = Place::new(&names);
    let server = place.open();
    let player = Player::join(&server, 1);
    player.put(HOTBAR, &place.item("dirt", 64));
    let mut wrong = Vec::new();
    for cover in covers {
        player.run("fill -1 -60 1 1 -58 3 air");
        let block = text(&cover["block"]);
        player.run(&format!("setblock 0 -60 2 {block}"));
        let at = cover["beside"]["at"].as_array().unwrap();
        let at: Vec<i64> = at.iter().map(|v| v.as_i64().unwrap()).collect();
        let (x, y, z) = (at[0], at[1] - 60, at[2] + 2);
        let state = text(&cover["beside"]["state"]);
        player.run(&format!("setblock {x} {y} {z} {state}"));
        let came = player.click_block(AT);
        let opened = !all::<OpenScreen>(&came).is_empty();
        // Shut or not, the click was for the box: no block is placed (scene `33_covered_holding`).
        let front = BlockPos { z: 1, ..AT };
        assert_eq!(place.block_name(&server, front), "air", "{state}");
        if opened != cover["opens"].as_bool().unwrap() {
            wrong.push(format!("{block} beside {state}: opens {opened}"));
        }
        player.close();
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    drop(player);
    server.shutdown().unwrap();
}

fn lids(came: &[Vec<u8>]) -> Vec<u8> {
    let events = all::<BlockEvent>(came);
    assert!(events.iter().all(|e| e.location == AT && e.b0 == 1));
    events.iter().map(|event| event.b1).collect()
}

fn sounds(came: &[Vec<u8>]) -> Vec<(i32, i32, [i32; 3])> {
    let sound = |sound: Sound| match sound.sound {
        SoundHolder::Registry(id) => (id, sound.source, [sound.x, sound.y, sound.z]),
        SoundHolder::Direct(_) => panic!("a sound by name"),
    };
    all::<Sound>(came).into_iter().map(sound).collect()
}

/// Everybody is told how many look into a box, once for each change: a chest repeats it, a box does
/// not (run 53169135405, `two_at_red_shulker_box`, `walks_away`).
#[test]
fn the_lid_follows_everybody_who_looks_in() {
    let place = Place::new(&BOXES);
    let server = place.open();
    let one = Player::join(&server, 1);
    let two = Player::join(&server, 2);
    one.run("setblock 0 -60 2 red_shulker_box");
    one.rest();
    let middle = [4, -60 * 8 + 4, 2 * 8 + 4];
    let came = one.click_block(AT);
    assert_eq!(lids(&came), [1]);
    assert_eq!(sounds(&came), [(SHULKER_OPEN, 4, middle)]);
    // Longer than the five ticks after which a chest says it again.
    std::thread::sleep(Duration::from_millis(600));
    assert_eq!(lids(&one.rest()), [0u8; 0]);
    two.rest();
    let came = two.click_block(AT);
    assert_eq!((lids(&came), sounds(&came)), (vec![2], vec![]));
    one.rest();
    let came = one.close();
    assert_eq!((lids(&came), sounds(&came)), (vec![1], vec![]));
    two.rest();
    let came = two.close();
    assert_eq!(lids(&came), [0]);
    assert_eq!(sounds(&came), [(SHULKER_CLOSE, 4, middle)]);

    // Somebody takes the box away while the other looks in.
    one.put(HOTBAR, &lunch(&place));
    one.run("setblock 0 -60 2 air");
    one.place();
    two.rest();
    two.click_block(AT);
    let came = one.break_block(AT);
    assert_eq!(ground(&came), [sorted(&lunch(&place))]);
    assert_eq!(all::<ServerCloses>(&two.rest()).len(), 1);
    drop((one, two));
    server.shutdown().unwrap();
}

/// Ours: a box full of long books is more than a packet and a player's file can take. Then the books
/// lie beside the box; none may be lost.
#[test]
fn a_box_too_large_for_an_item_loses_nothing() {
    let place = Place::new(&BOXES);
    let server = place.open();
    let player = Player::join(&server, 1);
    let page = FilterableNbt {
        raw: Nbt::String("x".repeat(1024)),
        filtered: None,
    };
    // Each has its own title, because 16 of the same book are one stack.
    let book = |number: usize| {
        let content = WrittenBookContent {
            title: FilterableString {
                raw: format!("Long {number}"),
                filtered: None,
            },
            author: "Writer".into(),
            generation: 0,
            pages: vec![page.clone(); 100],
            resolved: true,
        };
        Slot {
            added: vec![DataComponent::WrittenBookContent(Box::new(content))],
            ..place.item("written_book", 1)
        }
    };
    player.run("setblock 0 -60 2 red_shulker_box");
    const BOOKS: usize = 20;
    let library: Vec<Slot> = (0..BOOKS).map(book).collect();
    for book in &library {
        player.put(HOTBAR, book);
        player.click_block(AT);
        player.click(27 + 27, LEFT, SHIFT);
        player.close();
    }
    let came = player.break_block(AT);
    let mut books = 0;
    let mut boxes = 0;
    for slot in ground(&came) {
        let bytes = {
            let mut out = Vec::new();
            slot.write(&mut out).unwrap();
            out.len()
        };
        assert!(bytes <= 512 * 1024, "{bytes} bytes in one item");
        if slot.item_id == library[0].item_id {
            assert!(library.contains(&slot), "a book keeps its pages");
            books += 1;
            continue;
        }
        boxes += 1;
        for component in &slot.added {
            if let DataComponent::Container(held) = component {
                books += held.iter().filter(|held| library.contains(held)).count();
            }
        }
    }
    assert_eq!((boxes, books), (1, BOOKS));
    drop(player);
    server.shutdown().unwrap();
}

/// Ours: what a player carries has a limit in the file, but not one that a few boxes reach.
#[test]
fn boxes_full_of_books_stay_with_a_player() {
    use base64::Engine;
    use base64::engine::general_purpose::STANDARD_NO_PAD;
    for (boxes, books, letters) in [(2, 14, 250), (6, 5, 1024)] {
        let place = Place::new(&BOXES);
        let page = FilterableNbt {
            raw: Nbt::String("x".repeat(letters)),
            filtered: None,
        };
        let book = |title: String| {
            let content = WrittenBookContent {
                title: FilterableString {
                    raw: title,
                    filtered: None,
                },
                author: "Writer".into(),
                generation: 0,
                pages: vec![page.clone(); 100],
                resolved: true,
            };
            Slot {
                added: vec![DataComponent::WrittenBookContent(Box::new(content))],
                ..place.item("written_book", 1)
            }
        };
        let carried: Vec<Slot> = (0..boxes)
            .map(|number| {
                let held = (0..books).map(|index| book(format!("{number} {index}")));
                Slot {
                    added: vec![DataComponent::Container(held.collect())],
                    ..place.item("red_shulker_box", 1)
                }
            })
            .collect();
        let server = place.open();
        let player = Player::join(&server, 1);
        for (slot, item) in (HOTBAR..).zip(&carried) {
            player.put(slot, item);
        }
        player.run("gamemode survival");
        drop(player);
        server.shutdown().unwrap();
        for time in ["once", "twice"] {
            let data = place.player_file(1);
            let saved: Vec<Slot> = data
                .inventory
                .iter()
                .map(|slot| {
                    let bytes = slot
                        .stack
                        .patch
                        .data
                        .as_ref()
                        .expect("a box has its content");
                    let bytes = STANDARD_NO_PAD.decode(bytes).unwrap();
                    Slot::read(&mut bytes.as_slice()).unwrap()
                })
                .collect();
            assert!(
                saved == carried,
                "{boxes} boxes of {books} books, saved {time}"
            );
            let server = place.open();
            drop(Player::join(&server, 1));
            server.shutdown().unwrap();
        }
    }
}

/// Ours: whatever two players and the closing world do to a box, its apples are there once.
#[test]
fn a_box_is_never_there_twice() {
    let place = Place::new(&BOXES);
    let server = place.open();
    let one = Player::join(&server, 1);
    let two = Player::join(&server, 2);
    one.put(HOTBAR, &lunch(&place));
    one.place();
    // Both take the same stack, the second without having heard of the first.
    one.click_block(AT);
    two.click_block(AT);
    one.click(3, LEFT, PICKUP);
    two.click(3, LEFT, PICKUP);
    two.close();
    let apple = apples(&place).item_id;
    let has = |player: &Player| {
        player.rest();
        let slots = (9..46).map(|slot| player.own(slot));
        slots
            .filter(|slot| slot.item_id == apple)
            .map(|slot| slot.count)
            .sum::<i32>()
    };
    assert_eq!(has(&two), 0);
    one.click(3, LEFT, PICKUP);
    one.close();
    assert_eq!(has(&one), 0);

    // A click in the window of a box that is gone puts nothing back.
    two.click_block(AT);
    let came = one.break_block(AT);
    assert_eq!(ground(&came), [sorted(&lunch(&place))]);
    two.click(3, LEFT, PICKUP);
    two.click(4, LEFT, PICKUP);
    one.put(HOTBAR, &place.item("red_shulker_box", 1));
    one.place();
    let content = &all::<ContainerSetContent>(&one.click_block(AT))[0];
    assert!(content.items[..27].iter().all(Slot::is_empty));
    one.close();

    // The world closes while the stack hangs on the cursor.
    one.run("setblock 0 -60 2 air");
    one.put(HOTBAR, &lunch(&place));
    one.put(HOTBAR, &lunch(&place));
    one.place();
    one.put(HOTBAR, &Slot::empty());
    one.click_block(AT);
    one.click(3, LEFT, PICKUP);
    // Both came in as the owner and share one file, so only one of them is there at the end. Guests
    // with files of their own: `server/box_tests.rs`.
    drop(two);
    server.shutdown().unwrap();
    drop(one);
    let saved = place.player_file(1);
    let held = saved
        .inventory
        .iter()
        .filter(|slot| slot.stack.item == "minecraft:apple");
    assert_eq!(held.map(|slot| slot.stack.count).sum::<i64>(), 5);
    let server = place.open();
    let player = Player::join(&server, 1);
    let content = &all::<ContainerSetContent>(&player.click_block(AT))[0];
    assert!(content.items[..27].iter().all(Slot::is_empty));
    drop(player);
    server.shutdown().unwrap();
}

/// Scene `19_box_in_box`, by the clicks that are not in it: drag and double click.
#[test]
fn a_box_is_not_dragged_into_a_box() {
    const DRAG: i32 = 5;
    const DOUBLE: i32 = 6;
    let place = Place::new(&BOXES);
    let server = place.open();
    let player = Player::join(&server, 1);
    player.run("setblock 0 -60 2 blue_shulker_box");
    player.put(THIRD, &lunch(&place));
    player.click_block(AT);
    player.click(THIRD_IN_BOX, LEFT, PICKUP);
    for (slot, button) in [(-999, 0), (4, 1), (5, 1), (-999, 2)] {
        player.click(slot, button, DRAG);
    }
    let came = player.click(6, LEFT, DOUBLE);
    let content = all::<ContainerSetContent>(&came);
    let content = content.last().expect("the window answers");
    assert!(content.items[..27].iter().all(Slot::is_empty));
    assert_eq!(sorted(&content.carried_item), sorted(&lunch(&place)));
    player.close();
    let boxes = (9..46).filter(|&slot| sorted(&player.own(slot)) == sorted(&lunch(&place)));
    assert_eq!(boxes.count(), 1);
    drop(player);
    server.shutdown().unwrap();
}

/// Scene `23_box_locked`: with the stick it opens, with anything else there is a sound (tick 14).
#[test]
fn a_locked_box_opens_only_for_its_item() {
    const LOCKED: i32 = 328;
    let answers = recorded(ANSWERS);
    let place = Place::new(&BOXES);
    let server = place.open();
    let player = Player::join(&server, 1);
    let item = stack(answers["broken"]["box_locked"]["item"].as_str().unwrap());
    player.put(HOTBAR, &item);
    player.place();
    for (held, opens) in [
        (Slot::empty(), false),
        (apples(&place), false),
        (place.item("stick", 1), true),
    ] {
        player.put(HOTBAR, &held);
        let came = player.click_block(AT);
        assert_eq!(all::<OpenScreen>(&came).len(), usize::from(opens));
        let middle = [4, -60 * 8 + 4, 2 * 8 + 4];
        let locked = sounds(&came).contains(&(LOCKED, 4, middle));
        assert_eq!(locked, !opens);
    }
    player.close();
    drop(player);
    server.shutdown().unwrap();
}
