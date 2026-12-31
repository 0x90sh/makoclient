//! What an open window does while the world goes on: a furnace that is filled late.

use mako_protocol::v774::entities::clientbound::OpenScreen;
use mako_protocol::v774::entities::serverbound::ContainerClick;
use mako_protocol::v774::slot::clientbound::{ContainerSetContent, ContainerSetSlot};
use mako_world_v774::menu_click::{MODE_PICKUP, MODE_QUICK_MOVE};

use super::hostile_tests::{OWNER, Server, command, config, use_on};
use super::*;

const LEFT: i8 = 0;
const RIGHT: i8 = 1;
const FURNACE: (i32, i32) = (4, 0);
const FURNACE_OUT: u32 = 104;
const FURNACE_LIT: u32 = 105;

/// The owner of the world and the window it sees.
struct Player {
    server: Server,
    container: i32,
    state: i32,
}

impl Player {
    fn new() -> Self {
        let mut server = Server::new(config());
        let (x, z) = FURNACE;
        assert!(server.state.world.set_block(x, server.y, z, FURNACE_OUT));
        let mut player = Self {
            server,
            container: 0,
            state: 0,
        };
        player.order(&format!("tp @s 4.5 {} 1.5", player.server.y));
        player
    }

    /// Follows what the server says about windows, like a client.
    fn read(&mut self) {
        for payload in self.server.owner.try_iter() {
            if let Ok(open) = OpenScreen::decode(&payload) {
                self.container = open.container_id;
            } else if let Ok(content) = ContainerSetContent::decode(&payload) {
                if content.container_id == self.container {
                    self.state = content.state_id;
                }
            } else if let Ok(slot) = ContainerSetSlot::decode(&payload) {
                if slot.container_id == self.container {
                    self.state = slot.state_id;
                }
            }
        }
    }

    fn send(&mut self, packet: &impl Packet) {
        self.server.send(OWNER, packet);
        self.read();
    }

    fn order(&mut self, line: &str) {
        self.send(&command(line));
    }

    fn open(&mut self, (x, z): (i32, i32)) {
        let before = self.container;
        self.send(&use_on(x, self.server.y, z));
        assert_ne!(self.container, before, "no window opened");
    }

    fn click(&mut self, slot: i16, button: i8, mode: i32) {
        self.send(&ContainerClick {
            container_id: self.container,
            state_id: self.state,
            slot,
            button,
            mode,
            changed_slots: Vec::new(),
            cursor: None,
        });
    }

    fn tick(&mut self, times: usize) {
        for _ in 0..times {
            self.server.state.tick();
        }
        self.read();
    }

    fn number(&self, item: &str) -> i32 {
        i32::from(self.server.state.config.items.index(item).unwrap())
    }

    /// How many of an item the player carries.
    fn carried(&self, item: &str) -> i32 {
        let id = self.number(item);
        let slots = &self.server.session(OWNER).inventory().player_slots;
        let same = slots.iter().filter(|slot| slot.item_id == id);
        same.map(|slot| slot.count.max(0)).sum()
    }

    fn furnace(&mut self) -> Option<u32> {
        let (x, z) = FURNACE;
        self.server.state.world.block(x, self.server.y, z)
    }
}

#[test]
fn a_furnace_starts_when_it_is_filled_long_after_it_was_opened() {
    let mut player = Player::new();
    player.order("give @s minecraft:raw_iron 2");
    player.order("give @s minecraft:oak_planks 2");
    player.open(FURNACE);
    // The second round begins with the fire out and the window still open.
    for round in 1..=2 {
        player.tick(5);
        assert_eq!(player.furnace(), Some(FURNACE_OUT));
        // One of each goes in with the right button.
        for (from, to) in [(30, 0), (31, 1)] {
            player.click(from, LEFT, MODE_PICKUP);
            player.click(to, RIGHT, MODE_PICKUP);
            player.click(from, LEFT, MODE_PICKUP);
        }
        player.tick(2);
        assert_eq!(player.furnace(), Some(FURNACE_LIT), "round {round}");
        player.tick(300);
        assert_eq!(player.furnace(), Some(FURNACE_OUT), "round {round}");
        player.click(2, LEFT, MODE_QUICK_MOVE);
        assert_eq!(player.carried("minecraft:iron_ingot"), round);
    }
}
