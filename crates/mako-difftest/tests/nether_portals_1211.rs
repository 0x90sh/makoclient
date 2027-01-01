//! Nether portals against the real 1.21.11 server.
//!
//! `tools/server-probe/nether.py` built the scenes on the server without block updates, put one
//! block in and read the world files; `nether-reduce.py` made these records of them
//! (`traces/1.21.11-nether-portals`, which says how the rows are to be read).

use std::collections::HashMap;
use std::error::Error;
use std::fs;
use std::path::Path;

use mako_integrated_server::v774::portal::{Axis, Cell, Spot, gone_after, lit_by};
use serde_json::Value;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn record(name: &str) -> Result<Value> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("traces/1.21.11-nether-portals")
        .join(name);
    Ok(serde_json::from_str(&fs::read_to_string(path)?)?)
}

fn list(value: &Value) -> Result<&Vec<Value>> {
    Ok(value.as_array().ok_or("expected a list")?)
}

fn numbers(value: &Value) -> Result<Vec<i32>> {
    let each = |v: &Value| Ok(i32::try_from(v.as_i64().ok_or("expected a number")?)?);
    list(value)?.iter().map(each).collect()
}

fn axis_of(scene: &Value) -> Result<Axis> {
    match scene["axis"].as_str() {
        Some("x") => Ok(Axis::X),
        Some("z") => Ok(Axis::Z),
        _ => Err("no axis".into()),
    }
}

fn spot(axis: Axis, along: i32, height: i32, front: i32) -> Spot {
    match axis {
        Axis::X => [along, height, front],
        Axis::Z => [front, height, along],
    }
}

fn cell_of(sign: char, axis: Axis) -> Result<Cell> {
    let other = if axis == Axis::X { Axis::Z } else { Axis::X };
    Ok(match sign {
        '.' | 'f' => Cell::Free,
        'O' => Cell::Obsidian,
        'P' => Cell::Portal(axis),
        'Q' => Cell::Portal(other),
        '#' => Cell::Other,
        _ => return Err(format!("unknown sign {sign}").into()),
    })
}

fn drawn(scene: &Value, rows: &str) -> Result<HashMap<Spot, Cell>> {
    let (axis, low) = (axis_of(scene)?, numbers(&scene["low"])?);
    let mut cells = HashMap::new();
    for (up, row) in (0..).zip(list(&scene[rows])?.iter().rev()) {
        for (along, sign) in (0..).zip(row.as_str().ok_or("no row")?.chars()) {
            let at = spot(axis, low[0] + along, low[1] + up, 0);
            cells.insert(at, cell_of(sign, axis)?);
        }
    }
    Ok(cells)
}

fn look(cells: &HashMap<Spot, Cell>) -> impl FnMut(Spot) -> Cell {
    move |at| cells.get(&at).copied().unwrap_or(Cell::Free)
}

/// Few lines are enough to see what is wrong.
fn none_wrong(wrong: &[String], of: usize) {
    let first = wrong.iter().take(5).cloned().collect::<Vec<_>>();
    assert!(
        wrong.is_empty(),
        "{} of {of} differ from the real server, the first: {}",
        wrong.len(),
        first.join("\n")
    );
}

/// 894 frames: every smallest and largest size, fire in every place, and random ones with holes, other
/// blocks and portal blocks in them. 224 become a portal.
#[test]
fn a_fire_lights_the_frames_the_real_server_lights() -> Result {
    let record = record("frames.json")?;
    let scenes = list(&record["scenes"])?;
    let mut wrong = Vec::new();
    for scene in scenes {
        let axis = axis_of(scene)?;
        let cells = drawn(scene, "rows")?;
        let fire = numbers(&scene["fire"])?;
        let lit = lit_by(&mut look(&cells), spot(axis, fire[0], fire[1], fire[2]));
        let wanted = match &scene["lit"] {
            Value::Null => None,
            lit => Some(numbers(lit)?),
        };
        let got = lit.map(|open| {
            let along = open.corner[if axis == Axis::X { 0 } else { 2 }];
            vec![along, open.corner[1], open.width, open.height]
        });
        if got != wanted || lit.is_some_and(|open| open.axis != axis) {
            wrong.push(format!("{scene} gives {lit:?}"));
        }
    }
    none_wrong(&wrong, scenes.len());
    Ok(())
}

/// The fire stands in two frames at once, both complete or only one of them.
#[test]
fn of_two_crossing_frames_the_real_one_is_lit() -> Result {
    let record = record("frames.json")?;
    let scenes = list(&record["crossed"])?;
    let mut wrong = Vec::new();
    for scene in scenes {
        let mut cells = HashMap::new();
        for block in list(&scene["blocks"])? {
            let at = numbers(block)?;
            cells.insert([at[0], at[1], at[2]], Cell::Obsidian);
        }
        let lit = lit_by(&mut look(&cells), [0, 1, 0]).map(|open| open.axis);
        let wanted = if scene["lit"] == "x" {
            Axis::X
        } else {
            Axis::Z
        };
        if lit != Some(wanted) {
            wrong.push(format!("{} gives {lit:?}", scene["name"]));
        }
    }
    none_wrong(&wrong, scenes.len());
    Ok(())
}

/// A frame of 2 x 3 with one of 42 blocks in three places of its opening.
#[test]
fn only_air_and_fire_leave_room_for_a_portal() -> Result {
    let record = record("frames.json")?;
    let inside = record["inside"].as_object().ok_or("no blocks")?;
    let mut wrong = Vec::new();
    for (state, lit) in inside {
        let (name, properties) = state.split_once('[').unwrap_or((state.as_str(), ""));
        let axis = properties.strip_prefix("axis=");
        let cell = Cell::of(name, axis.map(|axis| axis.trim_end_matches(']')));
        if Some(cell == Cell::Free) != lit.as_bool() {
            wrong.push(format!("{state} is {cell:?}"));
        }
    }
    assert_eq!(Cell::of("obsidian", None), Cell::Obsidian);
    assert_eq!(Cell::of("crying_obsidian", None), Cell::Other);
    assert_eq!(Cell::of("nether_portal", Some("z")), Cell::Portal(Axis::Z));
    none_wrong(&wrong, inside.len());
    Ok(())
}

/// One block of a portal, its frame or beside it changes; also portals that were not whole before.
#[test]
fn portal_blocks_go_when_the_real_ones_go() -> Result {
    let scenes = record("break.json")?;
    let scenes = list(&scenes)?;
    let mut wrong = Vec::new();
    for scene in scenes {
        let axis = axis_of(scene)?;
        let mut cells = drawn(scene, "rows")?;
        for act in list(&scene["acts"])? {
            let sign = act[3].as_str().and_then(|sign| sign.chars().next());
            let at = numbers(&Value::Array(list(act)?[..3].to_vec()))?;
            let at = spot(axis, at[0], at[1], at[2]);
            cells.insert(at, cell_of(sign.ok_or("no block")?, axis)?);
            let gone = gone_after(&mut look(&cells), at);
            cells.extend(gone.into_iter().map(|at| (at, Cell::Free)));
        }
        let wanted = drawn(scene, "after")?;
        if wanted.iter().any(|(at, cell)| cells.get(at) != Some(cell)) {
            wrong.push(scene.to_string());
        }
    }
    none_wrong(&wrong, scenes.len());
    Ok(())
}
