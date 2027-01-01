//! What somebody beside a player hears and sees of its steps, blocks and windows, against bots that
//! played the same on the real 1.21.11 server (`tools/server-probe/lanpvp.py`, parts `chest`,
//! `cracks` and `noises`).

use mako_protocol::v774::entities::clientbound::OpenScreen;
use mako_protocol::v774::entities::serverbound::ContainerClick;
use mako_protocol::v774::slot::clientbound::{ContainerSetContent, ContainerSetSlot};

use super::*;
use crate::v774::server::hostile_tests::{command, use_on};

const CHESTS: &str =
    include_str!("../../../../../mako-difftest/traces/1.21.11-lan-others/chests.json");
const WATCHER: u64 = 3;
/// The third place of the hotbar, in the player's own window.
const IRON_AT: i16 = 39;
/// Where the test world has its blocks (`hostile_tests`): x and z.
const CHEST: (i32, i32) = (2, 2);
const DOUBLE_RIGHT: (i32, i32) = (4, 2);
const BARREL: (i32, i32) = (5, 2);

/// What a client knows of its open window.
#[derive(Default)]
struct Window {
    id: i32,
    state: i32,
    /// The slots it was told one by one since the last look: slot, item, count and number.
    told: Vec<(i16, i32, i32, i32)>,
}

impl Window {
    fn read(&mut self, guest: &Guest) {
        for payload in guest.rx.try_iter() {
            if let Ok(open) = OpenScreen::decode(&payload) {
                self.id = open.container_id;
            } else if let Ok(content) = ContainerSetContent::decode(&payload) {
                if content.container_id == self.id {
                    self.state = content.state_id;
                }
            } else if let Ok(slot) = ContainerSetSlot::decode(&payload)
                && slot.container_id == self.id
            {
                let item = if slot.item.is_empty() {
                    0
                } else {
                    slot.item.item_id
                };
                let count = slot.item.count.max(0);
                self.state = slot.state_id;
                self.told.push((slot.slot, item, count, slot.state_id));
            }
        }
    }
}

fn number(server: &Server, name: &Value) -> i32 {
    let name = name.as_str().map(|name| format!("minecraft:{name}"));
    name.map_or(0, |name| {
        server.state.config.items.index(&name).unwrap().into()
    })
}

#[test]
fn who_looks_into_the_same_chest_sees_what_the_other_takes_and_puts() {
    let trace: Value = serde_json::from_str(CHESTS).unwrap();
    for case in trace["cases"].as_array().unwrap() {
        let block = case["block"].as_str().unwrap();
        let (x, z) = match block {
            "chest" => CHEST,
            "barrel" => BARREL,
            _ => DOUBLE_RIGHT,
        };
        let mut config = config();
        let names = ["air", "stone", "coal", "iron_ingot", "gold_ingot"];
        let listing = names.map(|name| (format!("minecraft:{name}"), 64, serde_json::Map::new()));
        config.items = Arc::new(ItemRegistry::from_listing(listing));
        let mut server = Server::new(config);
        let peaceful = super::super::super::mobs::Difficulty::Peaceful;
        server.state.set_difficulty(peaceful);
        let key = (x, server.y, z);
        let stack = |server: &Server, name: &str, count| {
            let mut stack = Slot::empty();
            (stack.item_id, stack.count) = (number(server, &name.into()), count);
            stack
        };
        let mut slots = vec![stack(&server, "stone", 32), stack(&server, "coal", 10)];
        slots.resize(27, Slot::empty());
        let chests = server.state.config.chests.clone();
        chests.lock().unwrap().set(key, &slots);

        let known = |name: &str| Known::new(name.into(), None);
        let alice = server.guest_known(known("Alice"), ALICE, PlayerMode::Creative, true);
        let bob = server.guest_known(known("Bob"), WATCHER, PlayerMode::Survival, true);
        let item = stack(&server, "iron_ingot", 7);
        server.send(
            ALICE,
            &SetCreativeModeSlot {
                slot: IRON_AT,
                item,
            },
        );
        server.send(ALICE, &command("gamemode survival"));
        let mut windows = [Window::default(), Window::default()];
        for (id, window, guest) in [(ALICE, 0, &alice), (WATCHER, 1, &bob)] {
            let place = format!("tp @s {x}.5 {} 0.5", server.y);
            server.send(id, &command(&place));
            server.send(id, &use_on(x, server.y, z));
            server.state.tick();
            windows[window].read(guest);
            assert_ne!(windows[window].id, 0, "{block}: no window");
            windows[window].told.clear();
        }

        for step in case["steps"].as_array().unwrap() {
            let name = format!("{block}, {}", step["name"]);
            if let Some(put) = step["put"].as_array() {
                let mut slots = chests.lock().unwrap().slots(key);
                let count = put[2].as_i64().unwrap() as i32;
                slots[put[0].as_u64().unwrap() as usize] =
                    stack(&server, put[1].as_str().unwrap(), count);
                chests.lock().unwrap().set(key, &slots);
            }
            for click in step["clicks"].as_array().unwrap() {
                let (id, window) = match click[0].as_str().unwrap() {
                    "Alice" => (ALICE, &windows[0]),
                    _ => (WATCHER, &windows[1]),
                };
                let [slot, button, mode] = [1, 2, 3].map(|part| click[part].as_i64().unwrap());
                let click = ContainerClick {
                    container_id: window.id,
                    state_id: window.state,
                    slot: slot as i16,
                    button: button as i8,
                    mode: mode as i32,
                    changed_slots: Vec::new(),
                    cursor: None,
                };
                server.send(id, &click);
            }
            let state = windows[1].state;
            // The real one tells the others in the next tick, each slot with a number of its own.
            server.state.tick();
            windows[0].read(&alice);
            windows[1].read(&bob);
            let told = std::mem::take(&mut windows[1].told);
            let Some(real) = step["bob"].as_array() else {
                continue;
            };
            let real: Vec<_> = (1..)
                .zip(real)
                .map(|(nth, slot)| {
                    let at = slot[0].as_i64().unwrap() as i16;
                    let count = slot[2].as_i64().unwrap() as i32;
                    (at, number(&server, &slot[1]), count, state + nth)
                })
                .collect();
            assert_eq!(told, real, "{name}");
        }
    }
}
