use std::path::Path;

use mako_client_survival::block_ticks::BlockTicks;
use mako_world::{BlockState, Column, ColumnPos, World};
use serde_json::{Map, Value};

pub type Pos = [i32; 3];

/// Where the middle of a recorded build goes.
pub const MIDDLE: Pos = [8, 68, 8];
const NOWHERE: [f64; 2] = [1.0e6, 1.0e6];

/// Answers of a real 1.8.9 server, written by `tools/server-probe/ticks189_traces.py`.
pub fn record(name: &str) -> Map<String, Value> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../mako-difftest/traces/1.8.9-block-ticks")
        .join(name);
    match serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap() {
        Value::Object(map) => map,
        other => panic!("{other}"),
    }
}

pub fn int(value: &Value) -> i32 {
    i32::try_from(value.as_i64().unwrap()).unwrap()
}

pub fn pos(value: &Value) -> Pos {
    [int(&value[0]), int(&value[1]), int(&value[2])]
}

pub fn state(id: &Value, meta: &Value) -> BlockState {
    BlockState::new(int(id) as u16, int(meta) as u8)
}

pub fn block(text: &str) -> BlockState {
    let (id, meta) = text.split_once(':').unwrap();
    BlockState::new(id.parse().unwrap(), meta.parse().unwrap())
}

pub fn add(a: Pos, b: Pos) -> Pos {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub struct Field {
    pub world: World,
    pub ticks: BlockTicks,
}

impl Field {
    /// Stone at y 63 as on the server, and no random ticks: the player is nowhere near.
    pub fn new(half: i32) -> Self {
        let mut world = World::new();
        for x in -half..=half {
            for z in -half..=half {
                world.insert_column(ColumnPos { x, z }, Column::empty());
            }
        }
        let side = 16 * half;
        for x in -side..side + 16 {
            for z in -side..side + 16 {
                world.set_block(x, 63, z, BlockState::new(1, 0));
            }
        }
        let ticks = BlockTicks::new(&mut world, 2);
        let mut field = Self { world, ticks };
        field.pass(1);
        field
    }

    pub fn set(&mut self, at: Pos, state: BlockState) {
        self.world
            .set_block_lit(at[0], at[1], at[2], state, &mut Vec::new());
    }

    pub fn get(&self, at: Pos) -> BlockState {
        self.world.block(at[0], at[1], at[2])
    }

    pub fn pass(&mut self, ticks: i32) {
        for _ in 0..ticks {
            self.ticks.tick(&mut self.world, NOWHERE, 0);
        }
    }

    pub fn broken(&mut self) -> Vec<(Pos, BlockState)> {
        std::mem::take(&mut self.ticks.output().broken)
    }

    /// `[[x, y, z], id, meta]`, as the recorded builds have them.
    pub fn lay(&mut self, parts: &Value) {
        for part in parts.as_array().unwrap() {
            self.set(add(MIDDLE, pos(&part[0])), state(&part[1], &part[2]));
        }
    }
}

/// Plays a recorded build tick by tick and tells the first difference of each block. The tick in
/// which a step is done counts as 0; `early` is how many ticks a change may come too soon or late.
pub fn replay(scene: &Value, early: i32, about: impl Fn(BlockState) -> bool) -> Vec<String> {
    let mut field = Field::new(2);
    for part in scene["build"].as_array().unwrap() {
        field.lay(part);
        field.pass(8);
    }
    let changes: Vec<(i32, i32, Pos, BlockState)> = scene["changes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| (int(&c[0]), int(&c[1]), pos(&c[2]), state(&c[3], &c[4])))
        .collect();
    let mut wrong = Vec::new();
    for (step, parts) in scene["steps"].as_array().unwrap().iter().enumerate() {
        let mine: Vec<_> = changes.iter().filter(|c| c.1 == step as i32).collect();
        let Some(start) = mine.iter().map(|c| c.0).min() else {
            continue;
        };
        let end = int(&scene["ends"][step]) - start;
        field.lay(parts);
        let mut course = vec![field_at(&field, &mine)];
        for _ in 0..=end {
            field.pass(1);
            course.push(field_at(&field, &mine));
        }
        let mut told = Vec::new();
        for &&(tick, _, at, wanted) in &mine {
            let last = mine.iter().rev().find(|c| c.2 == at && c.0 == tick);
            if last.is_some_and(|c| c.3 != wanted) || told.contains(&at) {
                continue;
            }
            let after = tick - start + 1;
            let near = (after - early).max(1)..=(after + early);
            let seen = |t: i32| {
                course
                    .get(t as usize)
                    .and_then(|all| all.iter().find(|s| s.0 == at))
            };
            if near.clone().any(|t| seen(t).is_some_and(|s| s.1 == wanted)) || !about(wanted) {
                continue;
            }
            told.push(at);
            let have = seen(after).map(|s| (s.1.id(), s.1.meta()));
            wrong.push(format!(
                "step {step}, tick {}: {at:?} is {have:?}, in the real game {:?}",
                tick - start,
                (wanted.id(), wanted.meta())
            ));
        }
    }
    wrong
}

fn field_at(field: &Field, changes: &[&(i32, i32, Pos, BlockState)]) -> Vec<(Pos, BlockState)> {
    changes
        .iter()
        .map(|c| (c.2, field.get(add(MIDDLE, c.2))))
        .collect()
}
