#![allow(clippy::expect_used)]

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};

use mako_integrated_server::v774::worldgen::{
    BiomeTable, Options, ShapeGenerator, Surface, Tuning, WorldgenData, seed_from_text,
};

struct Golden {
    seed_text: String,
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
    surface: u64,
    surface_right: u64,
    exact_chunks: u64,
    kinds: BTreeMap<(String, String), u64>,
    first: Vec<String>,
}

fn compare(shape: &ShapeGenerator, surface: &Surface, golden: &Golden, count: usize) -> Stats {
    let column = shape.column_len();
    let mut e = shape.new_eval();
    let mut se = surface.new_eval();
    let mut classes = vec![0u8; column];
    let mut ours = vec![0u16; column];
    let mut stats = Stats::default();
    for (i, &(cx, cz)) in golden.chunks.iter().take(count).enumerate() {
        shape.generate(cx, cz, &mut e, &mut classes);
        surface.apply(&mut se, cx, cz, &classes, &mut ours);
        let theirs = &golden.blocks[i * column..(i + 1) * column];
        let mut wrong = 0;
        for (k, (&o, &t)) in ours.iter().zip(theirs).enumerate() {
            let want = &golden.palette[usize::from(t)];
            let got = &surface.states()[usize::from(o)];
            let plain = *want == shape.default_block
                || *want == shape.default_fluid
                || want == "minecraft:air"
                || want.starts_with("minecraft:lava");
            stats.surface += u64::from(!plain);
            stats.surface_right += u64::from(!plain && want == got);
            if want != got {
                wrong += 1;
                *stats.kinds.entry((want.clone(), got.clone())).or_default() += 1;
                if stats.first.len() < 20 {
                    stats.first.push(format!(
                        "({}, {}, {}) vanilla {want} ours {got}",
                        cx * 16 + (k % 16) as i32,
                        shape.min_y + (k / 256) as i32,
                        cz * 16 + (k / 16 % 16) as i32
                    ));
                }
            }
        }
        stats.wrong += wrong;
        stats.exact_chunks += u64::from(wrong == 0);
    }
    stats
}

fn variants() -> Vec<(String, Tuning)> {
    let base = Tuning::default();
    let mut all = Vec::new();
    for v in -12..=4 {
        for depth in [false, true] {
            all.push((
                format!("preliminary offset {v} depth {depth}"),
                Tuning {
                    preliminary_offset: v,
                    preliminary_adds_depth: depth,
                    ..base
                },
            ));
        }
    }
    for v in [1, 4] {
        all.push((
            format!("preliminary cell {v}"),
            Tuning {
                preliminary_cell: v,
                ..base
            },
        ));
    }
    for v in [1, 2, 3, 5, 6] {
        all.push((
            format!("steep threshold {v}"),
            Tuning {
                steep_threshold: v,
                ..base
            },
        ));
    }
    for v in [0, 2] {
        all.push((
            format!("stone depth base {v}"),
            Tuning {
                stone_depth_base: v,
                ..base
            },
        ));
    }
    for v in [-1, 1] {
        all.push((
            format!("water shift {v}"),
            Tuning {
                water_shift: v,
                ..base
            },
        ));
        all.push((
            format!("y_above shift {v}"),
            Tuning {
                y_above_shift: v,
                ..base
            },
        ));
    }
    all.push((
        "gradient double".into(),
        Tuning {
            gradient_double: true,
            ..base
        },
    ));
    all
}

fn ratchet() -> f64 {
    include_str!("golden/1.21.11/ratchet.txt")
        .lines()
        .find_map(|l| l.strip_prefix("T0 ")?.trim().parse().ok())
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
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .expect("golden dir")
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let s = p.to_string_lossy();
            s.ends_with(".blocks.gz") && s.contains("-T0")
        })
        .collect();
    files.sort();
    if files.is_empty() {
        eprintln!("no T0 .blocks.gz in {dir}; skipping");
        return;
    }
    let data = WorldgenData::from_jar(Path::new(&jar)).expect("worldgen data from the jar");
    let text = std::fs::read_to_string(params).expect("biome parameter report");
    let table = BiomeTable::from_report(&text).expect("biome parameter report");
    let mut report = String::new();
    let mut worst = 100.0f64;
    for file in files {
        let golden = read_golden(&file);
        let seed = seed_from_text(&golden.seed_text).unwrap_or(0);
        let settings = match golden.preset.as_str() {
            "normal" => "minecraft:overworld".to_owned(),
            other => format!("minecraft:{other}"),
        };
        let shape =
            ShapeGenerator::new(&data, &settings, seed, Options::default()).expect("generator");
        let mut surface = Surface::new(&data, &settings, seed, table.clone()).expect("surface");
        let start = std::time::Instant::now();
        let st = compare(&shape, &surface, &golden, golden.chunks.len());
        worst = worst.min(st.surface_right as f64 * 100.0 / st.surface.max(1) as f64);
        let _ = writeln!(
            report,
            "surface seed {} preset {}: {} wrong blocks; surface blocks right {} of {}; exact chunks {} of {}; {:.2} ms per chunk",
            golden.seed_text,
            golden.preset,
            st.wrong,
            st.surface_right,
            st.surface,
            st.exact_chunks,
            golden.chunks.len(),
            start.elapsed().as_secs_f64() * 1000.0 / golden.chunks.len().max(1) as f64
        );
        let mut kinds: Vec<_> = st.kinds.into_iter().collect();
        kinds.sort_by_key(|k| std::cmp::Reverse(k.1));
        for ((want, got), n) in kinds.into_iter().take(30) {
            let _ = writeln!(report, "    vanilla {want} / ours {got}: {n}");
        }
        for line in st.first {
            let _ = writeln!(report, "    {line}");
        }
        let base = compare(&shape, &surface, &golden, 32).wrong;
        let _ = writeln!(report, "    variants on 32 chunks, default {base} wrong:");
        for (name, tuning) in variants() {
            surface.tuning = tuning;
            let wrong = compare(&shape, &surface, &golden, 32).wrong;
            if wrong != base {
                let _ = writeln!(report, "      {name}: {wrong}");
            }
        }
    }
    println!("{report}");
    if let Ok(path) = std::env::var("MAKO_WORLDGEN_REPORT") {
        let path = Path::new(&path).with_file_name("surface-report.txt");
        let _ = std::fs::write(path, &report);
    }
    let floor = ratchet();
    assert!(
        worst >= floor,
        "surface blocks {worst:.4} % fell below the ratchet {floor:.4} %"
    );
}
