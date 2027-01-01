//! The flight on the real server, tick by tick, next to the one our client has: an own world uses
//! the client's code, so both have to be the same to the last bit.

use std::collections::HashMap;

use mako_physics_v774::{
    Aabb, BlockPhysics, BlockPhysicsTable, CollisionWorld, FluidState, Projectile, ProjectileKind,
    ServerState, push_block_boxes,
};
use mako_world_v774::BlockRegistry;
use serde_json::Value;

use crate::recorded;

/// The blocks of one recorded flight; everything else is air.
struct Cells {
    registry: BlockRegistry,
    table: BlockPhysicsTable,
    states: HashMap<[i32; 3], u32>,
}

impl Cells {
    fn new(report: &Value) -> Self {
        let registry = BlockRegistry::from_blocks_report(report.to_string().as_bytes()).unwrap();
        Self {
            table: BlockPhysicsTable::new(&registry),
            registry,
            states: HashMap::new(),
        }
    }

    fn fill(&mut self, boxes: &Value) {
        self.states.clear();
        for one in boxes.as_array().unwrap() {
            let at = |i: usize| one[i].as_i64().unwrap() as i32;
            let state = one[6].as_u64().unwrap() as u32;
            for x in at(0)..=at(3) {
                for y in at(1)..=at(4) {
                    for z in at(2)..=at(5) {
                        self.states.insert([x, y, z], state);
                    }
                }
            }
        }
    }

    fn state(&self, x: i32, y: i32, z: i32) -> u32 {
        self.states.get(&[x, y, z]).copied().unwrap_or(0)
    }
}

impl CollisionWorld for Cells {
    fn block_physics(&self, x: i32, y: i32, z: i32) -> BlockPhysics {
        self.table.get(&self.registry, self.state(x, y, z))
    }

    fn block_boxes(&self, x: i32, y: i32, z: i32, out: &mut Vec<Aabb>) {
        push_block_boxes(self.block_physics(x, y, z), x, y, z, out);
    }

    fn is_loaded(&self, _: i32, _: i32) -> bool {
        true
    }

    fn fluid_state(&self, x: i32, y: i32, z: i32) -> FluidState {
        self.table.fluid(&self.registry, self.state(x, y, z))
    }
}

fn three(value: &Value) -> [f64; 3] {
    std::array::from_fn(|axis| {
        let bits = value[axis].as_str().unwrap();
        f64::from_bits(u64::from_str_radix(bits, 16).unwrap())
    })
}

/// Lets one flight go and names the first tick that is not the real one.
fn first_difference(cells: &Cells, flight: &Value) -> Option<String> {
    let kind = ProjectileKind::of_entity(flight["kind"].as_str()?)?;
    let ticks = flight["ticks"].as_array()?;
    let start = ticks.first()?;
    let state = ServerState {
        position: three(&start["at"]),
        velocity: three(&start["motion"]),
        in_ground: false,
        no_clip: false,
        no_gravity: false,
        loyalty: 0,
    };
    let mut ours = Projectile::new(kind, state, 0.0, 0.0);
    let mut scratch = Vec::new();
    for (tick, real) in ticks.iter().enumerate().skip(1) {
        ours.tick(cells, None, &mut scratch);
        let (at, motion) = (three(&real["at"]), three(&real["motion"]));
        if ours.position() != at || ours.velocity() != motion {
            return Some(format!(
                "tick {tick}: at {:?}, really {at:?}; motion {:?}, really {motion:?}",
                ours.position(),
                ours.velocity()
            ));
        }
        if real["stuck"].as_bool() == Some(true) {
            return (!ours.is_stuck()).then(|| format!("tick {tick}: really in the ground"));
        }
    }
    if flight["breaks"].as_bool() == Some(true) {
        // It is gone in the next tick: ours has to meet something there and stay.
        ours.tick(cells, None, &mut scratch);
        let met = ours.position();
        ours.tick(cells, None, &mut scratch);
        return (ours.position() != met).then(|| format!("flies on after tick {}", ticks.len()));
    }
    None
}

#[test]
fn everything_flies_as_on_the_real_server_to_the_last_bit() {
    let file = recorded("flights");
    let mut cells = Cells::new(&file["blocks"]);
    let mut wrong = Vec::new();
    let flights = file["flights"].as_array().unwrap();
    for flight in flights {
        cells.fill(&flight["world"]);
        if let Some(difference) = first_difference(&cells, flight) {
            wrong.push(format!(
                "{} {}: {difference}",
                flight["kind"], flight["name"]
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} of {} flights differ:\n{}",
        wrong.len(),
        flights.len(),
        wrong.join("\n")
    );
}
