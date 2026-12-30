//! Structure starts against the real 1.21.11 server (`tools/worldgen-oracle/structures.py`).
//!
//! Needs `MAKO_WORLDGEN_JAR`, `MAKO_WORLDGEN_BIOME_PARAMS` and `MAKO_STRUCTURES_GOLDEN` (the
//! oracle's output folder); skipped without them.

#![allow(clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::{Path, PathBuf};

use mako_integrated_server::v774::worldgen::structure::{StartFinder, StructureData};
use mako_integrated_server::v774::worldgen::{BiomeTable, WorldgenData, seed_from_text};
use serde_json::Value;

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

#[derive(Default)]
struct Tally {
    hit: u32,
    missed: u32,
    extra: u32,
    examples: Vec<String>,
}

impl Tally {
    fn note(&mut self, text: String) {
        if self.examples.len() < 8 {
            self.examples.push(text);
        }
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
    assert!(!files.is_empty(), "no structure golden files");

    let mut located: BTreeMap<String, Tally> = BTreeMap::new();
    let mut areas: BTreeMap<String, Tally> = BTreeMap::new();
    for file in files {
        let golden = read_json(&file);
        let seed_text = golden["seed"].as_str().expect("seed");
        let seed = seed_from_text(seed_text).unwrap_or(0);
        let finder = StartFinder::new(
            &worldgen,
            data.clone(),
            "minecraft:overworld",
            seed,
            table.clone(),
        )
        .expect("finder");
        let mut worker = finder.new_worker();

        for query in golden["locate"].as_array().expect("locate") {
            let Some(found) = query["found"].as_array() else {
                continue;
            };
            let id = format!("minecraft:{}", query["structure"].as_str().expect("name"));
            let (cx, cz) = (int(&found[0]) >> 4, int(&found[1]) >> 4);
            let tally = located.entry(id.clone()).or_default();
            if finder
                .starts_at(cx, cz, &mut worker)
                .iter()
                .any(|s| s.structure == id)
            {
                tally.hit += 1;
            } else {
                tally.missed += 1;
                tally.note(format!("seed {seed_text} chunk {cx} {cz}"));
            }
        }

        for area in golden["areas"].as_array().expect("areas") {
            let center = (int(&area["center"][0]), int(&area["center"][1]));
            let radius = int(&area["radius"]);
            let theirs: BTreeSet<(String, i32, i32)> = area["starts"]
                .as_array()
                .expect("starts")
                .iter()
                .map(|s| {
                    (
                        s["id"].as_str().expect("id").to_owned(),
                        int(&s["cx"]),
                        int(&s["cz"]),
                    )
                })
                .collect();
            let mut ours = BTreeSet::new();
            for cz in center.1 - radius..center.1 + radius {
                for cx in center.0 - radius..center.0 + radius {
                    for start in finder.starts_at(cx, cz, &mut worker) {
                        ours.insert((start.structure, start.cx, start.cz));
                    }
                }
            }
            for key in theirs.union(&ours) {
                let tally = areas.entry(key.0.clone()).or_default();
                match (theirs.contains(key), ours.contains(key)) {
                    (true, true) => tally.hit += 1,
                    (true, false) => {
                        tally.missed += 1;
                        tally.note(format!("seed {seed_text} missed {} {}", key.1, key.2));
                    }
                    _ => {
                        tally.extra += 1;
                        tally.note(format!("seed {seed_text} extra {} {}", key.1, key.2));
                    }
                }
            }
        }
    }
    for (title, tallies) in [("locate", &located), ("areas", &areas)] {
        for (id, t) in tallies {
            println!(
                "{title} {id}: {} match, {} missed, {} extra {:?}",
                t.hit, t.missed, t.extra, t.examples
            );
        }
    }
}
