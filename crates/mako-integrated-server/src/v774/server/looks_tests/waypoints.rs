//! What the host tells of where the other players are, for the locator bar, against what bots heard on
//! the real 1.21.11 server while one of them went about (`tools/server-probe/lanpvp.py`, part
//! `waypoints`).

use mako_protocol::v774::play::clientbound::{
    TrackedWaypoint, WaypointData, WaypointId, WaypointOperation,
};

use super::*;
use crate::v774::server::hostile_tests::command;
use crate::v774::session::Distances;

const TRACE: &str =
    include_str!("../../../../../mako-difftest/traces/1.21.11-lan-waypoints/bob.json");
const CAROL: u64 = 4;
const SNEAK: u8 = 0x20;
const HEAD: i16 = 5;
/// The real one needs up to three ticks until everybody knows of a sneaking player.
const TICKS: usize = 3;
/// What an angle may be off by, in radians: the trace has six digits.
const NEAR: f32 = 2.0e-6;

const HEADS: [&str; 6] = [
    "air",
    "carved_pumpkin",
    "creeper_head",
    "player_head",
    "jack_o_lantern",
    "iron_helmet",
];

#[derive(Debug, Clone, PartialEq)]
struct Told {
    operation: WaypointOperation,
    who: u128,
    data: WaypointData,
}

impl Told {
    fn same(&self, other: &Self) -> bool {
        let data = match (&self.data, &other.data) {
            (WaypointData::Azimuth(ours), WaypointData::Azimuth(real)) => {
                (ours - real).abs() <= NEAR
            }
            (ours, real) => ours == real,
        };
        data && self.operation == other.operation && self.who == other.who
    }

    fn real(said: &Value, who: impl Fn(&str) -> u128) -> Self {
        let number = |part: usize| said[part].as_i64().unwrap() as i32;
        let data = match said[2].as_str() {
            Some("block") => WaypointData::Block {
                x: number(3),
                y: number(4),
                z: number(5),
            },
            Some("chunk") => WaypointData::Chunk {
                x: number(3),
                z: number(4),
            },
            Some("azimuth") => WaypointData::Azimuth(said[3].as_f64().unwrap() as f32),
            _ => WaypointData::Empty,
        };
        Self {
            operation: match said[0].as_str().unwrap() {
                "track" => WaypointOperation::Track,
                "untrack" => WaypointOperation::Untrack,
                _ => WaypointOperation::Update,
            },
            who: who(said[1].as_str().unwrap()),
            data,
        }
    }
}

fn told(guest: &Guest) -> Vec<Told> {
    let said = guest.rx.try_iter();
    said.filter_map(|payload| TrackedWaypoint::decode(&payload).ok())
        .map(|told| {
            let WaypointId::Uuid(who) = told.waypoint.identifier else {
                panic!("a player is named by its id");
            };
            assert_eq!(told.waypoint.icon.style, "minecraft:default");
            assert_eq!(told.waypoint.icon.color, None);
            Told {
                operation: told.operation,
                who,
                data: told.waypoint.data,
            }
        })
        .collect()
}

/// Alice, Bob and Carol stand in the world, and everybody knows of everybody.
struct Three {
    server: Server,
    alice: Guest,
    bob: Guest,
    carol: Guest,
}

impl Three {
    fn new() -> Self {
        let mut config = config();
        config.distances = Some(Arc::new(Distances::new(8, 8)));
        let listing = HEADS.map(|name| (format!("minecraft:{name}"), 64, serde_json::Map::new()));
        config.items = Arc::new(ItemRegistry::from_listing(listing));
        let mut server = Server::new(config);
        let peaceful = super::super::super::mobs::Difficulty::Peaceful;
        server.state.set_difficulty(peaceful);
        let mut join = |id, name: &str| {
            let known = Known::new(name.into(), None);
            server.guest_known(known, id, PlayerMode::Creative, true)
        };
        let (alice, bob, carol) = (join(ALICE, "Alice"), join(BOB, "Bob"), join(CAROL, "Carol"));
        // The owner would be one more on everybody's bar.
        server.send(1, &command("gamemode spectator"));
        for (id, x) in [(ALICE, 0.5), (BOB, 2.5), (CAROL, 4.5)] {
            server.send(id, &command(&format!("tp @s {x} {} 0.5", server.y)));
        }
        let mut three = Self {
            server,
            alice,
            bob,
            carol,
        };
        let all = 17 * 17;
        for id in [ALICE, CAROL] {
            let waits = |three: &Self| three.server.session(id).loaded_chunks() < all;
            for _ in 0..2000 {
                if !waits(&three) {
                    break;
                }
                three.server.state.tick();
                three.alice.read();
                three.carol.read();
            }
            assert!(!waits(&three), "the world does not load");
        }
        three
    }

    fn uuid(&self, name: &str) -> u128 {
        let id = match name {
            "Alice" => ALICE,
            "Bob" => BOB,
            _ => CAROL,
        };
        self.server.session(id).uuid()
    }

    fn step(&mut self, what: &Value) {
        match what[0].as_str().unwrap() {
            "put" => {
                let [x, y, z] = [1, 2, 3].map(|axis| what[axis].as_f64().unwrap());
                let y = y + 60.0 + f64::from(self.server.y);
                self.server
                    .send(BOB, &command(&format!("tp @s {x} {y} {z}")));
            }
            "sneak" => {
                let inputs = if what[1] == true { SNEAK } else { 0 };
                self.server.send(BOB, &PlayerInput { inputs });
            }
            "head" => {
                let mut item = Slot::empty();
                if let Some(name) = what[1].as_str() {
                    let id = HEADS.iter().position(|head| *head == name).unwrap();
                    (item.item_id, item.count) = (id as i32, 1);
                }
                self.server
                    .send(BOB, &SetCreativeModeSlot { slot: HEAD, item });
            }
            _ => {
                let id = if what[1] == "Bob" { BOB } else { CAROL };
                let mode = what[2].as_str().unwrap().replace("survival", "creative");
                self.server.send(id, &command(&format!("gamemode {mode}")));
            }
        }
        for _ in 0..TICKS {
            self.server.state.tick();
        }
        self.bob.rx.try_iter().for_each(drop);
        self.server.owner.try_iter().for_each(drop);
    }
}

#[test]
fn everybody_hears_where_the_others_are_as_on_the_real_server() {
    let trace: Value = serde_json::from_str(TRACE).unwrap();
    let mut three = Three::new();
    let floor = three.server.y;
    told(&three.alice);
    told(&three.carol);
    for step in trace["steps"].as_array().unwrap() {
        let name = format!("{} {}", step["name"], step["do"]);
        three.step(&step["do"]);
        let heard = [("Alice", told(&three.alice)), ("Carol", told(&three.carol))];
        // Who comes back from looking on is told when it moves next there, and at once here or not.
        if step["heard"].is_null() {
            continue;
        }
        let compared = heard
            .into_iter()
            .filter(|(who, _)| step["heard"][*who].is_array());
        for (who, ours) in compared {
            let real: Vec<Told> = step["heard"][who]
                .as_array()
                .unwrap()
                .iter()
                .map(|said| {
                    let mut real = Told::real(said, |name| three.uuid(name));
                    if let WaypointData::Block { y, .. } = &mut real.data {
                        *y += 60 + floor;
                    }
                    real
                })
                .collect();
            let same = ours.len() == real.len()
                && ours.iter().zip(&real).all(|(ours, real)| ours.same(real));
            assert!(same, "{who}, {name}: {ours:?} and really {real:?}");
        }
    }
}
