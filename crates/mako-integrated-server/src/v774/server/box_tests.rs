//! What a guest does to a shulker box in somebody else's world, with a player file of its own.

use mako_protocol::v774::entities::serverbound::{CloseContainer, ContainerClick};
use mako_protocol::v774::slot::DataComponent;
use mako_protocol::v774::slot::clientbound::ContainerSetContent;
use mako_world_v774::menu_click::{MODE_PICKUP, MODE_QUICK_MOVE};

use super::super::guests::{Account, Guest as Known};
use super::super::save::SavesV774;
use super::hostile_tests::{Guest, OWNER, Server, command, config, use_on};
use super::*;
use crate::save::GameMode;

const ACCOUNT: u128 = 0x0f1c_5e0a_4b7d_4c0e_8a3a_5d2f_6b9e_1c01;
const FRIEND: u64 = 2;
const SHULKER_BOX: u32 = 106;
const AT: (i32, i32) = (3, 0);
/// The first place of the hotbar in the window of a box.
const HAND: i16 = 27 + 27;
const STONES: i32 = 5;

/// A world with a box in it, and a guest with five stones who has an account.
fn with_friend(root: &std::path::Path) -> (Server, Guest) {
    let saves = SavesV774::new(Some(root.join("saves")));
    let (folder, _) = saves
        .create("Test", 0, GameMode::Survival, WorldTypeV774::Flat, now_ms())
        .unwrap();
    let config = config();
    let (blocks, items) = (config.blocks.clone(), config.items.clone());
    let mut server = Server::new(config);
    server.state.save = Some(saves.open_locked(&folder, blocks, items).unwrap());
    let y = server.y;
    assert!(server.state.world.set_block(AT.0, y, AT.1, SHULKER_BOX));
    let account = Account {
        uuid: ACCOUNT,
        properties: Vec::new(),
    };
    let known = Known::new("Friend".into(), Some(account));
    let friend = server.guest_known(known, FRIEND, PlayerMode::Survival, false);
    let give = format!("give Friend minecraft:stone {STONES}");
    server.send(OWNER, &command(&give));
    (server, friend)
}

/// The window that opens for a click on the box.
fn open(server: &mut Server, id: u64, told: &Receiver<Vec<u8>>) -> ContainerSetContent {
    told.try_iter().for_each(drop);
    server.send(id, &use_on(AT.0, server.y, AT.1));
    let window = told.try_iter().find_map(|payload| {
        let content = ContainerSetContent::decode(&payload).ok()?;
        (content.container_id != 0).then_some(content)
    });
    window.unwrap()
}

fn click(server: &mut Server, window: &ContainerSetContent, slot: i16, mode: i32) {
    let click = ContainerClick {
        container_id: window.container_id,
        state_id: window.state_id,
        slot,
        button: 0,
        mode,
        changed_slots: Vec::new(),
        cursor: None,
    };
    server.send(FRIEND, &click);
}

fn in_the_box(server: &Server) -> i32 {
    let chests = server.state.config.chests.lock().unwrap();
    let slots = chests.slots((AT.0, server.y, AT.1));
    slots.iter().map(|slot| slot.count).sum()
}

fn in_the_file(server: &Server) -> i64 {
    let save = server.state.save.as_ref().unwrap();
    let data = crate::v774::save::read_player(save.dir(), ACCOUNT);
    let data = data.unwrap().unwrap();
    data.inventory.iter().map(|slot| slot.stack.count).sum()
}

fn in_the_saved_box(server: &Server) -> i64 {
    let save = server.state.save.as_ref().unwrap();
    let saved = crate::v774::save::read_containers(save.dir()).unwrap();
    let slots = saved.iter().flat_map(|container| &container.items);
    slots.map(|slot| slot.stack.count).sum()
}

#[test]
fn a_guest_who_leaves_with_a_box_open_takes_or_leaves_every_stack() {
    for takes in [false, true] {
        let temp = tempfile::tempdir().unwrap();
        let (mut server, friend) = with_friend(temp.path());
        let window = open(&mut server, FRIEND, &friend.rx);
        click(&mut server, &window, HAND, MODE_QUICK_MOVE);
        assert_eq!(in_the_box(&server), STONES);
        if takes {
            // The stack hangs on the cursor when the connection ends.
            let container_id = window.container_id;
            server.send(FRIEND, &CloseContainer { container_id });
            let window = open(&mut server, FRIEND, &friend.rx);
            click(&mut server, &window, 0, MODE_PICKUP);
        }
        server.state.handle(Inbound::Close(FRIEND));
        let (boxed, held) = if takes { (0, STONES) } else { (STONES, 0) };
        assert_eq!(in_the_box(&server), boxed);
        assert_eq!(in_the_saved_box(&server), i64::from(boxed));
        assert_eq!(in_the_file(&server), i64::from(held));
    }
}

#[test]
fn the_owner_breaks_the_box_a_guest_looks_into() {
    let temp = tempfile::tempdir().unwrap();
    let (mut server, friend) = with_friend(temp.path());
    let window = open(&mut server, FRIEND, &friend.rx);
    click(&mut server, &window, HAND, MODE_QUICK_MOVE);
    let (x, z) = AT;
    let y = server.y;
    server.send(
        OWNER,
        &command(&format!("setblock {x} {y} {z} air destroy")),
    );
    // The window is gone, and a late click in it finds nothing.
    click(&mut server, &window, 0, MODE_PICKUP);
    server.state.handle(Inbound::Close(FRIEND));
    assert_eq!((in_the_box(&server), in_the_file(&server)), (0, 0));
    let saved = server.state.items.to_saved(&server.state.config.items);
    let boxes: Vec<_> = saved
        .iter()
        .filter(|item| item.stack.item == "minecraft:shulker_box")
        .collect();
    assert_eq!(boxes.len(), 1);
    let whole = super::super::item_data::from_patch(&boxes[0].stack.patch).unwrap();
    let [DataComponent::Container(held)] = whole.added.as_slice() else {
        panic!("{whole:?}");
    };
    assert_eq!(held.iter().map(|slot| slot.count).sum::<i32>(), STONES);
    assert!(
        !saved
            .iter()
            .any(|item| item.stack.item == "minecraft:stone")
    );
}
