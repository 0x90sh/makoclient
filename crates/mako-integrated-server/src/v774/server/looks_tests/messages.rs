//! What the host says to everybody: how many of them sleep, against what bots heard on the real
//! 1.21.11 server (`tools/server-probe/lanpvp.py`, part `sleep`), and that the world closes (part
//! `shut`).

use mako_protocol::v774::play::clientbound::SystemChat;

use super::*;
use crate::v774::server::hostile_tests::{command, use_on};

const NIGHTS: &str =
    include_str!("../../../../../mako-difftest/traces/1.21.11-lan-sleep/nights.json");
const NAMES: [&str; 4] = ["Alice", "Bob", "Carol", "Dan"];
const FIRST: u64 = 2;
const BEDS_Z: i32 = 10;
const LEAVE_BED: i32 = 0;
const MIDNIGHT: i64 = 18_000;

#[derive(Debug, Clone, PartialEq)]
enum Said {
    Sleeping(i32, i32),
    Skipping,
}

fn said(guest: &Guest) -> Vec<Said> {
    let number = |part: &Nbt| match part {
        Nbt::Int(number) => Some(*number),
        Nbt::String(number) => number.parse().ok(),
        _ => None,
    };
    let lines = guest.rx.try_iter();
    lines
        .filter_map(|payload| SystemChat::decode(&payload).ok())
        .filter_map(|line| {
            let Nbt::Compound(parts) = &line.content else {
                return None;
            };
            let part = |name: &str| {
                parts
                    .iter()
                    .find(|(key, _)| key == name)
                    .map(|(_, nbt)| nbt)
            };
            let Some(Nbt::String(key)) = part("translate") else {
                return None;
            };
            let said = match key.as_str() {
                "sleep.skipping_night" => Said::Skipping,
                "sleep.players_sleeping" => {
                    let numbers: Vec<i32> = match part("with") {
                        Some(Nbt::List(with)) => with.iter().filter_map(number).collect(),
                        Some(Nbt::IntArray(with)) => with.clone(),
                        _ => Vec::new(),
                    };
                    Said::Sleeping(numbers[0], numbers[1])
                }
                _ => return None,
            };
            assert!(line.action_bar, "{key} stands above the hotbar");
            Some(said)
        })
        .collect()
}

struct Night {
    server: Server,
    guests: Vec<Option<Guest>>,
}

impl Night {
    /// Everybody but Dan, if he only comes later, stands at the foot of a bed of their own.
    fn new(players: usize) -> Self {
        let mut server = Server::new(config());
        let peaceful = super::super::super::mobs::Difficulty::Peaceful;
        server.state.set_difficulty(peaceful);
        // The player whose world it is only looks on, so the numbers are those of the four.
        server.send(1, &command("gamemode spectator"));
        for bed in 0..4 {
            let (x, y) = (4 * bed, server.y);
            assert!(server.state.world.set_block(x, y, BEDS_Z, 100));
            assert!(server.state.world.set_block(x, y, BEDS_Z + 1, 101));
        }
        let mut night = Self {
            server,
            guests: Vec::new(),
        };
        for who in 0..4 {
            let guest = (who < players).then(|| night.join(who));
            night.guests.push(guest);
        }
        night.server.state.time_of_day = MIDNIGHT;
        night.server.state.tick();
        night.heard();
        night
    }

    fn join(&mut self, who: usize) -> Guest {
        let id = FIRST + who as u64;
        let known = Known::new(NAMES[who].into(), None);
        let guest = self
            .server
            .guest_known(known, id, PlayerMode::Survival, true);
        let (x, y, z) = (4 * who as i32, self.server.y, BEDS_Z - 2);
        self.server
            .send(id, &command(&format!("tp @s {x}.5 {y} {z}.5")));
        guest
    }

    fn act(&mut self, what: &Value) {
        let who = NAMES.iter().position(|name| what[1] == *name).unwrap();
        let id = FIRST + who as u64;
        match what[0].as_str().unwrap() {
            "lie" => {
                let bed = use_on(4 * who as i32, self.server.y, BEDS_Z);
                self.server.send(id, &bed);
            }
            "rise" => self.server.send(
                id,
                &PlayerCommand {
                    entity_id: id as i32,
                    action: LEAVE_BED,
                    jump_boost: 0,
                },
            ),
            "mode" => {
                let mode = what[2].as_str().unwrap();
                self.server.send(id, &command(&format!("gamemode {mode}")));
            }
            "kill" => self.server.send(id, &command("kill @s")),
            "respawn" => self.server.send(id, &ClientCommand { action: 0 }),
            "leave" => {
                self.server.state.handle(Inbound::Close(id));
                self.guests[who] = None;
            }
            "join" => self.guests[who] = Some(self.join(who)),
            other => panic!("nobody knows how to {other}"),
        }
    }

    fn heard(&self) -> Vec<Vec<Said>> {
        let guests = self.guests.iter();
        guests
            .map(|guest| guest.as_ref().map(said).unwrap_or_default())
            .collect()
    }
}

#[test]
fn everybody_hears_how_many_sleep_as_on_the_real_server() {
    let trace: Value = serde_json::from_str(NIGHTS).unwrap();
    for real in trace["nights"].as_array().unwrap() {
        let steps = real["steps"].as_array().unwrap();
        let comes_later = steps.iter().any(|step| step["do"][0] == "join");
        let mut night = Night::new(if comes_later { 3 } else { 4 });
        for step in steps {
            let name = format!("{}: {}", real["night"], step["do"]);
            night.act(&step["do"]);
            // Also the morning comes in this time, and says nothing.
            for _ in 0..step["ticks"].as_u64().unwrap() {
                night.server.state.tick();
            }
            let ours = night.heard();
            for (who, ours) in NAMES.iter().zip(&ours) {
                let heard = step["heard"][*who].as_array().unwrap().iter();
                let heard: Vec<Said> = heard
                    .map(|said| {
                        let number = |part: usize| said[part].as_i64().unwrap() as i32;
                        match said[0].as_str().unwrap() {
                            "skipping" => Said::Skipping,
                            _ => Said::Sleeping(number(1), number(2)),
                        }
                    })
                    .collect();
                assert_eq!(*ours, heard, "{who}, {name}");
            }
        }
    }
}

/// What the real 1.21.11 server sends as the last packet to everybody when it closes.
#[test]
fn guests_are_told_that_the_world_closes() {
    let mut night = Night::new(2);
    night.server.state.handle(Inbound::Shutdown);
    for guest in night.guests.iter().flatten() {
        let last = guest.rx.try_iter().last().expect("a closing world says so");
        let goodbye = play_cb::Disconnect::decode(&last).expect("the last packet is the goodbye");
        let key = Nbt::String("multiplayer.disconnect.server_shutdown".into());
        assert_eq!(
            goodbye.reason,
            Nbt::Compound(vec![("translate".into(), key)])
        );
    }
}
