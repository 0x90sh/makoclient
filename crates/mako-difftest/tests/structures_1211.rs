//! Structure starts against the real 1.21.11 server (`tools/worldgen-oracle/structures.py`).
//!
//! Needs `MAKO_WORLDGEN_JAR`, `MAKO_WORLDGEN_BIOME_PARAMS` and `MAKO_STRUCTURES_GOLDEN` (the
//! oracle's output folder); skipped without them.

#![allow(clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::{Path, PathBuf};

use mako_integrated_server::v774::worldgen::structure::igloo::{BASE_Y, blocks, igloo};
use mako_integrated_server::v774::worldgen::structure::placement::large_feature_random;
use mako_integrated_server::v774::worldgen::structure::{
    Rotation, StartFinder, StartWorker, StructureData,
};
use mako_integrated_server::v774::worldgen::{
    BiomeTable, PerlinRandom, WorldgenData, seed_from_text,
};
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

fn rotation_name(rotation: Rotation) -> &'static str {
    match rotation {
        Rotation::None => "NONE",
        Rotation::Clockwise90 => "CLOCKWISE_90",
        Rotation::Clockwise180 => "CLOCKWISE_180",
        Rotation::CounterClockwise90 => "COUNTERCLOCKWISE_90",
    }
}

#[derive(Default)]
struct Templates {
    igloos: u32,
    igloo_pieces: u32,
    blocks: u64,
    blocks_match: u64,
    block_examples: Vec<String>,
    height_fit: BTreeMap<(i32, i32, i32), u32>,
    ships: u32,
    ship_rotation: u32,
    ship_index: BTreeMap<(String, u32), BTreeSet<String>>,
}

impl Templates {
    fn igloo(&mut self, finder: &StartFinder, seed: i64, sample: &Value, worker: &mut StartWorker) {
        let (cx, cz) = (int(&sample["cx"]), int(&sample["cz"]));
        let built = igloo(seed, cx, cz);
        let children = sample["children"].as_array().expect("children");
        self.igloos += 1;
        let same = children.len() == built.pieces.len()
            && children.iter().zip(&built.pieces).all(|(c, p)| {
                c["Template"].as_str() == Some(p.template)
                    && c["Rot"].as_str() == Some(rotation_name(p.rotation))
                    && [int(&c["TPX"]), int(&c["TPY"]), int(&c["TPZ"])] == p.position
            });
        if !same {
            println!(
                "igloo {cx} {cz} pieces differ: {:?} vs {children:?}",
                built.pieces
            );
            return;
        }
        self.igloo_pieces += 1;
        let top_piece = built.pieces.last().expect("top");
        let Some(top) = children.last() else {
            return;
        };
        let shift = int(&top["BB"][1]) - BASE_Y;
        for dx in -1..8 {
            for dz in -1..9 {
                let [x, _, z] = top_piece.world([dx, 0, dz]);
                let height = finder.surface_height(x, z, worker);
                for offset in [-1, 0, 1, 2] {
                    if height - BASE_Y - offset == shift {
                        *self.height_fit.entry((dx, dz, offset)).or_default() += 1;
                    }
                }
            }
        }
        let mut ours = BTreeMap::new();
        for piece in &built.pieces {
            let template = finder.data().template(piece.template).expect("template");
            blocks(piece, &template, built.basement, |[x, y, z], state| {
                ours.insert([x, y + shift, z], state);
            });
        }
        let theirs: BTreeMap<[i32; 3], &str> = sample["blocks"]
            .as_array()
            .expect("blocks")
            .iter()
            .map(|b| {
                (
                    [int(&b[0]), int(&b[1]), int(&b[2])],
                    b[3].as_str().expect("state"),
                )
            })
            .collect();
        for (pos, state) in &ours {
            let Some(&vanilla) = theirs.get(pos) else {
                continue;
            };
            self.blocks += 1;
            if vanilla == state {
                self.blocks_match += 1;
            } else if self.block_examples.len() < 40 {
                self.block_examples
                    .push(format!("{pos:?} vanilla {vanilla} ours {state}"));
            }
        }
    }

    fn shipwreck(&mut self, seed: i64, sample: &Value) {
        let (cx, cz) = (int(&sample["cx"]), int(&sample["cz"]));
        let Some(child) = sample["children"].as_array().and_then(|c| c.first()) else {
            return;
        };
        let kind = sample["id"].as_str().expect("id").to_owned();
        let template = child["Template"].as_str().expect("template");
        let mut random = large_feature_random(seed, cx, cz);
        let rotation = Rotation::ALL[random.next_int(4) as usize];
        self.ships += 1;
        self.ship_rotation += u32::from(child["Rot"].as_str() == Some(rotation_name(rotation)));
        let count = if kind == "minecraft:shipwreck" {
            20
        } else {
            11
        };
        self.ship_index
            .entry((kind, random.next_int(count)))
            .or_default()
            .insert(template.replace("minecraft:shipwreck/", ""));
    }

    fn report(&self) -> Vec<String> {
        let mut out = vec![format!(
            "igloo: {} samples, {} with identical pieces, blocks {} of {} identical",
            self.igloos, self.igloo_pieces, self.blocks_match, self.blocks
        )];
        out.extend(self.block_examples.iter().map(|e| format!("  {e}")));
        let mut fits: Vec<_> = self.height_fit.iter().collect();
        fits.sort_by(|a, b| b.1.cmp(a.1));
        out.push(format!(
            "igloo height (local x, z, offset) by samples matched: {:?}",
            &fits[..fits.len().min(10)]
        ));
        out.push(format!(
            "shipwreck: rotation {} of {}; template by second draw {:?}",
            self.ship_rotation, self.ships, self.ship_index
        ));
        out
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
    let mut templates = Templates::default();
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

        for sample in golden["samples"].as_array().expect("samples") {
            match sample["id"].as_str() {
                Some("minecraft:igloo") => templates.igloo(&finder, seed, sample, &mut worker),
                Some("minecraft:shipwreck" | "minecraft:shipwreck_beached") => {
                    templates.shipwreck(seed, sample);
                }
                _ => {}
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
    for line in templates.report() {
        println!("{line}");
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
