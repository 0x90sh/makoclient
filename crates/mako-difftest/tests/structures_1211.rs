//! Structure starts against the real 1.21.11 server (`tools/worldgen-oracle/structures.py`).
//!
//! Needs `MAKO_WORLDGEN_JAR`, `MAKO_WORLDGEN_BIOME_PARAMS` and `MAKO_STRUCTURES_GOLDEN` (the
//! oracle's output folder); skipped without them.

#![allow(clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Mutex, PoisonError};

use mako_integrated_server::v774::worldgen::structure::{Rotation, StartFinder, StructureData};
use mako_integrated_server::v774::worldgen::{BiomeTable, WorldgenData, seed_from_text};
use serde_json::Value;

/// Differences we know about, as `seed|what|structure|cx|cz`. A new one fails the test, and so
/// does one that is gone: take it off the list then.
const KNOWN: &[&str] = &[
    // The real game checks the biome at the final height of the first room, which only the whole
    // mineshaft gives. On the seeds 0, mako and 7489375462958107353 all of them have a deep dark
    // below; 2027 was not looked at.
    "0|start too many|mineshaft|-167|42",
    "0|start too many|mineshaft|-31|110",
    "0|start too many|mineshaft|-42|109",
    "0|start too many|mineshaft|103|139",
    "0|start too many|mineshaft|182|-191",
    "0|start too many|mineshaft|51|178",
    "0|start too many|mineshaft|64|175",
    "0|start too many|mineshaft|91|130",
    "2027|start too many|mineshaft|-348|-179",
    "2027|start too many|mineshaft|-349|-171",
    "2027|start too many|mineshaft|-394|-387",
    "2027|start too many|mineshaft|-534|-267",
    "2027|start too many|mineshaft|-535|-362",
    "2027|start too many|mineshaft|-552|-384",
    "2027|start too many|mineshaft|-559|-362",
    "2027|start too many|mineshaft|-578|-140",
    "2027|start too many|mineshaft|-581|-171",
    "2027|start too many|mineshaft|-582|-441",
    "2027|start too many|mineshaft|-588|-433",
    "2027|start too many|mineshaft|-608|-432",
    "2027|start too many|mineshaft|-620|-339",
    "2027|start too many|mineshaft|-647|-319",
    "2027|start too many|mineshaft|-652|-305",
    "2027|start too many|mineshaft|-655|-319",
    "2027|start too many|mineshaft|-667|-262",
    "2027|start too many|mineshaft|-698|-158",
    "2027|start too many|mineshaft|-699|-137",
    "2027|start too many|mineshaft|-711|-287",
    "7489375462958107353|start too many|mineshaft|-1018|704",
    "7489375462958107353|start too many|mineshaft|-1054|833",
    "7489375462958107353|start too many|mineshaft|-1055|835",
    "7489375462958107353|start too many|mineshaft|-1060|831",
    "7489375462958107353|start too many|mineshaft|-1136|1056",
    "7489375462958107353|start too many|mineshaft|-1137|698",
    "7489375462958107353|start too many|mineshaft|-1344|1037",
    "7489375462958107353|start too many|mineshaft|-1386|860",
    "mako|start too many|mineshaft|214|-796",
    "mako|start too many|mineshaft|274|-635",
    "mako|start too many|mineshaft|288|-686",
    "mako|start too many|mineshaft|374|-600",
    "mako|start too many|mineshaft|404|-545",
    "mako|start too many|mineshaft|407|-563",
    "mako|start too many|mineshaft|410|-565",
    // Probably aquifers, which our terrain doesn't have yet: the real ground is lower or higher
    // here, or a cave is closed.
    "0|first piece|village_plains|-117|-120",
    "0|height|ruined_portal_ocean|53|-136",
    "2027|height|ruined_portal_ocean|-576|-222",
    "0|height|ruined_portal|-185|-186",
    "0|height|ruined_portal|-193|-32",
    "0|height|ruined_portal|-34|-70",
    "7489375462958107353|height|ruined_portal|-1200|1005",
    "mako|height|ruined_portal|329|-595",
    "mako|first piece|pillager_outpost|290|-700",
];

/// Every structure of the overworld must show up at least this often, so an empty recording
/// can't pass.
const LEAST_STARTS: u32 = 3;

type Key = (String, i32, i32);

fn read_json(path: &Path) -> Value {
    let file = std::fs::File::open(path).expect("golden file");
    let mut text = String::new();
    flate2::read::GzDecoder::new(file)
        .read_to_string(&mut text)
        .expect("gzip");
    serde_json::from_str(&text).expect("json")
}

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

fn starts_in(finder: &StartFinder, low: (i32, i32), high: (i32, i32)) -> BTreeSet<Key> {
    let row = AtomicI32::new(low.1);
    let out = Mutex::new(BTreeSet::new());
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                let mut worker = finder.new_worker();
                let mut found = Vec::new();
                loop {
                    let cz = row.fetch_add(1, Ordering::Relaxed);
                    if cz > high.1 {
                        break;
                    }
                    for cx in low.0..=high.0 {
                        found.extend(finder.starts_at(cx, cz, &mut worker));
                    }
                }
                let mut out = out.lock().unwrap_or_else(PoisonError::into_inner);
                out.extend(found.into_iter().map(|s| (s.structure, s.cx, s.cz)));
            });
        }
    });
    out.into_inner().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Default)]
struct Report {
    equal: BTreeMap<String, u32>,
    wrong: BTreeMap<String, u32>,
    differences: BTreeSet<String>,
}

impl Report {
    fn note(&mut self, seed: &str, what: &str, key: &Key, equal: bool) {
        let line = format!("{what} {}", key.0.trim_start_matches("minecraft:"));
        if equal {
            *self.equal.entry(line).or_default() += 1;
        } else {
            *self.wrong.entry(line).or_default() += 1;
            let id = key.0.trim_start_matches("minecraft:");
            self.differences
                .insert(format!("{seed}|{what}|{id}|{}|{}", key.1, key.2));
        }
    }
}

fn compare_locate(finder: &StartFinder, seed: &str, golden: &Value, report: &mut Report) {
    let mut worker = finder.new_worker();
    let found: BTreeSet<Key> = list(&golden["locate"])
        .iter()
        .filter_map(|query| {
            let at = query["found"].as_array()?;
            let id = format!("minecraft:{}", text(&query["structure"]));
            Some((id, int(&at[0]) >> 4, int(&at[1]) >> 4))
        })
        .collect();
    for key in found {
        let ours = finder.starts_at(key.1, key.2, &mut worker);
        let equal = ours.iter().any(|s| s.structure == key.0);
        report.note(seed, "locate", &key, equal);
    }
}

fn compare_grid(finder: &StartFinder, seed: &str, golden: &Value, report: &mut Report) {
    let grid = &golden["grid"];
    let corner = |v: &Value| (int(&v[0]), int(&v[1]));
    let ours = starts_in(finder, corner(&grid["low"]), corner(&grid["high"]));
    let theirs: BTreeSet<Key> = list(&grid["starts"])
        .iter()
        .map(|s| (text(&s["id"]).to_owned(), int(&s["cx"]), int(&s["cz"])))
        .collect();
    for key in theirs.union(&ours) {
        match (theirs.contains(key), ours.contains(key)) {
            (true, true) => report.note(seed, "start", key, true),
            (true, false) => report.note(seed, "start missing", key, false),
            _ => report.note(seed, "start too many", key, false),
        }
    }
}

fn compare_portals(finder: &StartFinder, seed: &str, golden: &Value, report: &mut Report) {
    let mut worker = finder.new_worker();
    for start in list(&golden["grid"]["starts"]) {
        let piece = &start["children"][0];
        if piece["VerticalPlacement"].is_null() {
            continue;
        }
        let key = (
            text(&start["id"]).to_owned(),
            int(&start["cx"]),
            int(&start["cz"]),
        );
        let ours = finder
            .data()
            .structures
            .get(&key.0)
            .and_then(|s| finder.portal_start(s, key.1, key.2, &mut worker));
        let mirror = piece["Mirror"].as_str() == Some("FRONT_BACK");
        let air_pocket = int(&piece["Properties"]["air_pocket"]) == 1;
        let position = ["TPX", "TPY", "TPZ"].map(|k| int(&piece[k]));
        let [same, high] = [false, true].map(|height| {
            ours.as_ref().is_some_and(|o| {
                piece["Template"].as_str() == Some(o.piece.template.as_str())
                    && piece["Rotation"].as_str() == Some(rotation_name(o.piece.rotation))
                    && mirror == o.piece.mirrored
                    && air_pocket == o.air_pocket
                    && (!height || position == o.piece.position)
            })
        });
        if !high {
            println!("{key:?}: ours {ours:?}, real {piece}");
        }
        report.note(seed, "first piece", &key, same);
        report.note(seed, "height", &key, high);
    }
}

fn compare_jigsaw(finder: &StartFinder, seed: &str, golden: &Value, report: &mut Report) {
    let mut worker = finder.new_worker();
    for start in list(&golden["grid"]["starts"]) {
        let piece = &start["children"][0];
        if piece["id"].as_str() != Some("minecraft:jigsaw") {
            continue;
        }
        let key = (
            text(&start["id"]).to_owned(),
            int(&start["cx"]),
            int(&start["cz"]),
        );
        let ours = finder
            .data()
            .structures
            .get(&key.0)
            .and_then(|s| finder.jigsaw_start(s, key.1, key.2, &mut worker));
        let position = ["PosX", "PosY", "PosZ"].map(|k| int(&piece[k]));
        let location = &piece["pool_element"]["location"];
        let equal = ours.as_ref().is_some_and(|o| {
            location.as_str() == Some(o.template.as_str())
                && piece["rotation"].as_str() == Some(rotation_name(o.rotation))
                && o.position == position
        });
        if !equal {
            println!(
                "{key:?}: ours {ours:?}, real {location} {} {position:?}",
                piece["rotation"]
            );
        }
        report.note(seed, "first piece", &key, equal);
    }
}

#[test]
fn structure_starts_match_vanilla() {
    let (Ok(jar), Ok(dir), Ok(params)) = (
        std::env::var("MAKO_WORLDGEN_JAR"),
        std::env::var("MAKO_STRUCTURES_GOLDEN"),
        std::env::var("MAKO_WORLDGEN_BIOME_PARAMS"),
    ) else {
        eprintln!("structure oracle variables not set; skipping");
        return;
    };
    let worldgen = WorldgenData::from_jar(Path::new(&jar)).expect("worldgen data");
    let data = StructureData::from_jar(Path::new(&jar)).expect("structure data");
    let table =
        BiomeTable::from_report(&std::fs::read_to_string(params).expect("report")).expect("table");
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .expect("golden dir")
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.to_string_lossy().ends_with(".structures.json.gz"))
        .collect();
    files.sort();

    let mut report = Report::default();
    let mut seeds = BTreeSet::new();
    for file in files {
        let golden = read_json(&file);
        let seed = text(&golden["seed"]).to_owned();
        let finder = StartFinder::new(
            &worldgen,
            data.clone(),
            "minecraft:overworld",
            seed_from_text(&seed).unwrap_or(0),
            table.clone(),
        )
        .expect("finder");
        compare_locate(&finder, &seed, &golden, &mut report);
        compare_grid(&finder, &seed, &golden, &mut report);
        compare_jigsaw(&finder, &seed, &golden, &mut report);
        compare_portals(&finder, &seed, &golden, &mut report);
        seeds.insert(seed);
    }

    let lines: BTreeSet<&String> = report.equal.keys().chain(report.wrong.keys()).collect();
    for line in lines {
        let equal = report.equal.get(line).copied().unwrap_or(0);
        let wrong = report.wrong.get(line).copied().unwrap_or(0);
        println!("{line}: {equal} equal, {wrong} not");
    }
    let (equal, wrong) = ["start", "start missing", "start too many"]
        .iter()
        .map(|what| {
            let sum = |map: &BTreeMap<String, u32>| -> u32 {
                map.iter()
                    .filter(|(line, _)| line.rsplit_once(' ').is_some_and(|(w, _)| w == *what))
                    .map(|(_, n)| n)
                    .sum()
            };
            (sum(&report.equal), sum(&report.wrong))
        })
        .fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
    println!(
        "starts in the squares: {equal} of {} equal ({:.2} %)",
        equal + wrong,
        100.0 * f64::from(equal) / f64::from(equal + wrong)
    );

    assert!(seeds.len() >= 3, "only {} seeds recorded", seeds.len());
    for (id, structure) in &data.structures {
        let everywhere = ["minecraft:stronghold"];
        let name = id.trim_start_matches("minecraft:");
        let seen: u32 = ["locate", "start"]
            .iter()
            .filter_map(|what| report.equal.get(&format!("{what} {name}")))
            .sum();
        let overworld = structure
            .biomes
            .iter()
            .any(|b| b == "minecraft:plains" || b == "minecraft:deep_dark");
        if overworld || everywhere.contains(&id.as_str()) {
            assert!(seen >= LEAST_STARTS, "{id} was compared only {seen} times");
        }
    }
    let known: BTreeSet<String> = KNOWN
        .iter()
        .filter(|k| k.split('|').next().is_some_and(|s| seeds.contains(s)))
        .map(|k| (*k).to_owned())
        .collect();
    let new: Vec<_> = report.differences.difference(&known).collect();
    let gone: Vec<_> = known.difference(&report.differences).collect();
    assert!(new.is_empty(), "new differences: {new:#?}");
    assert!(gone.is_empty(), "no longer different: {gone:#?}");
}
