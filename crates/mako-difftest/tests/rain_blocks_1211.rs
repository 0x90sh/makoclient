//! Which blocks stop the rain: every block of 1.21.11 floated over a floor in the real client
//! (`1.21.11-rain-blocks`, oracle run 52352274960), and the drops landed on it or on the floor.

mod game_blocks;

use std::error::Error;

use mako_client_v774::v774_weather::precipitation_height;
use mako_physics_v774::BlockPhysicsTable;
use mako_world_v774::{BiomeSection, BlockRegistry, Column, Dimension, Section, World};

/// A line for each state: its name, the drops that landed in its cell and those on the floor. Magma
/// blocks and lit soul campfires are left out: rain smokes on them, so no drop was seen.
const LANDS: &str = include_str!("../traces/1.21.11-rain-blocks/lands.txt");

/// The id of `oak_door[open=true]`: the default state but for what the brackets say.
fn state(registry: &BlockRegistry, text: &str) -> Option<u32> {
    let (name, given) = text.split_once('[').unwrap_or((text, ""));
    let mut state = registry.default_state(&format!("minecraft:{name}"))?;
    for pair in given.trim_end_matches(']').split(',') {
        if let Some((key, value)) = pair.split_once('=') {
            state = registry.with_property(state, key, value)?;
        }
    }
    Some(state)
}

#[test]
fn rain_stops_at_the_blocks_it_stops_at_in_the_real_client() -> Result<(), Box<dyn Error>> {
    let registry = game_blocks::game()?.registry;
    let physics = BlockPhysicsTable::new(&registry);
    let dimension = Dimension::OVERWORLD;
    let mut world = World::new(dimension);
    world.insert_column(
        0,
        0,
        Column {
            sections: vec![Section::Uniform(0); dimension.sections()],
            biomes: vec![BiomeSection::Uniform(0); dimension.sections()],
            sky_light: Vec::new(),
            block_light: Vec::new(),
            block_entities: Default::default(),
        },
    );
    let floor = registry
        .default_state("minecraft:stone")
        .ok_or("no stone")?;
    world.set_block(5, 1, 5, floor);
    let (mut seen, mut wrong) = (0, Vec::new());
    for line in LANDS.lines() {
        let fields: Vec<&str> = line.split(' ').collect();
        let [name, on, under] = fields[..] else {
            return Err(line.into());
        };
        let block = state(&registry, name).ok_or(name)?;
        world.set_block(5, 4, 5, block);
        let stops = on.parse::<u32>()? > under.parse::<u32>()?;
        let ours = precipitation_height(&world, &registry, &physics, 5, 5);
        if ours != Some(if stops { 5 } else { 2 }) {
            wrong.push(format!("{name} {on} {under}: {ours:?}"));
        }
        seen += 1;
    }
    assert_eq!(seen, 1198);
    assert!(
        wrong.is_empty(),
        "{} wrong:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
    Ok(())
}
