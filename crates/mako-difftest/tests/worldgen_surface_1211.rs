//! The 1.21.11 surface step against the real server (`tools/worldgen-oracle`): stage T0 (the whole
//! vanilla rule tree) and the probes SP_* (one rule or built-in step at a time, no wrong block
//! allowed). Needs the oracle's files; skipped without them, but a world that the oracle listed and
//! that is not there is a failure.

#![allow(clippy::expect_used)]

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::time::{Duration, Instant};

use mako_integrated_server::v774::worldgen::{
    BiomeSource, BiomeTable, Options, ShapeGenerator, Surface, WorldgenData, seed_from_text, zoom,
    zoom_seed,
};

mod worldgen_files;

struct Golden {
    seed_text: String,
    stage: String,
    preset: String,
    chunks: Vec<(i32, i32)>,
    palette: Vec<String>,
    blocks: Vec<u8>,
}

fn read_golden(path: &Path) -> Golden {
    let file = std::fs::File::open(path).expect("golden file");
    let mut reader = BufReader::new(flate2::read::GzDecoder::new(file));
    let mut header = String::new();
    reader.read_line(&mut header).expect("header");
    let h: serde_json::Value = serde_json::from_str(&header).expect("header json");
    let mut blocks = Vec::new();
    reader.read_to_end(&mut blocks).expect("blocks");
    let text = |k: &str| h[k].as_str().unwrap_or_default().to_owned();
    Golden {
        seed_text: text("seed"),
        stage: text("stage"),
        preset: text("preset"),
        chunks: h["chunks"]
            .as_array()
            .expect("chunks")
            .iter()
            .map(|c| {
                (
                    c[0].as_i64().unwrap_or_default() as i32,
                    c[1].as_i64().unwrap_or_default() as i32,
                )
            })
            .collect(),
        palette: h["palette"]
            .as_array()
            .expect("palette")
            .iter()
            .map(|s| s.as_str().unwrap_or_default().to_owned())
            .collect(),
        blocks,
    }
}

#[derive(Default)]
struct Stats {
    wrong: u64,
    /// Ice and snow of vanilla's icebergs (not built yet) where we have open water or air.
    ice: u64,
    /// Wrong blocks whose biome cell has two biomes at exactly the same distance.
    ties: u64,
    blocks: u64,
    shape_time: Duration,
    surface_time: Duration,
    surface: u64,
    surface_right: u64,
    exact_chunks: u64,
    kinds: BTreeMap<(String, String), u64>,
    first: Vec<String>,
}

fn compare(
    shape: &ShapeGenerator,
    surface: &Surface,
    biomes: &BiomeSource,
    golden: &Golden,
    zoom_seed: i64,
) -> Stats {
    let mut be = biomes.new_eval();
    let column = shape.column_len();
    let mut e = shape.new_eval();
    let mut se = surface.new_eval();
    let mut classes = vec![0u8; column];
    let mut ours = vec![0u16; column];
    let mut stats = Stats::default();
    for (i, &(cx, cz)) in golden.chunks.iter().enumerate() {
        let start = Instant::now();
        shape.generate(cx, cz, &mut e, &mut classes);
        stats.shape_time += start.elapsed();
        let start = Instant::now();
        surface.apply(&mut se, cx, cz, &mut classes, &mut ours);
        stats.surface_time += start.elapsed();
        let theirs = &golden.blocks[i * column..(i + 1) * column];
        let mut wrong = 0;
        for (k, (&o, &t)) in ours.iter().zip(theirs).enumerate() {
            let want = &golden.palette[usize::from(t)];
            let got = &surface.states()[usize::from(o)];
            let plain = *want == shape.default_block
                || *want == shape.default_fluid
                || want == "minecraft:air"
                || want.starts_with("minecraft:lava");
            stats.blocks += u64::from(want != "minecraft:air" || got != "minecraft:air");
            stats.surface += u64::from(!plain);
            stats.surface_right += u64::from(!plain && want == got);
            if want != got {
                wrong += 1;
                let y = shape.min_y + (k / 256) as i32;
                let (x, z) = (cx * 16 + (k % 16) as i32, cz * 16 + (k / 16 % 16) as i32);
                if iceberg(want) && open(got) {
                    stats.ice += 1;
                } else {
                    let (qx, qy, qz) = zoom(zoom_seed, x, y, z);
                    let climate = biomes.climate(&mut be, qx, qy, qz);
                    stats.ties += u64::from(biomes.table().is_tie(&climate));
                }
                *stats.kinds.entry((want.clone(), got.clone())).or_default() += 1;
                if stats.first.len() < 20 {
                    stats
                        .first
                        .push(format!("({x}, {y}, {z}) vanilla {want} ours {got}"));
                }
            }
        }
        stats.wrong += wrong;
        stats.exact_chunks += u64::from(wrong == 0);
    }
    stats
}

/// The biomes that the data pack of a probe allows: mostly one, or a short list with their climates.
fn probe_biomes(pack: &Path, preset: &str) -> Option<BiomeTable> {
    let file = pack.join(format!(
        "data/minecraft/worldgen/world_preset/{preset}.json"
    ));
    let preset: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(file).ok()?).ok()?;
    let source = preset.pointer("/dimensions/minecraft:overworld/generator/biome_source")?;
    let biomes = match source.get("biomes") {
        Some(list) => list.clone(),
        None => serde_json::json!([{"biome": source.get("biome")?, "parameters": {
            "temperature": 0.0, "humidity": 0.0, "continentalness": 0.0, "erosion": 0.0,
            "depth": 0.0, "weirdness": 0.0, "offset": 0.0}}]),
    };
    let report = serde_json::json!({ "biomes": biomes });
    BiomeTable::from_report(&report.to_string()).ok()
}

fn iceberg(state: &str) -> bool {
    [
        "minecraft:packed_ice",
        "minecraft:ice",
        "minecraft:snow_block",
    ]
    .contains(&state)
}

fn open(state: &str) -> bool {
    state == "minecraft:air" || state.starts_with("minecraft:water")
}

fn ratchet(stage: &str) -> f64 {
    include_str!("golden/1.21.11/ratchet.txt")
        .lines()
        .find_map(|l| {
            l.strip_prefix(stage)?
                .strip_prefix(' ')?
                .trim()
                .parse()
                .ok()
        })
        .unwrap_or(100.0)
}

#[test]
fn surface_matches_vanilla() {
    let (Ok(jar), Ok(dir), Ok(params)) = (
        std::env::var("MAKO_WORLDGEN_JAR"),
        std::env::var("MAKO_WORLDGEN_GOLDEN"),
        std::env::var("MAKO_WORLDGEN_BIOME_PARAMS"),
    ) else {
        eprintln!("oracle variables not set; skipping (the oracle workflow sets them)");
        return;
    };
    let mut missing = Vec::new();
    let mine = |world: &str| world.contains("-T0") || world.contains("-SP_");
    let files = worldgen_files::listed(&dir, "blocks", mine, &mut missing);
    assert!(missing.is_empty(), "{}", missing.join("\n"));
    if files.is_empty() {
        eprintln!("no T0 or SP world in {dir}; skipping");
        return;
    }
    let data = WorldgenData::from_jar(Path::new(&jar)).expect("worldgen data from the jar");
    let text = std::fs::read_to_string(params).expect("biome parameter report");
    let table = BiomeTable::from_report(&text).expect("biome parameter report");
    let mut report = String::new();
    let mut summary = String::new();
    let floor = ratchet("T0");
    let floor_without_ice = ratchet("T0_NO_ICEBERGS");
    let mut worst = 100.0f64;
    let mut worst_without_ice = 100.0f64;
    let mut wrong_probes = Vec::new();
    for file in files {
        let golden = read_golden(&file);
        assert!(!golden.chunks.is_empty(), "{} is empty", file.display());
        let seed = seed_from_text(&golden.seed_text).unwrap_or(0);
        let settings = match golden.preset.as_str() {
            "normal" => "minecraft:overworld".to_owned(),
            other => format!("minecraft:{other}"),
        };
        let probe = golden.stage.starts_with("SP_");
        let (mut data, mut table) = (data.clone(), table.clone());
        if probe {
            let suffix = match golden.preset.as_str() {
                "normal" => String::new(),
                other => format!("-{other}"),
            };
            let pack = Path::new(&dir).join(format!("{}{suffix}.datapack", golden.stage));
            data.overlay_dir(&pack).expect("data pack of the probe");
            table = probe_biomes(&pack, &golden.preset).expect("biomes of the probe");
        }
        let shape =
            ShapeGenerator::new(&data, &settings, seed, Options::default()).expect("generator");
        let biomes = BiomeSource::new(&data, &settings, seed, table.clone()).expect("biome source");
        let surface = Surface::new(&data, &settings, seed, table).expect("surface");
        let st = compare(&shape, &surface, &biomes, &golden, zoom_seed(seed));
        let name = file
            .file_name()
            .map(|n| n.to_string_lossy().replace(".blocks.gz", ""))
            .unwrap_or_default();
        let share = |right: u64, all: u64| right as f64 * 100.0 / all.max(1) as f64;
        if !probe {
            worst = worst.min(share(st.surface_right, st.surface));
            worst_without_ice =
                worst_without_ice.min(share(st.blocks - (st.wrong - st.ice), st.blocks));
        } else if st.wrong > 0 {
            wrong_probes.push(name.clone());
        }
        let per_chunk =
            |time: Duration| time.as_secs_f64() * 1000.0 / golden.chunks.len().max(1) as f64;
        let _ = writeln!(
            report,
            "surface {name}: {} wrong ({} iceberg, {} at a biome tie, {} other) of {} blocks ({:.4} % right); surface blocks right {} of {} ({:.4} %); exact chunks {} of {}; per chunk {:.2} ms terrain, {:.2} ms surface",
            st.wrong,
            st.ice,
            st.ties,
            st.wrong - st.ice - st.ties,
            st.blocks,
            share(st.blocks - st.wrong, st.blocks),
            st.surface_right,
            st.surface,
            share(st.surface_right, st.surface),
            st.exact_chunks,
            golden.chunks.len(),
            per_chunk(st.shape_time),
            per_chunk(st.surface_time),
        );
        let allowed = if probe { 100.0 } else { floor_without_ice };
        let _ = writeln!(
            summary,
            "| {} | {} | blocks | {:.4} % | {} of {} | {:.2} % | {allowed} % identical without icebergs | {:.2} ms |",
            golden.seed_text,
            name.strip_prefix(&format!("{}-", golden.seed_text))
                .unwrap_or(&name),
            share(st.blocks - st.wrong, st.blocks),
            st.wrong,
            st.blocks,
            share(st.exact_chunks, golden.chunks.len() as u64),
            per_chunk(st.surface_time),
        );
        let mut kinds: Vec<_> = st.kinds.into_iter().collect();
        kinds.sort_by_key(|k| std::cmp::Reverse(k.1));
        for ((want, got), n) in kinds.into_iter().take(30) {
            let _ = writeln!(report, "    vanilla {want} / ours {got}: {n}");
        }
        for line in st.first {
            let _ = writeln!(report, "    {line}");
        }
    }
    println!("{report}");
    if let Ok(path) = std::env::var("MAKO_WORLDGEN_REPORT") {
        let path = Path::new(&path).with_file_name("surface-report.txt");
        let _ = std::fs::write(path, &report);
    }
    worldgen_files::write_table("surface.md", &summary);
    assert!(wrong_probes.is_empty(), "wrong blocks in {wrong_probes:?}");
    assert!(
        worst_without_ice >= floor_without_ice,
        "blocks without icebergs {worst_without_ice:.4} % fell below the ratchet {floor_without_ice:.4} %"
    );
    assert!(
        worst >= floor,
        "surface blocks {worst:.4} % fell below the ratchet {floor:.4} %"
    );
}
