//! The block light in the chunks our own server sends, against the real 1.21.11 server: the chunk
//! packets and light of `traces/1.21.11-relight` (oracle run 50966932079). Our server holds the
//! recorded blocks and has to come to the recorded light, also where the lamp stands in a chunk
//! beside it.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use mako_integrated_server::v774::{FlatBlocks, ServerWorld, light_opacity};
use mako_protocol::Packet;
use mako_protocol::v774::chunk::ChunkData;
use mako_world_v774::light::LightTable;
use mako_world_v774::{AIR, BlockRegistry, Dimension, LightSection, Section, World};

mod game_blocks;

const NETHER: &str = include_str!("../traces/1.21.11-relight/01_nether.txt");
const OVERWORLD: &str = include_str!("../traces/1.21.11-relight/02_overworld.txt");

/// The corners of a recorded box, and the block states and the block light in it.
type LightBox = ([i32; 6], Vec<u32>, Vec<u32>);

fn runs(line: &str, kind: &str) -> Vec<u32> {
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
fn recorded(record: &str, dimension: Dimension, blocks: &BlockRegistry) -> (World, ServerWorld) {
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

fn load(client: &mut World, server: &mut ServerWorld, chunk: (i32, i32)) {
    let packet = server.chunk_packet(chunk.0, chunk.1);
    // Through its bytes, as a guest gets it.
    let packet = ChunkData::decode(&packet.encode().unwrap()).unwrap();
    client.load_chunk(&packet).unwrap();
}

fn cells(dimension: Dimension, (cx, cz): (i32, i32)) -> impl Iterator<Item = [i32; 3]> {
    // One section more at the top and at the bottom holds light too.
    let (low, high) = (
        dimension.min_y - 16,
        dimension.min_y + dimension.height as i32 + 16,
    );
    (low..high)
        .flat_map(move |y| (0..256).map(move |i| [cx * 16 + (i & 15), y, cz * 16 + (i >> 4)]))
}

fn assert_same(wrong: &[String], of: usize) {
    let first = &wrong[..wrong.len().min(8)];
    assert!(
        wrong.is_empty(),
        "{} of {of} cells: {first:#?}",
        wrong.len()
    );
}

/// Natural ground full of lava, fire and glowstone. The recording has 4 by 4 chunks, so the four in
/// the middle have all their neighbours.
#[test]
fn chunks_of_the_nether_carry_the_real_block_light() {
    let blocks = game_blocks::game().unwrap().registry;
    let dimension = Dimension::NETHER;
    let (real, mut server) = recorded(NETHER, dimension, &blocks);
    let mut ours = World::new(dimension);
    let (mut wrong, mut count, mut lit) = (Vec::new(), 0, 0);
    for at in [(249, -1), (250, -1), (249, 0), (250, 0)] {
        load(&mut ours, &mut server, at);
        for [x, y, z] in cells(dimension, at) {
            let (real, ours) = (real.block_light(x, y, z), ours.block_light(x, y, z));
            count += 1;
            lit += usize::from(real > Some(0));
            if ours != real {
                wrong.push(format!("{x} {y} {z}: real {real:?}, ours {ours:?}"));
            }
        }
    }
    assert_eq!(lit, 28_984, "lit cells in the recording");
    assert_same(&wrong, count);
}

/// Torches, glowstone and lava behind slabs, stairs, farmland, snow, leaves and water, across the
/// borders of nine chunks: the light the real client held after every step of the scenario, in the
/// chunks our server would send to somebody who comes there after it.
#[test]
fn chunks_sent_after_a_change_carry_the_real_block_light() {
    let blocks = game_blocks::game().unwrap().registry;
    let dimension = Dimension::OVERWORLD;
    let (_, mut server) = recorded(OVERWORLD, dimension, &blocks);
    let mut lines = OVERWORLD.lines().filter(|line| !line.starts_with("chunk "));
    let mut steps: Vec<(&str, Vec<LightBox>)> = Vec::new();
    while let Some(line) = lines.next() {
        if let Some(name) = line.strip_prefix("step ") {
            steps.push((name, Vec::new()));
            continue;
        }
        let bounds = line.strip_prefix("box ").unwrap().split(' ');
        let bounds: Vec<i32> = bounds.map(|bound| bound.parse().unwrap()).collect();
        let states = runs(lines.next().unwrap(), "states");
        lines.next().unwrap();
        let light = runs(lines.next().unwrap(), "block");
        let boxes = &mut steps.last_mut().unwrap().1;
        boxes.push((bounds.try_into().unwrap(), states, light));
    }
    let (mut wrong, mut count, mut lit) = (Vec::new(), 0, 0);
    for (name, boxes) in steps {
        let each = |bounds: [i32; 6]| {
            let [x0, y0, z0, x1, y1, z1] = bounds;
            (y0..=y1)
                .flat_map(move |y| (z0..=z1).flat_map(move |z| (x0..=x1).map(move |x| [x, y, z])))
        };
        for (bounds, states, _) in &boxes {
            for ([x, y, z], &state) in each(*bounds).zip(states) {
                if server.block(x, y, z) != Some(state) {
                    assert!(server.set_block(x, y, z, state));
                }
            }
        }
        let mut ours = World::new(dimension);
        for cx in 249..=251 {
            for cz in -1..=1 {
                load(&mut ours, &mut server, (cx, cz));
            }
        }
        for (bounds, _, light) in &boxes {
            for ([x, y, z], &real) in each(*bounds).zip(light) {
                let ours = ours.block_light(x, y, z).map(u32::from);
                count += 1;
                lit += usize::from(real > 0);
                if ours != Some(real) {
                    wrong.push(format!("{name}, {x} {y} {z}: real {real}, ours {ours:?}"));
                }
            }
        }
    }
    assert_eq!(lit, 6_669, "lit cells in the recording");
    assert_same(&wrong, count);
}

/// A chunk of our own generator, sent from a world where nothing else is loaded, has the light our
/// client works out for the same blocks with the neighbours there (`relight_1211.rs` holds that
/// against the real client). Lava and lamps near the borders of these chunks light the next one.
#[test]
fn a_chunk_knows_the_lamps_of_neighbours_nobody_has_loaded() {
    const MIDDLE: (i32, i32) = (6, 10);
    let blocks = game_blocks::game().unwrap().registry;
    let dimension = Dimension::OVERWORLD;
    let world = || {
        let mut world = ServerWorld::generated_current(dimension, &blocks, 5);
        world.set_light_opacity(light_opacity(&blocks));
        world
    };
    let near = |reach: i32| {
        (-reach..=reach)
            .flat_map(move |dx| (-reach..=reach).map(move |dz| (MIDDLE.0 + dx, MIDDLE.1 + dz)))
    };

    let mut server = world();
    let mut client = World::new(dimension);
    for at in near(2) {
        load(&mut client, &mut server, at);
        light_again(&mut client, at);
    }
    client.relight(&mut Vec::new());

    let (mut wrong, mut count, mut from_beside) = (Vec::new(), 0, 0);
    for at in near(1) {
        let mut sent = World::new(dimension);
        load(&mut sent, &mut world(), at);
        let mut lone = sent.clone();
        light_again(&mut lone, at);
        lone.relight(&mut Vec::new());
        for [x, y, z] in cells(dimension, at) {
            let (expected, ours) = (client.block_light(x, y, z), sent.block_light(x, y, z));
            count += 1;
            from_beside += usize::from(expected != lone.block_light(x, y, z));
            if ours != expected {
                wrong.push(format!("{x} {y} {z}: expected {expected:?}, ours {ours:?}"));
            }
        }
    }
    assert!(
        from_beside > 100,
        "only {from_beside} cells are lit from beside"
    );
    assert_same(&wrong, count);
}

/// Puts out every lamp of a loaded chunk and lights it again, so that the client works the block
/// light out itself, whatever the packet said.
fn light_again(client: &mut World, at: (i32, i32)) {
    let mut column = client.column(at.0, at.1).unwrap().clone();
    column.block_light.fill(LightSection::Uniform(0));
    client.insert_column(at.0, at.1, column);
    client.track_light_changes();
    let table = LightTable::get();
    let emits = |state: &u32| table.profile(*state).emission > 0;
    for [x, y, z] in cells(client.dimension, at) {
        if let Some(state) = client.block(x, y, z).filter(emits) {
            client.set_block(x, y, z, AIR);
            client.set_block(x, y, z, state);
        }
    }
}
