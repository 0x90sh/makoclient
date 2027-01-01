//! Whole structures against the real 1.21.11 server, block by block.
//!
//! `tools/worldgen-oracle/structures.py` records the same box with and without the structure. We
//! set ours into the box without it; then every block must be the one the server has.
//!
//! Needs `MAKO_WORLDGEN_JAR`, `MAKO_STRUCTURES_GOLDEN` and `MAKO_BLOCKS_REPORT` (`blocks.json` of
//! the data generator); skipped without them.

#![allow(clippy::expect_used)]

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use base64::Engine;
use mako_integrated_server::v774::worldgen::seed_from_text;
use mako_integrated_server::v774::worldgen::structure::igloo::Igloo;
use mako_integrated_server::v774::worldgen::structure::portal::{Ground, portal_start};
use mako_integrated_server::v774::worldgen::structure::portal_build::PortalBuild;
use mako_integrated_server::v774::worldgen::structure::shipwreck::Shipwreck;
use mako_integrated_server::v774::worldgen::structure::{Piece, Rotation, Site, StructureData};
use mako_world_v774::BlockRegistry;
use serde_json::Value;

/// Structure and how many of them must be recorded at least.
const STRUCTURES: [(&str, u32); 9] = [
    ("minecraft:igloo", 10),
    ("minecraft:shipwreck", 30),
    ("minecraft:shipwreck_beached", 15),
    ("minecraft:ruined_portal", 10),
    ("minecraft:ruined_portal_desert", 10),
    ("minecraft:ruined_portal_jungle", 10),
    ("minecraft:ruined_portal_mountain", 10),
    ("minecraft:ruined_portal_ocean", 10),
    ("minecraft:ruined_portal_swamp", 10),
];

/// A ruined portal next to this ship throws netherrack into its box.
const LEFT_OUT: [(&str, i32, i32); 1] = [("7489375462958107353", 135, 219)];

fn int(value: &Value) -> i32 {
    value.as_i64().expect("number") as i32
}

fn text(value: &Value) -> &str {
    value.as_str().expect("text")
}

fn list(value: &Value) -> &[Value] {
    value.as_array().expect("list")
}

fn rotation_name(rotation: Rotation) -> &'static str {
    match rotation {
        Rotation::None => "NONE",
        Rotation::Clockwise90 => "CLOCKWISE_90",
        Rotation::Clockwise180 => "CLOCKWISE_180",
        Rotation::CounterClockwise90 => "COUNTERCLOCKWISE_90",
    }
}

#[derive(Clone)]
struct Blocks {
    low: [i32; 3],
    size: [usize; 3],
    states: Vec<String>,
}

impl Blocks {
    fn read(corners: &Value, grid: &Value) -> Self {
        let low = [0, 1, 2].map(|i| int(&corners[i]));
        let size = [0, 1, 2].map(|i| (int(&corners[i + 3]) - low[i] + 1) as usize);
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(text(&grid["cells"]))
            .expect("base64");
        let palette = list(&grid["palette"]);
        let states: Vec<String> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| text(&palette[usize::from(u16::from_le_bytes(*b))]).to_owned())
            .collect();
        assert_eq!(states.len(), size.iter().product::<usize>());
        Self { low, size, states }
    }

    fn index(&self, at: [i32; 3]) -> Option<usize> {
        let mut local = [0; 3];
        for i in 0..3 {
            local[i] = usize::try_from(at[i] - self.low[i]).ok()?;
            if local[i] >= self.size[i] {
                return None;
            }
        }
        Some((local[1] * self.size[2] + local[2]) * self.size[0] + local[0])
    }

    fn position(&self, index: usize) -> [i32; 3] {
        let [sx, _, sz] = self.size;
        [
            self.low[0] + (index % sx) as i32,
            self.low[1] + (index / sx / sz) as i32,
            self.low[2] + (index / sx % sz) as i32,
        ]
    }

    /// First free block above the ground, or above the water too.
    fn free(&self, x: i32, z: i32, water_counts: bool) -> i32 {
        (0..self.size[1] as i32)
            .rev()
            .map(|y| self.low[1] + y)
            .find(|&y| {
                self.index([x, y, z]).is_some_and(|i| {
                    let state = self.states[i].as_str();
                    !state.ends_with("air")
                        && (water_counts
                            || !(state.starts_with("minecraft:water")
                                || state.starts_with("minecraft:lava")))
                })
            })
            .map_or(self.low[1], |y| y + 1)
    }
}

struct Before<'a>(&'a Blocks);

impl Ground for Before<'_> {
    fn free(&mut self, x: i32, z: i32, water_counts: bool) -> i32 {
        self.0.free(x, z, water_counts)
    }

    fn filled(&mut self, [x, y, z]: [i32; 3], water_counts: bool) -> bool {
        y < self.0.free(x, z, water_counts)
    }
}

struct Recorded {
    blocks: Blocks,
    loot: BTreeMap<[i32; 3], (String, i64)>,
}

impl Site for Recorded {
    fn block(&self, at: [i32; 3]) -> Option<&str> {
        Some(&self.blocks.states[self.blocks.index(at)?])
    }

    fn set(&mut self, at: [i32; 3], state: &str) {
        let index = self
            .blocks
            .index(at)
            .expect("block outside the recorded box");
        self.blocks.states[index] = state.to_owned();
        self.loot.remove(&at);
    }

    fn loot(&mut self, at: [i32; 3], table: &str, seed: i64) {
        self.loot.insert(at, (table.to_owned(), seed));
    }
}

fn real_loot(sample: &Value) -> BTreeMap<[i32; 3], (String, i64)> {
    list(&sample["block_entities"])
        .iter()
        .filter_map(|e| {
            let table = e["LootTable"].as_str()?.to_owned();
            let seed = e["LootTableSeed"].as_i64().unwrap_or(0);
            Some((["x", "y", "z"].map(|k| int(&e[k])), (table, seed)))
        })
        .collect()
}

#[derive(Default)]
struct Tally {
    structures: u32,
    pieces: u32,
    chests: usize,
    chests_equal: usize,
    chests_extra: usize,
    blocks: usize,
    equal: usize,
    ticked: usize,
    wrong: BTreeMap<String, u32>,
}

fn same_pieces(ours: &[Piece], sample: &Value) -> bool {
    let real = list(&sample["children"]);
    real.len() == ours.len()
        && real.iter().zip(ours).all(|(r, o)| {
            r["Template"].as_str() == Some(o.template.as_str())
                && r["Rot"].as_str().or(r["Rotation"].as_str()) == Some(rotation_name(o.rotation))
                && [int(&r["TPX"]), int(&r["TPZ"])] == [o.position[0], o.position[2]]
        })
}

/// The server ticks the loaded chunks for some seconds before we save them: covered grass dies
/// and open water freezes. Water and lava also flow into the air a portal leaves.
fn ticked(ours: &str, real: &str) -> bool {
    (ours.starts_with("minecraft:grass_block") && real == "minecraft:dirt")
        || (ours == "minecraft:water[level=0]" && real == "minecraft:ice")
        || (ours == "minecraft:air"
            && ["minecraft:water[", "minecraft:lava["]
                .iter()
                .any(|liquid| real.starts_with(liquid))
            && !real.ends_with("[level=0]"))
}

#[test]
fn structure_blocks_match_vanilla() {
    let (Ok(jar), Ok(dir), Ok(blocks)) = (
        std::env::var("MAKO_WORLDGEN_JAR"),
        std::env::var("MAKO_STRUCTURES_GOLDEN"),
        std::env::var("MAKO_BLOCKS_REPORT"),
    ) else {
        eprintln!("structure oracle variables not set; skipping");
        return;
    };
    let data = StructureData::from_jar(Path::new(&jar)).expect("structure data");
    let registry = BlockRegistry::from_file(Path::new(&blocks)).expect("block report");
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .expect("golden dir")
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.to_string_lossy().ends_with(".structures.json.gz"))
        .collect();
    files.sort();
    assert!(files.len() >= 3, "only {} seeds recorded", files.len());

    let mut tallies: BTreeMap<String, Tally> = BTreeMap::new();
    for file in files {
        let mut json = String::new();
        flate2::read::GzDecoder::new(std::fs::File::open(&file).expect("golden file"))
            .read_to_string(&mut json)
            .expect("gzip");
        let golden: Value = serde_json::from_str(&json).expect("json");
        let seed = seed_from_text(text(&golden["seed"])).unwrap_or(0);
        for sample in list(&golden["samples"]) {
            let id = text(&sample["id"]);
            if !STRUCTURES.iter().any(|(known, _)| *known == id) {
                continue;
            }
            let (cx, cz) = (int(&sample["cx"]), int(&sample["cz"]));
            if LEFT_OUT.contains(&(text(&golden["seed"]), cx, cz)) {
                continue;
            }
            let after = Blocks::read(&sample["box"], &sample["after"]);
            let before = Blocks::read(&sample["box"], &sample["before"]);
            let mut site = Recorded {
                blocks: before.clone(),
                loot: BTreeMap::new(),
            };
            let pieces = match id {
                "minecraft:igloo" => {
                    let igloo = Igloo::new(seed, cx, cz, |x, z| before.free(x, z, true));
                    igloo.build(&data, &mut site).expect("igloo");
                    igloo.pieces
                }
                _ if id.starts_with("minecraft:ruined_portal") => {
                    let structure = &data.structures[id];
                    let mut ground = Before(&before);
                    let mut start = portal_start(&data, structure, seed, (cx, cz), &mut ground)
                        .expect("portal");
                    // Whether the height is right is the business of structures_1211.rs.
                    start.piece.position[1] = int(&sample["children"][0]["TPY"]);
                    let cold = int(&sample["children"][0]["Properties"]["cold"]) == 1;
                    PortalBuild::new(id, structure, &start, cold)
                        .expect("portal setup")
                        .build(&data, &registry, seed, &mut site, |x, z, water| {
                            before.free(x, z, water)
                        })
                        .expect("portal");
                    vec![start.piece]
                }
                _ => {
                    let beached = id.ends_with("beached");
                    let free = |x, z, water| before.free(x, z, water);
                    let ship =
                        Shipwreck::new(&data, seed, (cx, cz), beached, free).expect("shipwreck");
                    ship.build(&data, &registry, &mut site).expect("shipwreck");
                    vec![ship.piece]
                }
            };
            let tally = tallies.entry(id.to_owned()).or_default();
            tally.pieces += u32::from(same_pieces(&pieces, sample));
            tally.structures += 1;
            let chests = real_loot(sample);
            tally.chests += chests.len();
            tally.chests_equal += chests
                .iter()
                .filter(|(at, loot)| site.loot.get(*at) == Some(loot))
                .count();
            tally.chests_extra += site
                .loot
                .keys()
                .filter(|at| !chests.contains_key(*at))
                .count();
            for (i, (real, mine)) in after.states.iter().zip(&site.blocks.states).enumerate() {
                tally.blocks += 1;
                if real == mine {
                    tally.equal += 1;
                    continue;
                }
                if ticked(mine, real) {
                    tally.ticked += 1;
                    continue;
                }
                let what = format!("real {real}, ours {mine}");
                if tally.wrong.values().sum::<u32>() < 20 {
                    println!("{id} {cx} {cz}: {:?} {what}", after.position(i));
                }
                *tally.wrong.entry(what).or_default() += 1;
            }
        }
    }
    for (id, t) in &tallies {
        println!(
            "{id}: {} structures, {} with the same pieces, {} of {} blocks equal, {} ticked, {} of {} chests, {} too many",
            t.structures,
            t.pieces,
            t.equal,
            t.blocks,
            t.ticked,
            t.chests_equal,
            t.chests,
            t.chests_extra
        );
        let mut wrong: Vec<_> = t.wrong.iter().collect();
        wrong.sort_by(|a, b| b.1.cmp(a.1));
        for (what, n) in wrong.iter().take(30) {
            println!("  {n} x {what}");
        }
    }
    for (id, least) in STRUCTURES {
        let t = tallies.get(id).expect("structure was not recorded");
        assert!(t.structures >= least, "only {} of {id}", t.structures);
        assert_eq!(t.pieces, t.structures, "{id}: pieces differ");
        assert_eq!(t.equal + t.ticked, t.blocks, "{id}: blocks differ");
        assert!(
            t.chests > 0 && t.chests_equal == t.chests && t.chests_extra == 0,
            "{id}: chests differ"
        );
        assert!(
            t.ticked * 1000 < t.blocks,
            "{id}: {} blocks ticked",
            t.ticked
        );
    }
}
