//! What the originals of changed sections would take. Not for the repository.
#![allow(dead_code)]
use std::fmt::Write;
use std::hint::black_box;

use mako_world_v774::Section;

use super::*;

#[path = "../../../tests/v774_old_worlds/game.rs"]
mod game;

fn bytes(section: &Section) -> usize {
    size_of::<Section>()
        + match section {
            Section::Uniform(_) => 0,
            Section::Palette { palette, .. } => {
                let cells = match palette.len() {
                    0..=2 => 512,
                    3..=4 => 1024,
                    5..=16 => 2048,
                    _ => 4096,
                };
                palette.len() * 4 + cells
            }
            Section::Direct(_) => 16 * 1024,
        }
}

#[test]
fn what_a_picture_costs() {
    let mut out = String::from("\nCOST\n");
    let blocks = game::blocks();
    let stone = blocks.default_state("minecraft:stone").unwrap();
    let dimension = mako_world_v774::Dimension::OVERWORLD;
    let mut world = ServerWorld::generated_current(dimension, &blocks, 774);
    let mut columns: Vec<Vec<Section>> = Vec::new();
    for (count, side) in [(441, 21), (1600, 40), (5041, 71)] {
        columns.clear();
        for x in 0..side {
            for z in 0..side {
                columns.push(world.chunk_sections_for_cost(x, z));
            }
        }
        // The surface: the highest section that is not one block.
        let top: usize = columns
            .iter()
            .filter_map(|c| c.iter().rev().find(|s| !matches!(s, Section::Uniform(_))))
            .map(bytes)
            .sum();
        let all: usize = columns.iter().flatten().map(bytes).sum();
        writeln!(
            out,
            "{count} chunks: one section each {:.2} MB, every section {:.2} MB",
            top as f64 / 1e6,
            all as f64 / 1e6
        )
        .unwrap();
    }
    let tops: Vec<Section> = columns
        .iter()
        .filter_map(|c| {
            c.iter()
                .rev()
                .find(|s| !matches!(s, Section::Uniform(_)))
                .cloned()
        })
        .collect();
    let begun = Instant::now();
    let copies = black_box(tops.clone());
    writeln!(
        out,
        "copy of one section: {:.3} us",
        begun.elapsed().as_secs_f64() * 1e6 / tops.len() as f64
    )
    .unwrap();
    // The worst: the last cell differs, or the palettes have another order.
    let mut changed = copies;
    changed.iter_mut().for_each(|s| s.set(15, 15, 15, stone));
    let begun = Instant::now();
    let differ = changed.iter().zip(&tops).filter(|(a, b)| a != b).count();
    writeln!(
        out,
        "compare, {differ} of {} differ in the last cell: {:.3} us each",
        tops.len(),
        begun.elapsed().as_secs_f64() * 1e6 / tops.len() as f64
    )
    .unwrap();
    panic!("{out}");
}
