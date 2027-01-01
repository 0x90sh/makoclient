//! Ender chests: every player has one content of their own, the same in all of them
//! (`1.21.11-own-ender-chests`, run 53168524547; two players: run 53169135405).
#![allow(clippy::unwrap_used)]

mod own_player;

use std::time::Duration;

use mako_integrated_server::v774::read_ender_chest;
use mako_protocol::v774::entities::clientbound::OpenScreen;
use mako_protocol::v774::hud::SoundHolder;
use mako_protocol::v774::hud::clientbound::{BlockEvent, Sound};
use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::play::BlockPos;
use mako_protocol::v774::play::serverbound::ClientCommand;
use mako_protocol::v774::slot::clientbound::ContainerSetContent;
use mako_protocol::v774::slot::{
    DataComponent, FilterableNbt, FilterableString, Slot, WrittenBookContent,
};
use own_player::{AT, HOTBAR, Place, Player, all, ground, recorded};
use serde_json::Value;

const CHEST: &str = "ender_chest[facing=north,waterlogged=false]";
const ENDER_OPEN: i32 = 553;
const ENDER_CLOSE: i32 = 552;
const GENERIC_9X3: i32 = 2;
const PERFORM_RESPAWN: i32 = 0;
const SHIFT: i32 = 1;
/// The first place of the hotbar in the window.
const HAND_IN_CHEST: i16 = 27 + 27;
const OTHER: BlockPos = BlockPos { x: 1, ..AT };
const KEPT: [(usize, &str, i32); 2] = [(0, "apple", 5), (1, "diamond", 4)];

fn open(player: &Player, at: BlockPos) -> Option<Vec<Slot>> {
    let came = player.click_block(at);
    let window = all::<OpenScreen>(&came).pop()?;
    assert_eq!(window.kind, GENERIC_9X3);
    let title = window.title.get("translate").and_then(Nbt::as_str);
    assert_eq!(title, Some("container.enderchest"));
    let mut content = all::<ContainerSetContent>(&came).pop().unwrap().items;
    assert_eq!(content.len(), 63);
    content.truncate(27);
    Some(content)
}

fn kept(place: &Place) -> Vec<Slot> {
    let mut rows = vec![Slot::empty(); 27];
    for (slot, item, count) in KEPT {
        rows[slot] = place.item(item, count);
    }
    rows
}

/// Puts `KEPT` in by hand.
fn fill(place: &Place, player: &Player) {
    for (_, item, count) in KEPT {
        player.put(HOTBAR, &place.item(item, count));
        assert!(open(player, AT).is_some(), "no window");
        player.click(HAND_IN_CHEST, 0, SHIFT);
        player.close();
    }
}

#[test]
fn everybody_finds_their_own_things_in_every_ender_chest() {
    let place = Place::new(&[CHEST]);
    let server = place.open();
    let one = Player::join(&server, 1);
    let two = Player::join(&server, 2);
    one.run("setblock 0 -60 2 ender_chest");
    one.run("setblock 1 -60 2 ender_chest");
    fill(&place, &one);
    assert_eq!(open(&one, OTHER), Some(kept(&place)));
    // Both look into the same chest, and see different things.
    let empty = vec![Slot::empty(); 27];
    assert_eq!(open(&two, OTHER), Some(empty));
    two.close();
    one.close();
    // Nothing comes out when one is broken, in whatever way.
    assert!(ground(&one.break_block(OTHER)).is_empty());
    one.run("setblock 0 -60 2 air");
    one.run("setblock 0 -60 2 ender_chest");
    assert_eq!(open(&one, AT), Some(kept(&place)));
    // Both came in as the owner and share one file, so the other has to leave first. The file of a
    // guest: `the_ender_chest_of_a_guest_is_saved_as_its_own`.
    drop((two, one));
    server.shutdown().unwrap();

    // Also in the next session.
    let server = place.open();
    let one = Player::join(&server, 1);
    assert_eq!(open(&one, AT), Some(kept(&place)));
    drop(one);
    server.shutdown().unwrap();
}

/// Scene `40_ender_chest`: the name of the item is no title.
#[test]
fn a_named_ender_chest_is_called_as_every_other() {
    let place = Place::new(&[CHEST]);
    let server = place.open();
    let player = Player::join(&server, 1);
    let named = Slot {
        added: vec![DataComponent::CustomName(Nbt::String("Mine".into()))],
        ..place.item("ender_chest", 1)
    };
    player.put(HOTBAR, &named);
    player.place();
    assert!(open(&player, AT).is_some());
    drop(player);
    server.shutdown().unwrap();
}

/// Scene `41_ender_chest_death`.
#[test]
fn the_content_outlives_its_owner() {
    let place = Place::new(&[CHEST]);
    let server = place.open();
    let player = Player::join(&server, 1);
    player.run("setblock 0 -60 2 ender_chest");
    fill(&place, &player);
    player.run("gamemode survival");
    assert!(open(&player, AT).is_some());
    // The diamonds are on the cursor.
    player.click(1, 0, 0);
    let came = player.run("kill @s");
    assert_eq!(ground(&came), [place.item("diamond", 4)]);
    player.send(&ClientCommand {
        action: PERFORM_RESPAWN,
    });
    player.run("gamemode creative");
    player.run(own_player::HOME);
    let mut left = kept(&place);
    left[1] = Slot::empty();
    assert_eq!(open(&player, AT), Some(left));
    drop(player);
    server.shutdown().unwrap();
}

/// A world from before: its player files know nothing of ender chests.
#[test]
fn a_player_of_an_old_world_has_an_empty_one() {
    let place = Place::new(&[CHEST]);
    let server = place.open();
    let player = Player::join(&server, 1);
    player.run("setblock 0 -60 2 ender_chest");
    player.put(HOTBAR, &place.item("apple", 5));
    drop(player);
    server.shutdown().unwrap();
    let path = place.dir().join("players").join(format!("{:032x}.json", 1));
    let text = std::fs::read(&path).unwrap();
    let mut file: serde_json::Map<String, Value> = serde_json::from_slice(&text).unwrap();
    const OLD: [&str; 12] = [
        "format",
        "dead",
        "spectator",
        "mode",
        "vitals",
        "position",
        "selected",
        "inventory",
        "experience",
        "score",
        "bed",
        "recipes",
    ];
    file.retain(|key, _| OLD.contains(&key.as_str()));
    std::fs::write(&path, serde_json::to_vec(&file).unwrap()).unwrap();

    let server = place.open();
    let player = Player::join(&server, 1);
    assert_eq!(player.own(HOTBAR as usize), place.item("apple", 5));
    assert_eq!(open(&player, AT), Some(vec![Slot::empty(); 27]));
    player.click(HAND_IN_CHEST, 0, SHIFT);
    player.close();
    assert!(player.own(HOTBAR as usize).is_empty());
    drop(player);
    server.shutdown().unwrap();
    let server = place.open();
    let player = Player::join(&server, 1);
    assert_eq!(open(&player, AT).unwrap()[0], place.item("apple", 5));
    drop(player);
    server.shutdown().unwrap();
}

/// 100 pages of 1,024 characters.
fn book(place: &Place, letter: &str, number: usize) -> Slot {
    let page = FilterableNbt {
        raw: Nbt::String(letter.repeat(1024)),
        filtered: None,
    };
    let content = WrittenBookContent {
        title: FilterableString {
            raw: format!("T{number}"),
            filtered: None,
        },
        author: "P".into(),
        generation: 0,
        pages: vec![page; 100],
        resolved: true,
    };
    Slot {
        added: vec![DataComponent::WrittenBookContent(Box::new(content))],
        ..place.item("written_book", 1)
    }
}

/// Letters of two and of three bytes.
#[test]
fn an_ender_chest_full_of_books_keeps_every_page() {
    for letter in ["\u{436}", "\u{4e2d}"] {
        let place = Place::new(&[CHEST]);
        let server = place.open();
        let player = Player::join(&server, 1);
        player.run("setblock 0 -60 2 ender_chest");
        for number in 0..27 {
            player.put(HOTBAR, &book(&place, letter, number));
            player.click_block(AT);
            player.click(HAND_IN_CHEST, 0, SHIFT);
            player.close();
        }
        drop(player);
        server.shutdown().unwrap();
        let books = read_ender_chest(&place.dir(), 1).unwrap();
        let whole = books.iter().filter(|book| book.stack.patch.data.is_some());
        assert_eq!((books.len(), whole.count()), (27, 27), "{letter}");

        let server = place.open();
        let player = Player::join(&server, 1);
        player.click_block(AT);
        player.click(26, 0, SHIFT);
        player.close();
        let taken = (9..=44).map(|slot| player.own(slot));
        let taken: Vec<Slot> = taken.filter(|stack| !stack.is_empty()).collect();
        assert!(taken == [book(&place, letter, 26)], "{letter}");
        drop(player);
        server.shutdown().unwrap();
    }
}

/// What a player moves between the chest and the inventory is in two files. When the first cannot be
/// written, the second stays as it is, too.
#[test]
fn a_player_keeps_everything_when_the_ender_file_cannot_be_written() {
    let place = Place::new(&[CHEST]);
    let server = place.open();
    let player = Player::join(&server, 1);
    player.run("setblock 0 -60 2 ender_chest");
    player.put(HOTBAR, &place.item("diamond", 9));
    drop(player);
    server.shutdown().unwrap();

    let server = place.open();
    let player = Player::join(&server, 1);
    assert!(open(&player, AT).is_some());
    let folder = place.dir().join("ender");
    std::fs::write(&folder, b"x").unwrap();
    player.click(HAND_IN_CHEST, 0, SHIFT);
    player.close();
    assert!(player.own(HOTBAR as usize).is_empty());
    drop(player);
    assert!(server.shutdown().is_err());

    std::fs::remove_file(folder).unwrap();
    let server = place.open();
    let player = Player::join(&server, 1);
    assert_eq!(
        player.own(HOTBAR as usize),
        place.item("diamond", 9),
        "they are in neither file"
    );
    assert_eq!(open(&player, AT), Some(vec![Slot::empty(); 27]));
    drop(player);
    server.shutdown().unwrap();
}

/// Scenes `31_covered_ender`: the same blocks as on a chest.
#[test]
fn full_blocks_keep_an_ender_chest_shut() {
    let answers = recorded("1.21.11-own-ender-chests/answers.json");
    let covers = answers["covered"].as_array().unwrap();
    assert!(covers.len() > 40, "{}", covers.len());
    let mut states = vec![CHEST.to_owned()];
    for cover in covers {
        let state = cover["beside"]["state"].as_str().unwrap().to_owned();
        if !matches!(state.as_str(), "air" | "stone") && !states.contains(&state) {
            states.push(state);
        }
    }
    let names: Vec<&str> = states.iter().map(String::as_str).collect();
    let place = Place::new(&names);
    let server = place.open();
    let player = Player::join(&server, 1);
    player.run("setblock 0 -60 2 ender_chest");
    let mut wrong = Vec::new();
    for cover in covers {
        let state = cover["beside"]["state"].as_str().unwrap();
        player.run("setblock 0 -59 2 air");
        player.run(&format!("setblock 0 -59 2 {state}"));
        let opened = open(&player, AT).is_some();
        if opened != cover["opens"].as_bool().unwrap() {
            wrong.push(format!("{state}: opens {opened}"));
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

/// As with a chest, everybody is told again and again how many look in (`two_at_ender_chest`).
#[test]
fn the_lid_follows_everybody_who_looks_in() {
    let place = Place::new(&[CHEST]);
    let server = place.open();
    let one = Player::join(&server, 1);
    let two = Player::join(&server, 2);
    one.run("setblock 0 -60 2 ender_chest");
    one.rest();
    let middle = [4, -60 * 8 + 4, 2 * 8 + 4];
    let came = one.click_block(AT);
    assert_eq!(lids(&came).first(), Some(&1));
    assert_eq!(sounds(&came), [(ENDER_OPEN, 4, middle)]);
    std::thread::sleep(Duration::from_millis(600));
    let came = one.rest();
    assert!(!lids(&came).is_empty() && lids(&came).iter().all(|&seen| seen == 1));
    assert!(sounds(&came).is_empty());
    two.rest();
    let came = two.click_block(AT);
    assert!(lids(&came).contains(&2) && sounds(&came).is_empty());
    one.rest();
    let came = one.close();
    assert!(lids(&came).contains(&1) && sounds(&came).is_empty());
    two.rest();
    let came = two.close();
    assert!(lids(&came).contains(&0));
    assert_eq!(sounds(&came), [(ENDER_CLOSE, 4, middle)]);
    drop((one, two));
    server.shutdown().unwrap();
}
