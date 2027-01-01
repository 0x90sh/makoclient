//! The light the real 1.21.11 client held, from `traces/1.21.11-relight` (oracle run 50966932079).

// Each test file uses another part of it.
#![allow(dead_code)]

use mako_integrated_server::v774::{FlatBlocks, ServerWorld, light_opacity};
use mako_protocol::Packet;
use mako_protocol::v774::chunk::ChunkData;
use mako_world_v774::{BlockRegistry, Dimension, Section, World};

pub const NETHER: &str = include_str!("../../traces/1.21.11-relight/01_nether.txt");
pub const OVERWORLD: &str = include_str!("../../traces/1.21.11-relight/02_overworld.txt");

/// A recorded box: its corners and what its cells hold.
pub struct LightBox {
    pub bounds: [i32; 6],
    pub states: Vec<u32>,
    pub sky: Vec<u32>,
    pub block: Vec<u32>,
}

impl LightBox {
    /// Its cells in the order of the layers.
    pub fn cells(&self) -> impl Iterator<Item = [i32; 3]> + use<> {
        let [x0, y0, z0, x1, y1, z1] = self.bounds;
        (y0..=y1).flat_map(move |y| (z0..=z1).flat_map(move |z| (x0..=x1).map(move |x| [x, y, z])))
    }
}

pub fn runs(line: &str, kind: &str) -> Vec<u32> {
    let mut out = Vec::new();
    for run in line.strip_prefix(kind).unwrap().trim_start().split(',') {
        let (value, count) = run.split_once('*').unwrap();
        let count = count.parse().unwrap();
        out.extend(std::iter::repeat_n(value.parse::<u32>().unwrap(), count));
    }
    out
}

fn chunk(hex: &str) -> ChunkData {
    let bytes: Vec<u8> = (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
        .collect();
    ChunkData::decode(&bytes).unwrap()
}

/// The recorded chunks as the client holds them, and a server world with the same blocks.
pub fn recorded(
    record: &str,
    dimension: Dimension,
    blocks: &BlockRegistry,
) -> (World, ServerWorld) {
    let mut real = World::new(dimension);
    let mut server = ServerWorld::flat(dimension, FlatBlocks::from_registry(blocks));
    server.set_light_opacity(light_opacity(blocks));
    for line in record.lines() {
        let Some(packet) = line.strip_prefix("chunk ") else {
            continue;
        };
        let chunk = chunk(packet);
        real.load_chunk(&chunk).unwrap();
        let sections = &real.column(chunk.x, chunk.z).unwrap().sections;
        let sections: Vec<(u8, Section)> = (0u8..).zip(sections.iter().cloned()).collect();
        assert!(server.apply_chunk(chunk.x, chunk.z, &sections));
    }
    (real, server)
}

/// The steps of the overworld recording.
pub fn steps() -> Vec<(&'static str, Vec<LightBox>)> {
    let mut lines = OVERWORLD.lines().filter(|line| !line.starts_with("chunk "));
    let mut steps: Vec<(&str, Vec<LightBox>)> = Vec::new();
    while let Some(line) = lines.next() {
        if let Some(name) = line.strip_prefix("step ") {
            steps.push((name, Vec::new()));
            continue;
        }
        let bounds = line.strip_prefix("box ").unwrap().split(' ');
        let bounds: Vec<i32> = bounds.map(|bound| bound.parse().unwrap()).collect();
        let mut layer = |kind: &str| runs(lines.next().unwrap(), kind);
        steps.last_mut().unwrap().1.push(LightBox {
            bounds: bounds.try_into().unwrap(),
            states: layer("states"),
            sky: layer("sky"),
            block: layer("block"),
        });
    }
    steps
}
