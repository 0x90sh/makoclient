use divan::{Bencher, black_box};
use mako_render::biome_colors::BiomeColors;
use mako_render::{Mesher, mesh_sections};
use mako_world::{BlockState, Column, ColumnPos, SECTION_VOLUME, Section, SectionPos, World};

fn main() {
    divan::main();
}

fn section_from(f: impl Fn(usize, usize, usize) -> BlockState) -> Section {
    let mut blocks = Box::new([BlockState::AIR; SECTION_VOLUME]);
    for y in 0..16 {
        for z in 0..16 {
            for x in 0..16 {
                blocks[Section::index(x, y, z)] = f(x, y, z);
            }
        }
    }
    Section::from_states(blocks)
}

fn terrain(cx: i32, cz: i32) -> Section {
    section_from(|x, y, z| {
        let wx = (cx * 16 + x as i32) as f32;
        let wz = (cz * 16 + z as i32) as f32;
        let h = (8.0 + 2.5 * (wx * 0.31).sin() + 2.0 * (wz * 0.23).cos()) as usize;
        match y.cmp(&h) {
            std::cmp::Ordering::Greater => BlockState::AIR,
            std::cmp::Ordering::Equal => {
                if (x * 7 + z * 13) % 11 == 0 {
                    BlockState::new(38, 0)
                } else {
                    BlockState::new(2, 0)
                }
            }
            std::cmp::Ordering::Less if y + 4 > h => BlockState::new(3, 0),
            std::cmp::Ordering::Less => BlockState::new(1, 0),
        }
    })
}

fn world_with(sections: impl Fn(i32, i32) -> Section, radius: i32) -> World {
    stacked_world(|cx, y, cz| (y == 0).then(|| sections(cx, cz)), radius)
}

fn stacked_world(sections: impl Fn(i32, usize, i32) -> Option<Section>, radius: i32) -> World {
    let mut world = World::new();
    for cx in -radius..=radius {
        for cz in -radius..=radius {
            let mut column = Column::empty();
            for (y, section) in column.sections.iter_mut().enumerate() {
                *section = sections(cx, y, cz);
            }
            world.insert_column(ColumnPos { x: cx, z: cz }, column);
        }
    }
    world.compute_light();
    world
}

/// The section with the origin in the middle of three layers of the same blocks.
fn deep_inside(state: BlockState) -> (World, SectionPos) {
    let world = stacked_world(|_, y, _| (y < 3).then(|| section_from(|_, _, _| state)), 1);
    (world, SectionPos { x: 0, y: 1, z: 0 })
}

fn biome_colors() -> Option<&'static BiomeColors> {
    let map = || mako_assets::Image {
        width: 256,
        height: 256,
        rgba: (0..256 * 256 * 4).map(|i| (i % 251) as u8).collect(),
    };
    let colors = BiomeColors::from_images(&map(), &map())?;
    Some(Box::leak(Box::new(colors)))
}

const ORIGIN: SectionPos = SectionPos { x: 0, y: 0, z: 0 };

#[divan::bench]
fn full_random_solid_section(bencher: Bencher) {
    let world = world_with(
        |_, _| {
            section_from(|x, y, z| {
                let h = ((x * 73856093) ^ (y * 19349663) ^ (z * 83492791)) >> 3;
                let id = [1u16, 3, 4, 5, 12][h % 5];
                BlockState::new(id, 0)
            })
        },
        1,
    );
    let mut mesher = Mesher::new();
    bencher.bench_local(|| mesher.mesh_section(black_box(&world), ORIGIN));
}

#[divan::bench]
fn terrain_section(bencher: Bencher) {
    let world = world_with(terrain, 1);
    let mut mesher = Mesher::new();
    bencher.bench_local(|| mesher.mesh_section(black_box(&world), ORIGIN));
}

#[divan::bench]
fn terrain_section_with_biome_colors(bencher: Bencher) {
    let Some(colors) = biome_colors() else {
        return;
    };
    let world = world_with(terrain, 1);
    let mut mesher = Mesher::new().with_biome_colors(colors);
    bencher.bench_local(|| mesher.mesh_section(black_box(&world), ORIGIN));
}

#[divan::bench]
fn all_air_section(bencher: Bencher) {
    let world = world_with(|_, _| Section::empty(), 1);
    let mut mesher = Mesher::new();
    bencher.bench_local(|| mesher.mesh_section(black_box(&world), ORIGIN));
}

#[divan::bench]
fn buried_stone_section(bencher: Bencher) {
    let (world, pos) = deep_inside(BlockState::new(1, 0));
    let mut mesher = Mesher::new();
    bencher.bench_local(|| mesher.mesh_section(black_box(&world), pos));
}

#[divan::bench]
fn deep_ocean_section(bencher: Bencher) {
    let (world, pos) = deep_inside(BlockState::new(9, 0));
    let mut mesher = Mesher::new();
    bencher.bench_local(|| mesher.mesh_section(black_box(&world), pos));
}

#[divan::bench]
fn ocean_surface_section(bencher: Bencher) {
    let water = |y: usize| BlockState::new(if y < 14 { 9 } else { 0 }, 0);
    let world = world_with(|_, _| section_from(|_, y, _| water(y)), 1);
    let mut mesher = Mesher::new();
    bencher.bench_local(|| mesher.mesh_section(black_box(&world), ORIGIN));
}

/// Above y 64 the grass colour changes with the height.
#[divan::bench]
fn mountain_section_with_biome_colors(bencher: Bencher) {
    let Some(colors) = biome_colors() else {
        return;
    };
    let world = stacked_world(|cx, y, cz| (y == 6).then(|| terrain(cx, cz)), 1);
    let mut mesher = Mesher::new().with_biome_colors(colors);
    let pos = SectionPos { x: 0, y: 6, z: 0 };
    bencher.bench_local(|| mesher.mesh_section(black_box(&world), pos));
}

#[divan::bench]
fn leaves_section(bencher: Bencher) {
    let state = |x: usize, y: usize, z: usize| match (x * 7 + y * 5 + z * 3) % 16 {
        0 => BlockState::AIR,
        1 => BlockState::new(17, 0),
        _ => BlockState::new(18, 0),
    };
    let world = world_with(|_, _| section_from(state), 1);
    let mut mesher = Mesher::new();
    bencher.bench_local(|| mesher.mesh_section(black_box(&world), ORIGIN));
}

/// What a block change costs on the main thread.
#[divan::bench]
fn one_section_after_a_block_change(bencher: Bencher) {
    let world = world_with(terrain, 1);
    let dirty = vec![ORIGIN];
    bencher.bench_local(|| mesh_sections(black_box(&world), black_box(&dirty)));
}

#[divan::bench]
fn mesh_256_terrain_sections_parallel(bencher: Bencher) {
    let world = world_with(terrain, 8);
    let positions: Vec<SectionPos> = (-8..8)
        .flat_map(|x| (-8..8).map(move |z| SectionPos { x, y: 0, z }))
        .collect();
    assert_eq!(positions.len(), 256);
    bencher.bench_local(|| mesh_sections(black_box(&world), black_box(&positions)));
}
