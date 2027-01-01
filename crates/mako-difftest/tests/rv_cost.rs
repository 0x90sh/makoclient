#![allow(clippy::expect_used)]
use std::path::PathBuf;
use std::time::Instant;
use mako_integrated_server::v774::{TerrainWorld, VanillaFiles};
use mako_world_v774::{BlockRegistry, Dimension};

fn rss() -> String {
    std::fs::read_to_string("/proc/self/status").unwrap_or_default().lines()
        .find(|l| l.starts_with("VmRSS")).unwrap_or_default().to_owned()
}

#[test]
fn rv_cost() {
    let path = |n| PathBuf::from(std::env::var_os(n).expect("file"));
    let files = VanillaFiles { jar: path("MAKO_WORLDGEN_JAR"), biome_parameters: path("MAKO_WORLDGEN_BIOME_PARAMS") };
    let blocks = BlockRegistry::from_file(&path("MAKO_WORLDGEN_BLOCKS")).expect("blocks");
    let m = mako_integrated_server::v774::worldgen::decorate::mutant();
    let open = |seed| TerrainWorld::vanilla(Dimension::OVERWORLD, &files, &blocks, seed).expect("world");
    for seed in [0, 1, 2, 3, 4, 5, 6, 7] {
        let w = open(seed);
        let t = Instant::now();
        let at = w.spawn_block();
        println!("RV {m} seed {seed} spawn {at:?} in {} ms", t.elapsed().as_millis());
    }
    let gold = blocks.default_state("minecraft:gold_block").expect("gold");
    for r in [16i32, 24, 32] {
        let mut w = open(5);
        let mut all: Vec<(i32, i32)> = (-r..=r).flat_map(|x| (-r..=r).map(move |z| (x, z))).collect();
        all.sort_by_key(|&(x, z)| x * x + z * z);
        let before = rss();
        let (t, mut worst) = (Instant::now(), 0);
        for &(x, z) in &all {
            let one = Instant::now();
            w.block(x * 16, 0, z * 16);
            worst = worst.max(one.elapsed().as_millis());
        }
        println!("RV {m} radius {r}: {} chunks in {} ms, worst {worst} ms, {before} -> {}", all.len(), t.elapsed().as_millis(), rss());
        for (x, z) in [(0, 0), (1, 0), (r, r), (-r, 2)] {
            w.set_block(x * 16 + 3, -40, z * 16 + 3, gold);
            let t = Instant::now();
            let n = w.chunk_diff(x, z).map(|d| d.len());
            println!("RV {m}   compare chunk {x} {z}: {n:?} sections in {} ms", t.elapsed().as_millis());
        }
    }
    let mut w = open(5);
    let t = Instant::now();
    for i in 0..40 {
        w.block(i * 20 * 16, 0, (i % 7) * 30 * 16);
    }
    println!("RV {m} 40 scattered chunks in {} ms", t.elapsed().as_millis());
}
