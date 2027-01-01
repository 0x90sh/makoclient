//! What a guest has in the ender chests of somebody else's world (two players at one of them: run
//! 53169135405).

use mako_protocol::v774::entities::serverbound::{CloseContainer, ContainerClick};
use mako_protocol::v774::slot::clientbound::ContainerSetContent;
use mako_world_v774::menu_click::MODE_QUICK_MOVE;

use super::super::guests::{Account, Guest as Known};
use super::super::save::SavesV774;
use super::hostile_tests::{OWNER, Server, command, config, use_on};
use super::*;
use crate::save::GameMode;

const ACCOUNT: u128 = 0x0f1c_5e0a_4b7d_4c0e_8a3a_5d2f_6b9e_1c01;
const ENDER_CHEST: u32 = 98;
const AT: (i32, i32) = (3, 0);
/// The first place of the hotbar in the window.
const HAND: i16 = 27 + 27;

/// The window that opens for a click on the chest.
fn open(server: &mut Server, id: u64, told: &Receiver<Vec<u8>>) -> ContainerSetContent {
    told.try_iter().for_each(drop);
    let (x, z) = AT;
    server.send(id, &use_on(x, server.y, z));
    let window = told.try_iter().find_map(|payload| {
        let content = ContainerSetContent::decode(&payload).ok()?;
        (content.container_id != 0).then_some(content)
    });
    window.unwrap()
}

#[test]
fn the_ender_chest_of_a_guest_is_saved_as_its_own() {
    let temp = tempfile::tempdir().unwrap();
    let saves = SavesV774::new(Some(temp.path().join("saves")));
    let (folder, _) = saves
        .create("Test", 0, GameMode::Survival, WorldTypeV774::Flat, now_ms())
        .unwrap();
    let config = config();
    let (blocks, items) = (config.blocks.clone(), config.items.clone());
    let mut server = Server::new(config);
    server.state.save = Some(saves.open_locked(&folder, blocks, items).unwrap());
    assert!(
        server
            .state
            .world
            .set_block(AT.0, server.y, AT.1, ENDER_CHEST)
    );
    let friend = |name: &str| {
        let properties = Vec::new();
        let uuid = ACCOUNT;
        Known::new(name.into(), Some(Account { uuid, properties }))
    };
    let survival = PlayerMode::Survival;
    let filled = |window: &ContainerSetContent| -> Vec<i32> {
        let rows = window.items[..27].iter();
        rows.map(|stack| stack.count).filter(|&n| n > 0).collect()
    };

    let guest = server.guest_known(friend("Friend"), 2, survival, false);
    server.send(OWNER, &command("give Friend minecraft:stone 5"));
    let window = open(&mut server, 2, &guest.rx);
    assert!(filled(&window).is_empty());
    let container_id = window.container_id;
    server.send(
        2,
        &ContainerClick {
            container_id,
            state_id: window.state_id,
            slot: HAND,
            button: 0,
            mode: MODE_QUICK_MOVE,
            changed_slots: Vec::new(),
            cursor: None,
        },
    );
    server.send(2, &CloseContainer { container_id });
    let told = server.owner.clone();
    assert!(filled(&open(&mut server, OWNER, &told)).is_empty());
    server.state.handle(Inbound::Close(2));

    let owner = server.session(OWNER).file();
    let save = server.state.save.as_ref().unwrap();
    assert_eq!(save.load_ender_chest(owner).unwrap(), []);
    assert_eq!(save.load_ender_chest(ACCOUNT).unwrap().len(), 1);
    let guest = server.guest_known(friend("Renamed"), 3, survival, false);
    assert_eq!(filled(&open(&mut server, 3, &guest.rx)), [5]);
}
