//! The way through a Nether portal against the real 1.21.11 server.
//!
//! `tools/server-probe/nether.py` put items and animals into portals, with portals, ground or nothing on
//! the other side, and wrote down where each came out and what was built; `nether-reduce.py` made these
//! records of it (`traces/1.21.11-nether-portals`).

use std::collections::{BTreeMap, HashMap};
use std::error::Error;
use std::fs;
use std::path::Path;

use mako_integrated_server::v774::portal::{Axis, Opening, Spot};
use mako_integrated_server::v774::portal_travel::{Ground, aim, arrival, nearest, site};
use serde_json::Value;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

/// The server's numbers were rounded to 0.000001.
const EXACT: f64 = 1e-5;
/// Dimension type files of the game: `coordinate_scale`, `min_y` and `logical_height`.
const NETHER_SCALE: f64 = 8.0;
const OVERWORLD: [i32; 2] = [-64, 384];
const NETHER: [i32; 2] = [0, 128];
/// Measured: how far a portal may be away in the dimension that is entered.
const REACH_OVERWORLD: i32 = 128;
const REACH_NETHER: i32 = 16;

fn record(name: &str) -> Result<Vec<Value>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("traces/1.21.11-nether-portals")
        .join(name);
    Ok(serde_json::from_str(&fs::read_to_string(path)?)?)
}

/// What each block is for the search: `firm`, `open` or `other`.
fn kinds() -> Result<BTreeMap<String, String>> {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("traces/1.21.11-nether-portals/blocks.json");
    Ok(serde_json::from_str(&fs::read_to_string(path)?)?)
}

fn whole(value: &Value) -> Result<i32> {
    Ok(i32::try_from(value.as_i64().ok_or("expected a number")?)?)
}

fn spot(value: &Value) -> Result<Spot> {
    Ok([whole(&value[0])?, whole(&value[1])?, whole(&value[2])?])
}

fn number(value: &Value) -> Result<f64> {
    Ok(value.as_f64().ok_or("expected a number")?)
}

fn place(value: &Value) -> Result<[f64; 3]> {
    Ok([number(&value[0])?, number(&value[1])?, number(&value[2])?])
}

fn axis(value: &Value) -> Result<Axis> {
    match value.as_str() {
        Some("x") => Ok(Axis::X),
        Some("z") => Ok(Axis::Z),
        _ => Err("no axis".into()),
    }
}

/// Corner, axis, width, height.
fn opening(value: &Value) -> Result<Opening> {
    Ok(Opening {
        corner: spot(value)?,
        axis: axis(&value[3])?,
        width: whole(&value[4])?,
        height: whole(&value[5])?,
    })
}

fn blocks_of(open: Opening) -> impl Iterator<Item = Spot> {
    let [x, y, z] = open.corner;
    (0..open.width).flat_map(move |a| {
        (0..open.height).map(move |up| match open.axis {
            Axis::X => [x + a, y + up, z],
            Axis::Z => [x, y + up, z + a],
        })
    })
}

fn aim_of(case: &Value) -> Result<Spot> {
    let scale = match case["to"].as_str() {
        Some("n") => [1.0, NETHER_SCALE],
        Some("o") => [NETHER_SCALE, 1.0],
        _ => return Err("no dimension".into()),
    };
    Ok(aim(place(&case["place"])?, scale))
}

fn none_wrong(wrong: &[String], of: usize) {
    let first = wrong.iter().take(5).cloned().collect::<Vec<_>>();
    assert!(
        wrong.is_empty(),
        "{} of {of} differ from the real server, the first: {}",
        wrong.len(),
        first.join("\n")
    );
}

/// Up to four portals on the other side: at the edge of the reach, at all heights, far and near, and many
/// at the same distance. Where nothing in the recordings decides between two, both are right.
#[test]
fn the_portal_the_real_server_takes_is_taken() -> Result {
    let cases = record("links.json")?;
    let mut wrong = Vec::new();
    for case in &cases {
        let portals = case["portals"].as_array().ok_or("no portals")?;
        let portals: Vec<Opening> = portals.iter().map(opening).collect::<Result<_>>()?;
        let blocks: Vec<Spot> = portals.iter().copied().flat_map(blocks_of).collect();
        let reach = if case["to"] == "n" {
            REACH_NETHER
        } else {
            REACH_OVERWORLD
        };
        let found = nearest(&blocks, aim_of(case)?, reach);
        let taken = found.and_then(|block| {
            let mut of = portals.iter();
            of.position(|portal| blocks_of(*portal).any(|other| other == block))
        });
        let wanted = case["taken"]
            .as_array()
            .ok_or("nothing about what is taken")?;
        let right = match taken {
            Some(taken) => wanted.iter().any(|one| one.as_u64() == Some(taken as u64)),
            None => wanted.is_empty() && found.is_none(),
        };
        if !right {
            wrong.push(format!("{case} gives {found:?}"));
        }
    }
    none_wrong(&wrong, cases.len());
    Ok(())
}

/// Nothing at all, floors, islands of every small size, low roofs, blocks that are no ground and many
/// random heaps of blocks.
#[test]
fn a_new_portal_is_built_where_the_real_server_builds_it() -> Result {
    let kinds = kinds()?;
    let cases = record("sites.json")?;
    let mut wrong = Vec::new();
    for case in &cases {
        let mut cells = HashMap::new();
        for filled in case["boxes"].as_array().ok_or("no boxes")? {
            let (from, to) = (spot(filled)?, [&filled[3], &filled[4], &filled[5]]);
            let name = filled[6].as_str().ok_or("no block")?;
            let ground = match kinds.get(name).map(String::as_str) {
                Some("firm") => Ground::Firm,
                Some("open") => Ground::Open,
                Some("other") => Ground::Other,
                _ => return Err(format!("nobody knows what {name} is").into()),
            };
            for x in from[0]..=whole(to[0])? {
                for y in from[1]..=whole(to[1])? {
                    for z in from[2]..=whole(to[2])? {
                        cells.insert([x, y, z], ground);
                    }
                }
            }
        }
        let heights = if case["to"] == "n" { NETHER } else { OVERWORLD };
        let mut ground = |at: Spot| cells.get(&at).copied().unwrap_or(Ground::Open);
        let built = site(&mut ground, aim_of(case)?, axis(&case["axis"])?, heights);
        let wanted = (spot(&case["corner"])?, case["forced"].as_bool());
        if (built.corner, Some(built.forced)) != wanted {
            wrong.push(format!("{case} gives {built:?}"));
        }
    }
    none_wrong(&wrong, cases.len());
    Ok(())
}

/// Every block in its first state under a portal, and the likely ones in the place of the air.
#[test]
fn a_portal_stands_on_the_blocks_the_real_one_stands_on() -> Result {
    // The game's tag `replaceable` names these five as well, but they hold water or lava.
    const FLUIDS: [&str; 5] = [
        "water",
        "lava",
        "bubble_column",
        "seagrass",
        "tall_seagrass",
    ];
    let kinds = kinds()?;
    let mut wrong = Vec::new();
    for (name, kind) in &kinds {
        let (wanted, replaceable) = match kind.as_str() {
            "firm" => (Ground::Firm, false),
            "open" => (Ground::Open, true),
            _ => (Ground::Other, FLUIDS.contains(&name.as_str())),
        };
        let ground = Ground::of(name, replaceable);
        if ground != wanted {
            wrong.push(format!("{name} is {ground:?}, not {wanted:?}"));
        }
    }
    none_wrong(&wrong, kinds.len());
    Ok(())
}

/// Items and pigs at ten places in portals of four shapes, into portals of the same four shapes, and some
/// that only touch the edge.
#[test]
fn travellers_come_out_where_the_real_ones_do() -> Result {
    let cases = record("arrivals.json")?;
    let mut wrong = Vec::new();
    for case in &cases {
        let size = [number(&case["size"][0])?, number(&case["size"][1])?];
        let (from, to) = (opening(&case["from"])?, opening(&case["to"])?);
        let centred = case["centred"].as_bool().ok_or("centred or not")?;
        let (out, turned) = arrival(place(&case["place"])?, size, centred, from, to);
        let wanted = place(&case["out"])?;
        let off = out.iter().zip(wanted).any(|(a, b)| (a - b).abs() > EXACT);
        if off || Some(turned) != case["turned"].as_bool() {
            wrong.push(format!("{case} gives {out:?}, turned: {turned}"));
        }
    }
    none_wrong(&wrong, cases.len());
    Ok(())
}
