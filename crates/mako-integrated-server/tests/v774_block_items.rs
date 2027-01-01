//! What a placed block keeps of its item and hands back (`1.21.11-own-block-items`, run 53168524547).
#![allow(clippy::unwrap_used)]

mod own_player;

use std::collections::BTreeMap;

use mako_protocol::v774::entities::clientbound::OpenScreen;
use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::play::clientbound::{BlockEntityData, BlockUpdate};
use mako_protocol::v774::slot::{DataComponent, Slot};
use own_player::{AT, HOTBAR, Place, Player, all, ground, packet, recorded, sorted, stack};
use serde_json::Value;

const ANSWERS: &str = "1.21.11-own-block-items/answers.json";
const STATES: [&str; 40] = [
    "chest[facing=north,type=single,waterlogged=false]",
    "chest[facing=north,type=left,waterlogged=false]",
    "chest[facing=north,type=right,waterlogged=false]",
    "trapped_chest[facing=north,type=single,waterlogged=false]",
    "copper_chest[facing=north,type=single,waterlogged=false]",
    "barrel[facing=up,open=false]",
    "barrel[facing=up,open=true]",
    "barrel[facing=north,open=false]",
    "barrel[facing=north,open=true]",
    "furnace[facing=north,lit=false]",
    "blast_furnace[facing=north,lit=false]",
    "smoker[facing=north,lit=false]",
    "hopper[enabled=true,facing=down]",
    "dispenser[facing=north,triggered=false]",
    "dropper[facing=north,triggered=false]",
    "crafter[crafting=false,orientation=north_up,triggered=false]",
    "brewing_stand[has_bottle_0=false,has_bottle_1=false,has_bottle_2=false]",
    "enchanting_table",
    "beacon",
    "white_banner[rotation=8]",
    "player_head[powered=false,rotation=0]",
    "player_head[powered=false,rotation=8]",
    "skeleton_skull[powered=false,rotation=0]",
    "skeleton_skull[powered=false,rotation=8]",
    "red_bed[facing=south,occupied=false,part=foot]",
    "red_bed[facing=south,occupied=false,part=head]",
    "campfire[facing=north,lit=true,signal_fire=false,waterlogged=false]",
    "campfire[facing=south,lit=true,signal_fire=false,waterlogged=false]",
    "white_wall_banner[facing=north]",
    "player_wall_head[facing=north,powered=false]",
    "zombie_head[powered=false,rotation=0]",
    "zombie_head[powered=false,rotation=8]",
    "zombie_wall_head[facing=north,powered=false]",
    "bee_nest[facing=north,honey_level=0]",
    "bee_nest[facing=north,honey_level=3]",
    "beehive[facing=north,honey_level=0]",
    "beehive[facing=north,honey_level=3]",
    "decorated_pot[cracked=false,facing=south,waterlogged=false]",
    "copper_golem_statue[copper_golem_pose=standing,facing=north,waterlogged=false]",
    "copper_golem_statue[copper_golem_pose=sitting,facing=north,waterlogged=false]",
];
/// The blocks whose window our server opens today.
const WINDOWS: [&str; 8] = [
    "barrel",
    "blast_furnace",
    "chest",
    "copper_chest",
    "furnace",
    "hopper",
    "smoker",
    "trapped_chest",
];

/// Bees grow older in their hive while the recording runs; ours do not live there yet.
fn ageless(stack: &Slot) -> Slot {
    let mut stack = sorted(stack);
    for component in &mut stack.added {
        if let DataComponent::Bees(bees) = component {
            for bee in bees {
                bee.ticks_in_hive = 0;
            }
        }
    }
    stack
}

fn by_item(mut stacks: Vec<Slot>) -> Vec<Slot> {
    stacks.sort_by_key(|stack| stack.item_id);
    stacks
}

fn dropped(trip: &Value) -> Vec<Slot> {
    let stacks = trip["broken"][0]["stacks"].as_array().unwrap().iter();
    by_item(
        stacks
            .map(|wire| ageless(&stack(wire.as_str().unwrap())))
            .collect(),
    )
}

fn placed(player: &Player, trip: &Value) -> Vec<Vec<u8>> {
    player.run("setblock 0 -60 2 air");
    player.put(HOTBAR, &stack(trip["item"].as_str().unwrap()));
    let came = player.place();
    let stands = |update: &BlockUpdate| update.location == AT && update.block_state != 0;
    assert!(all(&came).iter().any(stands), "{}", trip["item"]);
    came
}

/// A command breaks a block like a player with the right tool. What is in the item beside the kind
/// is from the game's loot tables, and the recording agrees.
#[test]
fn a_block_hands_back_what_its_loot_table_names() {
    let answers = recorded(ANSWERS);
    let mut wrong = Vec::new();
    let mut compared = 0;
    for (name, trip) in answers.as_object().unwrap() {
        let plain = ["51_banner", "51_player_head", "51_skeleton_skull"];
        let more = ["51_golem_statue", "56_pot_by_hand"];
        if !(name.starts_with("50_")
            || plain.contains(&name.as_str())
            || more.contains(&name.as_str()))
        {
            continue;
        }
        // What lies there from the last one would be told of again.
        let place = Place::new(&STATES);
        let server = place.open();
        let player = Player::join(&server, 1);
        placed(&player, trip);
        let real = dropped(trip);
        let ours = ground(&player.run("setblock 0 -60 2 air destroy"));
        let ours = by_item(ours.iter().map(ageless).collect());
        if ours != real {
            wrong.push(format!("{name}: {ours:?} instead of {real:?}"));
        }
        compared += 1;
        drop(player);
        server.shutdown().unwrap();
    }
    assert!(compared >= 18, "{compared}");
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Scenes `52_bee_nest_silk` and `52_beehive_silk`: what a hive gives back when it drops with its
/// bees. Ours always does, because they cannot fly yet.
#[test]
fn a_hive_gives_its_bees_back() {
    let answers = recorded(ANSWERS);
    for name in ["bee_nest", "beehive"] {
        let trip = &answers[format!("52_{name}_silk")];
        let place = Place::new(&STATES);
        let server = place.open();
        let player = Player::join(&server, 1);
        placed(&player, trip);
        player.run("gamemode survival");
        let ours = ground(&player.dig_out(AT));
        let ours: Vec<Slot> = ours.iter().map(ageless).collect();
        assert_eq!(ours, dropped(trip), "{name}");
        player.run("gamemode creative");
        // One with only a name becomes a hive like any other.
        player.put(
            HOTBAR,
            &Slot {
                added: vec![DataComponent::CustomName(Nbt::String("Mine".into()))],
                ..place.item(name, 1)
            },
        );
        player.place();
        let ours = ground(&player.run("setblock 0 -60 2 air destroy"));
        assert!(ours.contains(&place.item(name, 1)), "{name}: {ours:?}");
        drop(player);
        server.shutdown().unwrap();
    }
}

/// Scene `51_campfire`: what lay on it is gone.
#[test]
fn nothing_falls_out_of_a_campfire() {
    let answers = recorded(ANSWERS);
    let place = Place::new(&STATES);
    let server = place.open();
    let player = Player::join(&server, 1);
    let trip = &answers["51_campfire"];
    let item = stack(trip["item"].as_str().unwrap());
    let held = item.added.iter().find_map(|component| match component {
        DataComponent::Container(held) => Some(held[0].item_id),
        _ => None,
    });
    let held = held.expect("there is something on it");
    placed(&player, trip);
    let ours = ground(&player.run("setblock 0 -60 2 air destroy"));
    assert_eq!(ours.len(), 1);
    assert!(ours.iter().all(|stack| stack.item_id != held));
    drop(player);
    server.shutdown().unwrap();
}

/// The same block put there again by `destroy` is a new one: it knows nothing of the one before.
#[test]
fn a_block_that_is_replaced_by_its_like_starts_anew() {
    let answers = recorded(ANSWERS);
    let trip = &answers["51_banner"];
    let place = Place::new(&STATES);
    let again = "setblock 0 -60 2 white_banner[rotation=8] destroy";
    let fill = "fill 0 -60 2 0 -60 2 white_banner[rotation=8] destroy";
    for typed in [again, fill] {
        let server = place.open();
        let player = Player::join(&server, 1);
        placed(&player, trip);
        let came = player.run(typed);
        assert_eq!(ground(&came).len(), 1, "{typed}");
        let told = all::<BlockEntityData>(&came)
            .pop()
            .expect("everybody is told");
        assert_eq!(told.data, Some(Nbt::Compound(Vec::new())));
        drop(player);
        server.shutdown().unwrap();
        assert!(!place.dir().join("block_data.bin").exists(), "{typed}");
        assert!(!place.dir().join("containers.json").exists(), "{typed}");
    }
}

#[test]
fn a_named_bed_leaves_nothing_behind() {
    use mako_protocol::v774::play::BlockPos;
    let place = Place::new(&STATES);
    let head = BlockPos { z: 3, ..AT };
    for broken in [AT, head] {
        let server = place.open();
        let player = Player::join(&server, 1);
        let named = Slot {
            added: vec![DataComponent::CustomName(Nbt::String("Mine".into()))],
            ..place.item("red_bed", 1)
        };
        player.put(HOTBAR, &named);
        player.place();
        assert_eq!(place.block_name(&server, head), "red_bed");
        player.break_block(broken);
        assert_eq!(place.block_name(&server, AT), "air");
        drop(player);
        server.shutdown().unwrap();
        assert!(!place.dir().join("containers.json").exists());
    }
}

/// Ours: nobody recorded a lock on one half only. Either of them keeps a double chest shut.
#[test]
fn a_lock_on_either_half_shuts_a_double_chest() {
    let lock = Nbt::Compound(vec![(
        "items".into(),
        Nbt::String("minecraft:stick".into()),
    )]);
    for locked in [0, -1] {
        let place = Place::new(&STATES);
        let server = place.open();
        let player = Player::join(&server, 1);
        for x in [0, -1] {
            let lock = (x == locked).then(|| DataComponent::Lock(lock.clone()));
            let item = Slot {
                added: lock.into_iter().collect(),
                ..place.item("chest", 1)
            };
            player.put(HOTBAR, &item);
            let floor = mako_protocol::v774::play::BlockPos {
                x,
                ..own_player::FLOOR
            };
            player.use_on(0, floor, 1);
        }
        for (held, opens) in [("apple", 0), ("stick", 1)] {
            player.put(HOTBAR, &place.item(held, 1));
            let came = player.click_block(AT);
            assert_eq!(all::<OpenScreen>(&came).len(), opens, "{locked} {held}");
        }
        player.close();
        drop(player);
        server.shutdown().unwrap();
    }
}

/// Scenes `57_wall_*` (run 53171417460): the block on a wall is another one, the item is the same.
#[test]
fn what_hangs_on_a_wall_hands_back_the_same() {
    use mako_protocol::v774::play::BlockPos;
    let answers = recorded(ANSWERS);
    let place = Place::new(&STATES);
    let server = place.open();
    let player = Player::join(&server, 1);
    let wall = BlockPos { y: -59, ..AT };
    for (name, block) in [
        ("57_wall_banner", "white_wall_banner"),
        ("57_wall_head", "player_wall_head"),
        ("57_wall_skull", "zombie_wall_head"),
    ] {
        let trip = &answers[name];
        player.run("setblock 0 -59 2 stone");
        player.put(HOTBAR, &stack(trip["item"].as_str().unwrap()));
        player.use_on(0, wall, 2);
        let there = BlockPos { z: 1, ..wall };
        assert_eq!(place.block_name(&server, there), block);
        let ours = ground(&player.run("setblock 0 -59 1 air destroy"));
        let ours: Vec<Slot> = ours.iter().map(ageless).collect();
        assert_eq!(ours, dropped(trip), "{name}");
    }
    drop(player);
    server.shutdown().unwrap();
}

/// In Creative only a hive with bees comes back as an item, with all its data; a chest leaves what it
/// held.
#[test]
fn creative_hands_back_only_what_holds_something_alive_or_loose() {
    let answers = recorded(ANSWERS);
    for name in [
        "53_banner_creative",
        "53_bee_nest_creative",
        "53_beehive_creative",
        "53_chest_creative",
        "53_decorated_pot_creative",
        "53_golem_statue_creative",
        "53_player_head_creative",
    ] {
        let trip = &answers[name];
        let place = Place::new(&STATES);
        let server = place.open();
        let player = Player::join(&server, 1);
        placed(&player, trip);
        let ours = ground(&player.break_block(AT));
        let ours = by_item(ours.iter().map(ageless).collect());
        assert_eq!(ours, dropped(trip), "{name}");
        drop(player);
        server.shutdown().unwrap();
    }
}

#[test]
fn a_window_has_the_name_of_its_block() {
    let answers = recorded(ANSWERS);
    let place = Place::new(&STATES);
    let server = place.open();
    let player = Player::join(&server, 1);
    for name in WINDOWS {
        let trip = &answers[format!("50_{name}")];
        placed(&player, trip);
        let real: OpenScreen = packet(trip["titles"][0].as_str().unwrap());
        let came = player.click_block(AT);
        let ours = all::<OpenScreen>(&came).pop().expect(name);
        assert_eq!((ours.title, ours.kind), (real.title, real.kind), "{name}");
        player.close();
    }
    drop(player);
    server.shutdown().unwrap();
}

/// Scenes `54_double_*`: of two halves the right one names the window, else the left one.
#[test]
fn a_double_chest_has_the_name_of_its_right_half_first() {
    let place = Place::new(&STATES);
    let server = place.open();
    let player = Player::join(&server, 1);
    let double = || {
        let key = Nbt::String("container.chestDouble".into());
        Nbt::Compound(vec![("translate".into(), key)])
    };
    for (left, right, title) in [
        (Some("Left"), Some("Right"), Nbt::String("Right".into())),
        (None, Some("Right"), Nbt::String("Right".into())),
        (Some("Left"), None, Nbt::String("Left".into())),
        (None, None, double()),
    ] {
        player.run("fill -1 -60 2 0 -60 2 air");
        // The player looks south, so the chests look north and the left half stands in the west.
        for (x, name) in [(0, right), (-1, left)] {
            let named = name.map(|name| DataComponent::CustomName(Nbt::String(name.into())));
            let item = Slot {
                added: named.into_iter().collect(),
                ..place.item("chest", 1)
            };
            player.put(HOTBAR, &item);
            let floor = mako_protocol::v774::play::BlockPos {
                x,
                ..own_player::FLOOR
            };
            player.use_on(0, floor, 1);
        }
        let window = all::<OpenScreen>(&player.click_block(AT)).pop().unwrap();
        assert_eq!(window.kind, 5, "{left:?} {right:?}");
        assert_eq!(window.title, title, "{left:?} {right:?}");
        player.close();
    }
    drop(player);
    server.shutdown().unwrap();
}

fn fields(data: &Nbt) -> BTreeMap<String, Nbt> {
    let Nbt::Compound(fields) = data else {
        panic!("{data:?}");
    };
    // The real server also sends the rest of a banner's item, which nobody draws.
    let drawn = fields.iter().filter(|(key, _)| key != "components");
    drawn
        .map(|(key, value)| (key.clone(), in_order(value)))
        .collect()
}

/// A compound has no order.
fn in_order(value: &Nbt) -> Nbt {
    match value {
        Nbt::Compound(fields) => {
            let mut fields: Vec<(String, Nbt)> = fields
                .iter()
                .map(|(key, value)| (key.clone(), in_order(value)))
                .collect();
            fields.sort_by(|a, b| a.0.cmp(&b.0));
            Nbt::Compound(fields)
        }
        Nbt::List(values) => Nbt::List(values.iter().map(in_order).collect()),
        other => other.clone(),
    }
}

const DRAWN: [&str; 4] = [
    "51_banner",
    "51_player_head",
    "51_skeleton_skull",
    "51_decorated_pot",
];

/// Everybody has to see the design of a banner, the face of a head and the sherds of a pot, at once
/// and after the world was closed.
#[test]
fn what_a_block_shows_is_sent_and_saved() {
    use mako_protocol::v774::chunk::ChunkData;
    let answers = recorded(ANSWERS);
    for name in DRAWN {
        let trip = &answers[name];
        let real: BlockEntityData = packet(trip["data"].as_str().unwrap());
        let real = (real.kind, fields(&real.data.unwrap()));
        let place = Place::new(&STATES);
        let server = place.open();
        let player = Player::join(&server, 1);
        let told = all::<BlockEntityData>(&placed(&player, trip));
        let told = told.iter().find(|told| told.location == AT).expect(name);
        assert_eq!(
            (told.kind, fields(told.data.as_ref().unwrap())),
            real,
            "{name}"
        );
        drop(player);
        server.shutdown().unwrap();

        let server = place.open();
        let player = Player::join(&server, 1);
        // Away and back again: the chunk comes once more.
        player.run("tp 400 -60 400");
        let came = player.run(own_player::HOME);
        let mut chunks = all::<ChunkData>(&came);
        for _ in 0..50 {
            if chunks.iter().any(|chunk| (chunk.x, chunk.z) == (0, 0)) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
            chunks.extend(all::<ChunkData>(&player.rest()));
        }
        let chunk = chunks.iter().find(|chunk| (chunk.x, chunk.z) == (0, 0));
        let entities = &chunk.expect("the chunk comes again").block_entities;
        let entity = entities.iter().find(|entity| entity.data.is_some());
        let entity = entity.expect("its data comes with the chunk");
        assert_eq!((entity.x, entity.y, entity.z), (0, -60, 2));
        assert_eq!((entity.kind, fields(entity.data.as_ref().unwrap())), real);
        if name != "51_decorated_pot" {
            let ours = ground(&player.run("setblock 0 -60 2 air destroy"));
            let ours: Vec<Slot> = ours.iter().map(ageless).collect();
            assert_eq!(ours, dropped(trip), "{name}, after the world was closed");
        }
        drop(player);
        server.shutdown().unwrap();
    }
}

#[test]
fn the_name_of_an_empty_chest_is_saved() {
    let answers = recorded(ANSWERS);
    let place = Place::new(&STATES);
    let named = Slot {
        added: vec![DataComponent::CustomName(Nbt::String("Mine".into()))],
        ..place.item("chest", 1)
    };
    let server = place.open();
    let player = Player::join(&server, 1);
    player.put(HOTBAR, &named);
    player.place();
    drop(player);
    server.shutdown().unwrap();
    let server = place.open();
    let player = Player::join(&server, 1);
    let real: OpenScreen = packet(answers["50_chest"]["titles"][0].as_str().unwrap());
    let ours = all::<OpenScreen>(&player.click_block(AT)).pop().unwrap();
    assert_eq!(ours.title, real.title);
    player.close();
    // A chest that is broken takes its name along, and the next one in its place has none.
    assert_eq!(ground(&player.run("setblock 0 -60 2 air destroy")), [named]);
    player.put(HOTBAR, &place.item("chest", 1));
    player.place();
    let plain = all::<OpenScreen>(&player.click_block(AT)).pop().unwrap();
    assert!(plain.title.get("translate").is_some(), "{:?}", plain.title);
    drop(player);
    server.shutdown().unwrap();
}
